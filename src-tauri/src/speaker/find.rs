//! Finds Chromecasts on the network. Windows or the Mac does the searching, so no firewall has anything to ask.

use std::net::{IpAddr, SocketAddr};
#[cfg(windows)]
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::protocol::PORT;

const SEARCH_FOR: Duration = Duration::from_millis(3500);
const CHROMECASTS: &str = "_googlecast._tcp.local";
/// In the number that says what it can do.
const HAS_PICTURE: u32 = 1;
const HAS_SOUND: u32 = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Speaker {
    /// Stays the same when its name or address changes.
    pub id: String,
    pub name: String,
    /// Such as "Google Home Mini". Empty when it was added by its address.
    pub model: String,
    /// Its address, or its name on the network.
    pub host: String,
    pub port: u16,
    /// It has a screen, so it's a TV.
    pub tv: bool,
}

/// What the network says about one device.
#[derive(Debug, Default, Clone)]
struct Record {
    texts: Vec<String>,
    target: Option<(String, u16)>,
    address: Option<IpAddr>,
}

impl Record {
    fn get(&self, name: &str) -> Option<&str> {
        self.texts.iter().filter_map(|x| x.split_once('=')).find(|x| x.0.eq_ignore_ascii_case(name)).map(|x| x.1)
    }

    fn to_speaker(&self) -> Option<Speaker> {
        let (host, port) = self.target.clone()?;
        let abilities: u32 = self.get("ca").and_then(|x| x.parse().ok()).unwrap_or(HAS_SOUND);
        if abilities & HAS_SOUND == 0 {
            return None;
        }
        let host = self.address.map_or(host, |x| x.to_string());
        Some(Speaker {
            id: self.get("id").unwrap_or(&host).to_string(),
            name: self.get("fn").filter(|x| !x.is_empty()).unwrap_or("Chromecast").to_string(),
            model: self.get("md").unwrap_or_default().to_string(),
            host,
            port,
            tv: abilities & HAS_PICTURE != 0,
        })
    }
}

#[cfg(windows)]
static FOUND: Mutex<Vec<Record>> = Mutex::new(Vec::new());
/// One search at a time, as they share `FOUND`.
static SEARCHING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn find() -> Result<Vec<Speaker>> {
    let _turn = SEARCHING.lock().await;
    let records = tauri::async_runtime::spawn_blocking(|| search(CHROMECASTS, SEARCH_FOR)).await??;
    Ok(get_speakers(&records))
}

fn get_speakers(records: &[Record]) -> Vec<Speaker> {
    let mut speakers: Vec<Speaker> = Vec::new();
    for speaker in records.iter().filter_map(Record::to_speaker) {
        // The last answer is the newest.
        speakers.retain(|x| x.id != speaker.id);
        speakers.push(speaker);
    }
    speakers.sort_by_key(|x| (x.tv, x.name.to_lowercase()));
    speakers
}

/// Works out where a speaker is.
pub async fn resolve(speaker: &Speaker) -> Result<SocketAddr> {
    let addresses: Vec<SocketAddr> = tokio::net::lookup_host((speaker.host.as_str(), speaker.port)).await?.collect();
    let old_kind = addresses.iter().find(|x| x.is_ipv4());
    old_kind.or(addresses.first()).copied().context("no address")
}

/// From an address that was typed in, as the Google Home app shows it.
pub fn from_address(typed: &str) -> Result<Speaker> {
    let typed = typed.trim();
    let (host, port) = match typed.parse::<SocketAddr>() {
        Ok(address) => (address.ip(), address.port()),
        Err(_) => match typed.parse::<IpAddr>() {
            Ok(host) => (host, PORT),
            Err(_) => bail!("That isn't an address. It looks like 192.168.1.20"),
        },
    };
    Ok(Speaker {
        id: format!("{host}:{port}"),
        name: format!("Speaker at {host}"),
        model: String::new(),
        host: host.to_string(),
        port,
        tv: false,
    })
}

#[cfg(target_os = "macos")]
#[path = "../mac/speakers.rs"]
mod mac_speakers;
#[cfg(target_os = "macos")]
use mac_speakers::search;

#[cfg(windows)]
fn search(kind: &str, time: Duration) -> Result<Vec<Record>> {
    use windows_sys::Win32::Foundation::DNS_REQUEST_PENDING;
    use windows_sys::Win32::NetworkManagement::Dns::*;

    lock().clear();
    let name: Vec<u16> = kind.encode_utf16().chain([0]).collect();
    let request = DNS_SERVICE_BROWSE_REQUEST {
        Version: DNS_QUERY_REQUEST_VERSION1,
        InterfaceIndex: 0,
        QueryName: name.as_ptr(),
        Anonymous: DNS_SERVICE_BROWSE_REQUEST_0 { pBrowseCallback: Some(records::take) },
        pQueryContext: std::ptr::null_mut(),
    };
    let mut cancel = DNS_SERVICE_CANCEL { reserved: std::ptr::null_mut() };
    // Safe: both stay in place until the search has been cancelled.
    unsafe {
        if DnsServiceBrowse(&request, &mut cancel) != DNS_REQUEST_PENDING {
            bail!("Windows couldn't search the network for speakers");
        }
        std::thread::sleep(time);
        DnsServiceBrowseCancel(&cancel);
    }
    Ok(lock().clone())
}

