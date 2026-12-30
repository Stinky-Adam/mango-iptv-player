//! The Mac searches the network for speakers itself (Bonjour), after asking the user once whether this app may.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::net::ToSocketAddrs;
use std::ptr;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use super::Record;

const ADDED: u32 = 2;
const NOT_ALLOWED: i32 = -65570;

type Search = *mut c_void;
type Found = extern "C" fn(Search, u32, u32, i32, *const c_char, *const c_char, *const c_char, *mut c_void);
type Resolved = extern "C" fn(Search, u32, u32, i32, *const c_char, *const c_char, u16, u16, *const u8, *mut c_void);

// Part of macOS, from dns_sd.h.
unsafe extern "C" {
    fn DNSServiceBrowse(
        search: *mut Search,
        flags: u32,
        network: u32,
        kind: *const c_char,
        domain: *const c_char,
        found: Found,
        context: *mut c_void,
    ) -> i32;
    fn DNSServiceResolve(
        search: *mut Search,
        flags: u32,
        network: u32,
        name: *const c_char,
        kind: *const c_char,
        domain: *const c_char,
        resolved: Resolved,
        context: *mut c_void,
    ) -> i32;
    fn DNSServiceRefSockFD(search: Search) -> c_int;
    fn DNSServiceProcessResult(search: Search) -> i32;
    fn DNSServiceRefDeallocate(search: Search);
}

#[derive(Default)]
struct Answers {
    /// The network it's on, its name, kind and domain.
    names: Vec<(u32, CString, CString, CString)>,
    records: Vec<Record>,
    problem: i32,
}

/// Stops when dropped.
struct Running(Search);

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: it was started, and nothing uses it anymore.
        unsafe { DNSServiceRefDeallocate(self.0) };
    }
}

pub fn search(kind: &str, time: Duration) -> Result<Vec<Record>> {
    let kind = CString::new(kind.trim_end_matches(".local"))?;
    let mut answers = Answers::default();
    let context = (&raw mut answers).cast::<c_void>();
    let mut running = Vec::new();
    let until = Instant::now() + time;

    // SAFETY: the answers only come during `DNSServiceProcessResult`, on this thread, and `answers` outlives every search.
    unsafe {
        let mut browse = ptr::null_mut();
        check(DNSServiceBrowse(&mut browse, 0, 0, kind.as_ptr(), c"local".as_ptr(), found, context))?;
        running.push(Running(browse));
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let mut sockets: Vec<_> =
                running.iter().map(|x| libc::pollfd { fd: DNSServiceRefSockFD(x.0), events: libc::POLLIN, revents: 0 }).collect();
            // It may be interrupted, and then just looks again.
            if libc::poll(sockets.as_mut_ptr(), sockets.len() as _, left.as_millis() as c_int + 1) <= 0 {
                continue;
            }
            for (search, socket) in running.iter().zip(&sockets) {
                if socket.revents != 0 {
                    check(DNSServiceProcessResult(search.0))?;
                }
            }
            // The menu then says where to allow it.
            if (*context.cast::<Answers>()).problem == NOT_ALLOWED {
                break;
            }
            check((*context.cast::<Answers>()).problem)?;
            for (network, name, kind, domain) in std::mem::take(&mut (*context.cast::<Answers>()).names) {
                let mut one = ptr::null_mut();
                check(DNSServiceResolve(&mut one, 0, network, name.as_ptr(), kind.as_ptr(), domain.as_ptr(), resolved, context))?;
                running.push(Running(one));
            }
        }
    }
    drop(running);

    for record in &mut answers.records {
        // It has just answered, so the Mac knows this already.
        let addresses = record.target.as_ref().and_then(|x| (x.0.as_str(), x.1).to_socket_addrs().ok());
        record.address = addresses.and_then(|mut x| x.find(|x| x.is_ipv4())).map(|x| x.ip());
    }
    Ok(answers.records)
}

fn check(result: i32) -> Result<()> {
    match result {
        0 => Ok(()),
        _ => bail!("Your Mac couldn't search the network for speakers ({result})"),
    }
}

extern "C" fn found(
    _: Search,
    flags: u32,
    network: u32,
    problem: i32,
    name: *const c_char,
    kind: *const c_char,
    domain: *const c_char,
    context: *mut c_void,
) {
    // SAFETY: `search` gave its own `Answers`, and the texts are complete unless there is a problem.
    unsafe {
        let answers = &mut *context.cast::<Answers>();
        if problem != 0 {
            answers.problem = problem;
        } else if flags & ADDED != 0 {
            answers.names.push((network, CStr::from_ptr(name).into(), CStr::from_ptr(kind).into(), CStr::from_ptr(domain).into()));
        }
    }
}

extern "C" fn resolved(
    _: Search,
    _: u32,
    _: u32,
    problem: i32,
    _: *const c_char,
    host: *const c_char,
    port: u16,
    length: u16,
    texts: *const u8,
    context: *mut c_void,
) {
    if problem != 0 {
        return;
    }
    // SAFETY: as above, and there are `length` bytes of texts.
    unsafe {
        let texts = if length == 0 { &[] } else { std::slice::from_raw_parts(texts, length.into()) };
        (*context.cast::<Answers>()).records.push(Record {
            texts: read_texts(texts),
            target: Some((CStr::from_ptr(host).to_string_lossy().into_owned(), u16::from_be(port))),
            address: None,
        });
    }
}

/// Each text has its length before it.
fn read_texts(mut left: &[u8]) -> Vec<String> {
    let mut texts = Vec::new();
    while let Some((&length, rest)) = left.split_first() {
        let Some((text, rest)) = rest.split_at_checked(length.into()) else { break };
        texts.push(String::from_utf8_lossy(text).into_owned());
        left = rest;
    }
    texts
}

#[cfg(test)]
mod test_speakers {
    use super::*;

    #[test]
    fn reads_texts() {
        assert_eq!(read_texts(b"\x0afn=Kitchen\x04ca=4"), ["fn=Kitchen", "ca=4"]);
        // Cut off.
        assert_eq!(read_texts(b"\x04ca=4\x09fn"), ["ca=4"]);
        assert!(read_texts(b"").is_empty());
    }

    /// Something that nobody has, so only the searching itself is tried.
    #[test]
    fn searches_with_the_mac() {
        assert!(search("_mango-nothing._tcp.local", Duration::from_millis(300)).unwrap().is_empty());
    }

    /// Announces itself, and has to be found with everything it says.
    #[test]
    fn finds_what_is_announced() {
        let mut announcer = std::process::Command::new("/usr/bin/dns-sd")
            .args(["-R", "Pretend", "_mango-speaker._tcp", "local", "8123", "id=1", "fn=Living Room", "ca=4"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let found = search("_mango-speaker._tcp.local", Duration::from_secs(2));
        _ = announcer.kill();
        _ = announcer.wait();
        let speaker = found.unwrap().iter().find_map(Record::to_speaker).unwrap();
        assert_eq!((speaker.name.as_str(), speaker.port, speaker.tv), ("Living Room", 8123, false));
        assert!(speaker.host.parse::<std::net::Ipv4Addr>().is_ok(), "{}", speaker.host);
    }
}
