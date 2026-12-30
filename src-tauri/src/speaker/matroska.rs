//! Takes the sound out of what the player sends, and finds out which moment it begins with. That is Matroska, or
//! MPEG-TS for channels: Matroska can't begin with their AAC sound when it's sent instead of written to a file.

const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_a966;
const TIMESTAMP_SCALE: u32 = 0x2a_d7b1;
const TRACKS: u32 = 0x1654_ae6b;
const TRACK: u32 = 0xae;
const TRACK_NUMBER: u32 = 0xd7;
const TRACK_KIND: u32 = 0x83;
const CLUSTER: u32 = 0x1f43_b675;
const CLUSTER_TIME: u32 = 0xe7;
const SIMPLE_BLOCK: u32 = 0xa3;
const BLOCK_GROUP: u32 = 0xa0;
const BLOCK: u32 = 0xa1;

const PICTURE: u64 = 1;
const SOUND: u64 = 2;
/// Pictures aren't stored in the order they're shown in. The earliest is among the first few.
const ENOUGH_PICTURES: usize = 12;
const DEFAULT_SCALE: u64 = 1_000_000;

/// MPEG-TS consists of packets of this length, which all start with the same byte.
const PACKET: usize = 188;
const PACKET_START: u8 = 0x47;
/// How MPEG-TS calls the kinds of pictures and sound.
const TS_PICTURES: [u8; 5] = [0x01, 0x02, 0x10, 0x1b, 0x24];
const TS_SOUNDS: [u8; 7] = [0x03, 0x04, 0x0f, 0x11, 0x81, 0x82, 0x87];

/// Seconds, on the clock of the file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beginning {
    /// The earliest picture, or the sound when there are none. The player says when this was.
    pub first: f64,
    pub sound: f64,
}

pub struct Reader {
    /// What isn't complete yet.
    waiting: Vec<u8>,
    kept: Vec<u8>,
    scale: u64,
    /// The number and kind of each track.
    tracks: Vec<(u64, u64)>,
    cluster: i64,
    sound: Option<i64>,
    earliest: Option<i64>,
    pictures: usize,
    /// Only in MPEG-TS: which packets say what the tracks are.
    map: Option<u64>,
    is_ts: bool,
}

struct Element {
    id: u32,
    /// None when it goes on until something else begins.
    size: Option<usize>,
    header: usize,
}

/// A number of which the first byte says how long it is.
fn read_number(from: &[u8], keep_marker: bool) -> Option<(u64, usize)> {
    let first = *from.first()?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 || from.len() < length {
        return None;
    }
    let marker = if keep_marker { 0 } else { 0x80u8 >> (length - 1) };
    let start = u64::from(first & !marker);
    Some((from[1..length].iter().fold(start, |sum, x| sum << 8 | u64::from(*x)), length))
}

fn read_element(from: &[u8]) -> Option<Element> {
    let (id, id_length) = read_number(from, true)?;
    let (size, size_length) = read_number(&from[id_length..], false)?;
    let unknown = size == (1 << (7 * size_length)) - 1;
    Some(Element {
        id: id as u32,
        size: (!unknown).then_some(size as usize),
        header: id_length + size_length,
    })
}

/// Of something that goes on until the next one begins.
const NO_SIZE: [u8; 8] = [0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];

fn write_size(size: usize) -> [u8; 8] {
    (size as u64 | 1 << 56).to_be_bytes()
}

/// Its kind, how long its header is and where it ends.
fn read_whole(from: &[u8]) -> Option<(u32, usize, usize)> {
    let element = read_element(from)?;
    let end = element.header.checked_add(element.size?)?;
    (end <= from.len()).then_some((element.id, element.header, end))
}

fn find_in(mut value: &[u8], wanted: u32) -> Option<&[u8]> {
    while let Some((id, header, end)) = read_whole(value) {
        if id == wanted {
            return Some(&value[header..end]);
        }
        value = &value[end..];
    }
    None
}

fn to_number(bytes: &[u8]) -> u64 {
    bytes.iter().take(8).fold(0, |sum, x| sum << 8 | u64::from(*x))
}

/// The number of a track in MPEG-TS.
fn read_id(from: &[u8]) -> u64 {
    u64::from(from[0] & 0x1f) << 8 | u64::from(from[1])
}

/// The moment in milliseconds that a piece of MPEG-TS is for, if a piece begins here.
fn read_time(piece: &[u8]) -> Option<i64> {
    let time = piece.get(9..14).filter(|_| piece.starts_with(&[0, 0, 1]) && piece[7] & 0x80 != 0)?;
    let bits = |at: usize| i64::from(time[at]);
    Some(((bits(0) >> 1 & 7) << 30 | bits(1) << 22 | (bits(2) >> 1) << 15 | bits(3) << 7 | bits(4) >> 1) / 90)
}