#[cfg(windows)]
fn lock() -> std::sync::MutexGuard<'static, Vec<Record>> {
    FOUND.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(windows)]
mod records {
    use std::ffi::c_void;
    use std::net::{IpAddr, Ipv4Addr};

    use windows_sys::Win32::NetworkManagement::Dns::*;
    use windows_sys::core::PWSTR;

    use super::{Record, lock};

    /// Windows calls this for every answer, from a thread of its own.
    pub unsafe extern "system" fn take(status: u32, _: *const c_void, first: *const DNS_RECORDW) {
        if first.is_null() {
            return;
        }
        if status == 0 {
            // Safe: the list is complete, and ours until it's freed below.
            lock().push(unsafe { read(first) });
        }
        unsafe { DnsFree(first.cast(), DnsFreeRecordList) };
    }

    /// Everything in one answer is about the same device.
    pub unsafe fn read(first: *const DNS_RECORDW) -> Record {
        let mut found = Record::default();
        let mut next = first;
        while let Some(record) = unsafe { next.as_ref() } {
            unsafe {
                match record.wType {
                    DNS_TYPE_TEXT => {
                        let count = record.Data.TXT.dwStringCount as usize;
                        let texts = (&raw const record.Data.TXT.pStringArray).cast::<PWSTR>();
                        found.texts.extend((0..count).map(|i| to_text(*texts.add(i))));
                    }
                    DNS_TYPE_SRV => found.target = Some((to_text(record.Data.SRV.pNameTarget), record.Data.SRV.wPort)),
                    DNS_TYPE_A => {
                        // In the order of the network already.
                        let address = record.Data.A.IpAddress.to_ne_bytes();
                        found.address = Some(IpAddr::V4(Ipv4Addr::from(address)));
                    }
                    _ => {}
                }
            }
            next = record.pNext;
        }
        found
    }

    unsafe fn to_text(text: PWSTR) -> String {
        if text.is_null() {
            return String::new();
        }
        unsafe {
            let length = (0..).take_while(|i| *text.add(*i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
        }
    }
}

#[cfg(test)]
mod test_find {
    use super::*;

    fn record(texts: &[&str], address: Option<&str>) -> Record {
        Record {
            texts: texts.iter().map(|x| x.to_string()).collect(),
            target: Some(("abc.local".into(), 8009)),
            address: address.map(|x| x.parse().unwrap()),
        }
    }

    #[test]
    fn lists_speakers_before_tvs() {
        let found = get_speakers(&[
            record(&["id=1", "fn=Lounge TV", "md=TV", "ca=5"], None),
            record(&["id=2", "fn=Office", "md=Chromecast Audio", "ca=4"], Some("192.0.2.7")),
            record(&["id=3", "fn=Screen only", "ca=1"], None),
            record(&["id=2", "fn=Office 2", "md=Chromecast Audio", "ca=4"], Some("192.0.2.8")),
        ]);
        let names: Vec<_> = found.iter().map(|x| (x.name.as_str(), x.host.as_str(), x.tv)).collect();
        assert_eq!(names, [("Office 2", "192.0.2.8", false), ("Lounge TV", "abc.local", true)]);
    }

    #[test]
    fn takes_typed_addresses() {
        assert_eq!(from_address(" 192.0.2.7 ").unwrap().port, 8009);
        assert_eq!(from_address("127.0.0.1:9000").unwrap().port, 9000);
        assert!(from_address("my speaker").is_err());
    }

    /// Something that nobody has, so only the searching itself is tried.
    #[cfg(windows)]
    #[test]
    fn searches_with_windows() {
        let found = search("_mango-test-nothing._tcp.local", Duration::from_millis(300)).unwrap();
        assert!(found.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn reads_what_windows_gives() {
        use windows_sys::Win32::NetworkManagement::Dns::*;
        let wide = |x: &str| x.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (target, name) = (wide("abc.local"), wide("fn=Kitchen"));
        // Safe: only plain numbers and pointers, for which zero is fine.
        let [mut a, mut srv, mut txt]: [DNS_RECORDW; 3] = unsafe { std::mem::zeroed() };
        a.wType = DNS_TYPE_A;
        a.Data.A.IpAddress = u32::from_ne_bytes([192, 0, 2, 9]);
        srv.wType = DNS_TYPE_SRV;
        srv.Data.SRV = DNS_SRV_DATAW { pNameTarget: target.as_ptr().cast_mut(), wPriority: 0, wWeight: 0, wPort: 8009, Pad: 0 };
        srv.pNext = &mut a;
        txt.wType = DNS_TYPE_TEXT;
        txt.Data.TXT = DNS_TXT_DATAW { dwStringCount: 1, pStringArray: [name.as_ptr().cast_mut()] };
        txt.pNext = &mut srv;
        let speaker = unsafe { records::read(&txt) }.to_speaker().unwrap();
        assert_eq!((speaker.name.as_str(), speaker.host.as_str(), speaker.port), ("Kitchen", "192.0.2.9", 8009));
    }
}