impl Reader {
    pub fn new() -> Self {
        Self {
            waiting: Vec::new(),
            kept: Vec::new(),
            scale: DEFAULT_SCALE,
            tracks: Vec::new(),
            cluster: 0,
            sound: None,
            earliest: None,
            pictures: 0,
            map: None,
            is_ts: false,
        }
    }

    /// Give it whatever arrives.
    pub fn read(&mut self, data: &[u8]) {
        self.waiting.extend(data);
        let waiting = std::mem::take(&mut self.waiting);
        self.is_ts |= waiting.first() == Some(&PACKET_START);
        let mut at = 0;
        while self.is_ts && let Some(packet) = waiting.get(at..at + PACKET) {
            if self.take_packet(packet).is_none_or(|kind| kind == SOUND) {
                self.kept.extend(packet);
            }
            at += PACKET;
        }
        while !self.is_ts && let Some(element) = read_element(&waiting[at..]) {
            let start = at + element.header;
            if element.id == SEGMENT || element.id == CLUSTER {
                // Gets smaller without the pictures.
                self.kept.extend(element.id.to_be_bytes());
                self.kept.extend(NO_SIZE);
                at = start;
                continue;
            }
            let Some(end) = element.size.and_then(|x| start.checked_add(x)).filter(|x| *x <= waiting.len()) else {
                break;
            };
            self.take(element.id, &waiting[at..end], element.header);
            at = end;
        }
        self.waiting = waiting[at..].to_vec();
    }

    /// What ffmpeg calls it.
    pub fn get_format(&self) -> &'static str {
        if self.is_ts { "mpegts" } else { "matroska" }
    }

    /// The kind of the track it belongs to, if any.
    fn take_packet(&mut self, packet: &[u8]) -> Option<u64> {
        let id = read_id(&packet[1..]);
        let begins = packet[1] & 0x40 != 0;
        let start = if packet[3] & 0x20 != 0 { 5 + usize::from(packet[4]) } else { 4 };
        let value = packet.get(start..).filter(|_| begins && packet[3] & 0x10 != 0).unwrap_or_default();
        if id == 0 || self.map == Some(id) {
            if self.tracks.is_empty() {
                _ = self.take_table(id, value);
            }
            return None;
        }
        let kind = self.tracks.iter().find(|x| x.0 == id)?.1;
        if let Some(time) = read_time(value) {
            self.take_time(kind, time);
        }
        Some(kind)
    }

    /// The first table says where the second is, which lists the tracks.
    fn take_table(&mut self, id: u64, value: &[u8]) -> Option<()> {
        let table = value.get(1 + usize::from(*value.first()?)..)?;
        let length = |at: usize| Some((usize::from(*table.get(at)?) & 0xf) << 8 | usize::from(*table.get(at + 1)?));
        if id == 0 {
            self.map = Some(read_id(table.get(10..12)?));
            return Some(());
        }
        // Ends with a checksum.
        let end = (length(1)? + 3).checked_sub(4)?;
        let mut at = 12 + length(10)?;
        while at + 5 <= end {
            let kind = match table.get(at)? {
                x if TS_PICTURES.contains(x) => PICTURE,
                x if TS_SOUNDS.contains(x) => SOUND,
                _ => 0,
            };
            self.tracks.push((read_id(table.get(at + 1..at + 3)?), kind));
            at += 5 + length(at + 3)?;
        }
        Some(())
    }

    /// The same, with nothing but the sound.
    pub fn take_kept(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.kept)
    }

    fn take(&mut self, id: u32, whole: &[u8], header: usize) {
        let value = &whole[header..];
        match id {
            INFO => {
                if let Some(scale) = find_in(value, TIMESTAMP_SCALE) {
                    self.scale = to_number(scale).max(1);
                }
            }
            CLUSTER_TIME => self.cluster = to_number(value) as i64,
            TRACKS => {
                let kept = self.take_tracks(value);
                self.kept.extend(TRACKS.to_be_bytes());
                self.kept.extend(write_size(kept.len()));
                self.kept.extend(kept);
                return;
            }
            SIMPLE_BLOCK | BLOCK_GROUP => {
                let block = if id == BLOCK_GROUP { find_in(value, BLOCK) } else { Some(value) };
                if block.and_then(|x| self.take_block(x)) != Some(SOUND) {
                    return;
                }
            }
            _ => {}
        }
        self.kept.extend(whole);
    }

    /// Returns those with sound.
    fn take_tracks(&mut self, mut value: &[u8]) -> Vec<u8> {
        let mut kept = Vec::new();
        while let Some((id, header, end)) = read_whole(value) {
            if id == TRACK {
                let track = &value[header..end];
                let number = |id| find_in(track, id).map(to_number).unwrap_or_default();
                let kind = number(TRACK_KIND);
                self.tracks.push((number(TRACK_NUMBER), kind));
                if kind == SOUND {
                    kept.extend(&value[..end]);
                }
            }
            value = &value[end..];
        }
        kept
    }

    fn take_block(&mut self, value: &[u8]) -> Option<u64> {
        let (track, length) = read_number(value, false)?;
        let time = value.get(length..length + 2)?;
        let time = self.cluster + i64::from(i16::from_be_bytes([time[0], time[1]]));
        let kind = self.tracks.iter().find(|x| x.0 == track)?.1;
        self.take_time(kind, time);
        Some(kind)
    }

    fn take_time(&mut self, kind: u64, time: i64) {
        match kind {
            PICTURE => {
                self.pictures += 1;
                self.earliest = Some(self.earliest.map_or(time, |x| x.min(time)));
            }
            SOUND => {
                self.sound.get_or_insert(time);
            }
            _ => {}
        }
    }

    /// Nothing until enough has arrived.
    pub fn get_beginning(&self) -> Option<Beginning> {
        let sound = self.sound?;
        let has_pictures = self.tracks.iter().any(|x| x.1 == PICTURE);
        if has_pictures && self.pictures < ENOUGH_PICTURES {
            return None;
        }
        let to_seconds = |time: i64| time as f64 * self.scale as f64 / 1e9;
        Some(Beginning {
            first: to_seconds(self.earliest.unwrap_or(sound)),
            sound: to_seconds(sound),
        })
    }
}

#[cfg(test)]
mod test_matroska {
    use super::*;

    fn element(id: &[u8], value: &[u8]) -> Vec<u8> {
        let mut whole = id.to_vec();
        whole.push(0x40 | (value.len() >> 8) as u8);
        whole.push(value.len() as u8);
        whole.extend(value);
        whole
    }

    fn block(track: u8, time: i16) -> Vec<u8> {
        let mut value = vec![0x80 | track];
        value.extend(time.to_be_bytes());
        value.extend([0, 1, 2, 3]);
        element(&[0xa3], &value)
    }

    fn file(tracks: &[(u8, u8)], blocks: &[(u8, i16)]) -> Vec<u8> {
        let tracks: Vec<u8> = tracks
            .iter()
            .flat_map(|(number, kind)| element(&[0xae], &[element(&[0xd7], &[*number]), element(&[0x83], &[*kind])].concat()))
            .collect();
        let mut file = element(&[0x1a, 0x45, 0xdf, 0xa3], b"header");
        // Without a size, as nobody knows yet how long it gets.
        file.extend([0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        file.extend(element(&[0x16, 0x54, 0xae, 0x6b], &tracks));
        file.extend([0x1f, 0x43, 0xb6, 0x75, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        file.extend(element(&[0xe7], &[0x03, 0xe8]));
        file.extend(blocks.iter().flat_map(|(track, time)| block(*track, *time)));
        file
    }

    #[test]
    fn finds_the_first_picture_and_sound() {
        let mut blocks = vec![(1, 120), (1, 40), (1, 80), (2, 65), (2, 90)];
        blocks.extend((0..12).map(|i| (1, 160 + i * 40)));
        let file = file(&[(1, 1), (2, 2)], &blocks);
        let mut reader = Reader::new();
        // Arriving bit by bit.
        file.iter().for_each(|x| reader.read(&[*x]));
        assert_eq!(reader.get_beginning(), Some(Beginning { first: 1.04, sound: 1.065 }));
        // Nothing but the sound is left, with the same times.
        let kept = reader.take_kept();
        let mut again = Reader::new();
        again.read(&kept);
        assert_eq!(again.tracks, [(2, SOUND)]);
        assert_eq!(again.get_beginning(), Some(Beginning { first: 1.065, sound: 1.065 }));
        assert_eq!(kept.windows(8).filter(|x| *x == block(2, 65)[..8].to_vec()).count(), 1);
        assert!(!kept.windows(8).any(|x| *x == block(1, 40)[..8].to_vec()));
    }

    #[test]
    fn needs_no_pictures_for_radio() {
        let file = file(&[(1, 2)], &[(1, 24)]);
        let mut reader = Reader::new();
        reader.read(&file);
        assert_eq!(reader.get_beginning(), Some(Beginning { first: 1.024, sound: 1.024 }));
    }

    #[test]
    fn waits_for_sound() {
        let file = file(&[(1, 1)], &[(1, 0); 30]);
        let mut reader = Reader::new();
        reader.read(&file);
        assert_eq!(reader.get_beginning(), None);
    }
}
