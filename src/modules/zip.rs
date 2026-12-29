//! A small zip writer: enough of the format for Windows, macOS and phones to open the result.
//! Files are read in pieces, so a large one never sits in memory.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::modules::timezone::Zone;

/// Bytes compressed at a time.
const PIECE: usize = 1 << 20;
/// Formats that are compressed already.
const PACKED: [&str; 24] = [
    "zip", "7z", "rar", "gz", "xz", "zst", "jpg", "jpeg", "png", "webp", "gif", "heic", "avif",
    "mp3", "m4a", "aac", "ogg", "flac", "mp4", "mkv", "mov", "docx", "xlsx", "pptx",
];

#[derive(Debug)]
pub enum ZipError {
    /// Over the 4 GB / 65,535 files the plain format can hold.
    TooBig,
    Io(io::Error),
}

impl From<io::Error> for ZipError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

struct Entry {
    name: String,
    crc: u32,
    packed: u32,
    size: u32,
    at: u32,
    method: u16,
    time: u32,
}

/// Packs files and folders into `out`, which must be empty.
pub fn pack(paths: &[PathBuf], out: &mut (impl Write + Seek)) -> Result<(), ZipError> {
    let mut done: Vec<Entry> = Vec::new();
    let mut names = std::collections::HashSet::new();
    let zone = Zone::local();
    for p in paths {
        let base = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "files".into());
        // Two files of the same name from different folders.
        let mut name = base.clone();
        let mut n = 2;
        while !names.insert(name.to_lowercase()) {
            name = numbered(&base, n);
            n += 1;
        }
        add(p, &name, &zone, out, &mut done)?;
    }
    let start = spot(out)?;
    for e in &done {
        out.write_all(&0x0201_4b50u32.to_le_bytes())?;
        out.write_all(&[20, 0])?;
        write_common(out, e)?;
        // Comment length, disk, attributes.
        out.write_all(&[0u8; 6])?;
        let dir = if e.name.ends_with('/') { 0x10u32 } else { 0 };
        out.write_all(&dir.to_le_bytes())?;
        out.write_all(&e.at.to_le_bytes())?;
        out.write_all(e.name.as_bytes())?;
    }
    let size = spot(out)? - start;
    let count = u16::try_from(done.len()).map_err(|_| ZipError::TooBig)?;
    out.write_all(&0x0605_4b50u32.to_le_bytes())?;
    out.write_all(&[0u8; 4])?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&size.to_le_bytes())?;
    out.write_all(&start.to_le_bytes())?;
    out.write_all(&[0u8; 2])?;
    out.flush()?;
    Ok(())
}

/// "photo.jpg", 2 -> "photo (2).jpg"
pub fn numbered(name: &str, n: usize) -> String {
    match name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) {
        Some((stem, ext)) => format!("{stem} ({n}).{ext}"),
        None => format!("{name} ({n})"),
    }
}

fn spot(out: &mut impl Seek) -> Result<u32, ZipError> {
    u32::try_from(out.stream_position()?).map_err(|_| ZipError::TooBig)
}

fn add(
    path: &Path,
    name: &str,
    zone: &Zone,
    out: &mut (impl Write + Seek),
    done: &mut Vec<Entry>,
) -> Result<(), ZipError> {
    let meta = std::fs::symlink_metadata(path)?;
    // Links inside a folder could lead anywhere, even back up in a circle.
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if done.len() >= u16::MAX as usize {
        return Err(ZipError::TooBig);
    }
    let time = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0x0021_0000, |d| dos_time(zone.to_local(d.as_secs() as i64)));
    let mut e = Entry {
        name: name.into(),
        crc: 0,
        packed: 0,
        size: 0,
        at: spot(out)?,
        method: 0,
        time,
    };
    if meta.is_dir() {
        e.name.push('/');
        write_local(out, &e)?;
        let prefix = e.name.clone();
        done.push(e);
        let mut inside: Vec<_> = std::fs::read_dir(path)?.flatten().collect();
        inside.sort_by_key(|f| f.file_name());
        for f in inside {
            add(
                &f.path(),
                &format!("{prefix}{}", f.file_name().to_string_lossy()),
                zone,
                out,
                done,
            )?;
        }
        return Ok(());
    }
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    e.method = if PACKED.contains(&ext.as_str()) { 0 } else { 8 };
    write_local(out, &e)?;
    let begin = spot(out)?;
    let mut file = File::open(path)?;
    let (mut crc, mut size) = (Crc::new(), 0u64);
    let mut bits = Bits::default();
    let mut piece = vec![0u8; PIECE];
    let mut next = vec![0u8; PIECE];
    let mut n = read_full(&mut file, &mut piece)?;
    loop {
        let m = if n == PIECE {
            read_full(&mut file, &mut next)?
        } else {
            0
        };
        crc.add(&piece[..n]);
        size += n as u64;
        if e.method == 0 {
            out.write_all(&piece[..n])?;
        } else {
            deflate(&piece[..n], m == 0, &mut bits);
            out.write_all(&std::mem::take(&mut bits.out))?;
        }
        spot(out)?;
        if m == 0 {
            break;
        }
        std::mem::swap(&mut piece, &mut next);
        n = m;
    }
    e.size = u32::try_from(size).map_err(|_| ZipError::TooBig)?;
    e.crc = crc.end();
    let end = spot(out)?;
    e.packed = end - begin;
    out.seek(SeekFrom::Start(e.at as u64))?;
    write_local(out, &e)?;
    out.seek(SeekFrom::Start(end as u64))?;
    done.push(e);
    Ok(())
}

fn read_full(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

fn write_local(out: &mut impl Write, e: &Entry) -> Result<(), ZipError> {
    out.write_all(&0x0403_4b50u32.to_le_bytes())?;
    write_common(out, e)?;
    out.write_all(e.name.as_bytes())?;
    Ok(())
}

/// The part both headers share: from the version up to the length of the extra field.
fn write_common(out: &mut impl Write, e: &Entry) -> Result<(), ZipError> {
    out.write_all(&20u16.to_le_bytes())?;
    // Names are UTF-8.
    out.write_all(&0x0800u16.to_le_bytes())?;
    out.write_all(&e.method.to_le_bytes())?;
    for v in [e.time, e.crc, e.packed, e.size] {
        out.write_all(&v.to_le_bytes())?;
    }
    out.write_all(
        &u16::try_from(e.name.len())
            .map_err(|_| ZipError::TooBig)?
            .to_le_bytes(),
    )?;
    out.write_all(&[0u8; 2])?;
    Ok(())
}

/// Local date and time in the zip format: time in the low half, date in the high one.
fn dos_time(local: i64) -> u32 {
    let (y, m, d) = crate::modules::cmdtools::civil_from_days(local.div_euclid(86_400));
    let s = local.rem_euclid(86_400) as u32;
    let y = (y.clamp(1980, 2107) - 1980) as u32;
    let date = (y << 25) | ((m as u32) << 21) | ((d as u32) << 16);
    date | ((s / 3600) << 11) | ((s / 60 % 60) << 5) | (s % 60 / 2)
}

struct Crc {
    table: [u32; 256],
    v: u32,
}

impl Crc {
    fn new() -> Self {
        let table = std::array::from_fn(|i| {
            (0..8).fold(i as u32, |c, _| {
                if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                }
            })
        });
        Self { table, v: !0 }
    }

    fn add(&mut self, data: &[u8]) {
        self.v = data.iter().fold(self.v, |c, b| {
            self.table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8)
        });
    }

    fn end(&self) -> u32 {
        !self.v
    }
}

/// Bits waiting to fill a byte, lowest first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, len: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += len;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }

    /// Huffman codes go in with their highest bit first.
    fn code(&mut self, v: u32, len: u32) {
        self.put(v.reverse_bits() >> (32 - len), len);
    }

    fn align(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }
}

/// Symbol of the fixed code table (RFC 1951, 3.2.6).
fn symbol(b: &mut Bits, s: u32) {
    match s {
        0..=143 => b.code(0x30 + s, 8),
        144..=255 => b.code(0x190 + s - 144, 9),
        256..=279 => b.code(s - 256, 7),
        _ => b.code(0xC0 + s - 280, 8),
    }
}

/// (code, extra bits, value of the extra bits) for a length or a distance: `step` codes share
/// one number of extra bits.
fn bucket(v: u32, step: u32) -> (u32, u32, u32) {
    if v < step * 2 {
        return (v, 0, 0);
    }
    let extra = v.ilog2() - step.ilog2();
    let code = extra * step + (v >> extra);
    (code, extra, v & ((1 << extra) - 1))
}

/// One piece as a compressed block, or as plain bytes when that is smaller.
fn deflate(data: &[u8], last: bool, b: &mut Bits) {
    let (kept, acc, n) = (b.out.len(), b.acc, b.n);
    b.put(last as u32, 1);
    b.put(1, 2);
    const WINDOW: usize = 32_768;
    const HASH: usize = 1 << 15;
    let hash = |i: usize| {
        ((data[i] as usize) << 10 ^ (data[i + 1] as usize) << 5 ^ data[i + 2] as usize) & (HASH - 1)
    };
    let mut head = vec![u32::MAX; HASH];
    let mut prev = vec![u32::MAX; data.len()];
    let mut i = 0;
    while i < data.len() {
        let (mut best, mut dist) = (0, 0);
        if i + 3 <= data.len() {
            let max = (data.len() - i).min(258);
            let mut at = head[hash(i)];
            for _ in 0..32 {
                if at == u32::MAX || i - at as usize > WINDOW {
                    break;
                }
                let a = at as usize;
                if best == 0 || data[a + best.min(max - 1)] == data[i + best.min(max - 1)] {
                    let len = (0..max).take_while(|k| data[a + k] == data[i + k]).count();
                    if len > best {
                        (best, dist) = (len, i - a);
                        if len == max {
                            break;
                        }
                    }
                }
                at = prev[a];
            }
        }
        let step = if best >= 3 {
            let (code, extra, v) = if best == 258 {
                (28, 0, 0)
            } else {
                bucket(best as u32 - 3, 4)
            };
            symbol(b, 257 + code);
            b.put(v, extra);
            let (code, extra, v) = bucket(dist as u32 - 1, 2);
            b.code(code, 5);
            b.put(v, extra);
            best
        } else {
            symbol(b, data[i] as u32);
            1
        };
        #[allow(clippy::needless_range_loop)]
        for k in i..i + step {
            if k + 3 <= data.len() {
                let h = hash(k);
                prev[k] = head[h];
                head[h] = k as u32;
            }
        }
        i += step;
    }
    symbol(b, 256);
    if b.out.len() - kept > data.len() + data.len() / 65_535 * 5 + 5 {
        b.out.truncate(kept);
        (b.acc, b.n) = (acc, n);
        stored(data, last, b);
    }
    if last {
        b.align();
    }
}

fn stored(data: &[u8], last: bool, b: &mut Bits) {
    let mut parts = data.chunks(65_535).peekable();
    while let Some(p) = parts.next() {
        b.put((last && parts.peek().is_none()) as u32, 1);
        b.put(0, 2);
        b.align();
        let len = p.len() as u16;
        b.out.extend_from_slice(&len.to_le_bytes());
        b.out.extend_from_slice(&(!len).to_le_bytes());
        b.out.extend_from_slice(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads fixed and stored blocks back, straight from the RFC's tables.
    fn inflate(src: &[u8]) -> Vec<u8> {
        const LEN: [(usize, u32); 29] = [
            (3, 0),
            (4, 0),
            (5, 0),
            (6, 0),
            (7, 0),
            (8, 0),
            (9, 0),
            (10, 0),
            (11, 1),
            (13, 1),
            (15, 1),
            (17, 1),
            (19, 2),
            (23, 2),
            (27, 2),
            (31, 2),
            (35, 3),
            (43, 3),
            (51, 3),
            (59, 3),
            (67, 4),
            (83, 4),
            (99, 4),
            (115, 4),
            (131, 5),
            (163, 5),
            (195, 5),
            (227, 5),
            (258, 0),
        ];
        const DIST: [(usize, u32); 30] = [
            (1, 0),
            (2, 0),
            (3, 0),
            (4, 0),
            (5, 1),
            (7, 1),
            (9, 2),
            (13, 2),
            (17, 3),
            (25, 3),
            (33, 4),
            (49, 4),
            (65, 5),
            (97, 5),
            (129, 6),
            (193, 6),
            (257, 7),
            (385, 7),
            (513, 8),
            (769, 8),
            (1025, 9),
            (1537, 9),
            (2049, 10),
            (3073, 10),
            (4097, 11),
            (6145, 11),
            (8193, 12),
            (12289, 12),
            (16385, 13),
            (24577, 13),
        ];
        let mut at = 0usize;
        let mut bit = |n: u32| -> usize {
            (0..n).fold(0, |v, k| {
                let b = (src[at / 8] >> (at % 8)) as usize & 1;
                at += 1;
                v | b << k
            })
        };
        let mut out: Vec<u8> = Vec::new();
        loop {
            let last = bit(1) == 1;
            if bit(2) == 0 {
                // `bit` cannot tell where it is, so stored blocks are checked in their own test.
                panic!("stored block");
            }
            loop {
                let mut c = (0..7).fold(0, |v, _| v << 1 | bit(1));
                let s = if c <= 0x17 {
                    256 + c
                } else {
                    c = c << 1 | bit(1);
                    match c {
                        0x30..=0xBF => c - 0x30,
                        0xC0..=0xC7 => 280 + c - 0xC0,
                        _ => 144 + (c << 1 | bit(1)) - 0x190,
                    }
                };
                match s {
                    0..=255 => out.push(s as u8),
                    256 => break,
                    _ => {
                        let (base, extra) = LEN[s - 257];
                        let len = base + bit(extra);
                        let d = (0..5).fold(0, |v, _| v << 1 | bit(1));
                        let (base, extra) = DIST[d];
                        let dist = base + bit(extra);
                        for _ in 0..len {
                            out.push(out[out.len() - dist]);
                        }
                    }
                }
            }
            if last {
                return out;
            }
        }
    }

    #[test]
    fn compressed_bytes_come_back_the_same() {
        let mut text = Vec::new();
        for i in 0..9000u32 {
            text.extend_from_slice(format!("line {} of {} ", i * 7919 % 1000, i % 13).as_bytes());
        }
        // Lengths and distances of every size.
        text.extend(std::iter::repeat_n(b'a', 1000));
        let copy = text[..40_000].to_vec();
        text.extend(copy);
        for (data, pieces) in [
            (text.as_slice(), 1),
            (&text, 3),
            (b"", 1),
            (b"ab", 1),
            (&[200u8; 700], 1),
        ] {
            let mut b = Bits::default();
            let parts: Vec<_> = data.chunks((data.len() / pieces).max(1)).collect();
            if parts.is_empty() {
                deflate(&[], true, &mut b);
            }
            for (i, p) in parts.iter().enumerate() {
                deflate(p, i + 1 == parts.len(), &mut b);
            }
            assert_eq!(inflate(&b.out), data, "{} bytes in {pieces}", data.len());
        }
        let mut b = Bits::default();
        deflate(&text, true, &mut b);
        assert!(
            b.out.len() < text.len() / 3,
            "{} of {}",
            b.out.len(),
            text.len()
        );
    }

    #[test]
    fn noise_is_kept_as_it_is() {
        let mut x = 1u32;
        let noise: Vec<u8> = (0..70_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        let mut b = Bits::default();
        deflate(&noise, true, &mut b);
        assert_eq!(b.out.len(), noise.len() + 10);
        assert_eq!(&b.out[..5], &[0, 0xFF, 0xFF, 0, 0]);
        assert_eq!(&b.out[5..65_540], &noise[..65_535]);
        assert_eq!(b.out[65_540], 1);
    }

    #[test]
    fn checksum_and_date() {
        let mut c = Crc::new();
        c.add(b"123456789");
        assert_eq!(c.end(), 0xCBF4_3926);
        assert_eq!(dos_time(0) >> 25, 0);
        // 2026-12-30 13:45:58
        assert_eq!(
            dos_time(1_798_638_358),
            46 << 25 | 12 << 21 | 30 << 16 | 13 << 11 | 45 << 5 | 29
        );
        assert_eq!(numbered("photo.jpg", 2), "photo (2).jpg");
        assert_eq!(numbered(".profile", 2), ".profile (2)");
    }

    /// Windows' own unpacker reads the result, names with accents included.
    #[test]
    fn windows_can_open_it() {
        let dir = std::env::temp_dir().join(format!("inkpill-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in").join("sub")).unwrap();
        let text = "The same words again and again. ".repeat(60_000);
        std::fs::write(dir.join("in").join("notes.txt"), &text).unwrap();
        std::fs::write(dir.join("in").join("sub").join("é ✓.txt"), "hi").unwrap();
        std::fs::write(dir.join("notes.txt"), "other").unwrap();
        let mut f = File::create(dir.join("out.zip")).unwrap();
        pack(
            &[
                dir.join("in"),
                dir.join("notes.txt"),
                dir.join("in").join("notes.txt"),
            ],
            &mut f,
        )
        .unwrap();
        drop(f);
        assert!(std::fs::metadata(dir.join("out.zip")).unwrap().len() < 40_000);
        let script = format!(
            "Add-Type -A System.IO.Compression.FileSystem; [IO.Compression.ZipFile]::ExtractToDirectory('{0}\\out.zip','{0}\\back')",
            dir.display()
        );
        let ok = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
            .unwrap();
        assert!(ok.success());
        let back = dir.join("back");
        assert_eq!(
            std::fs::read_to_string(back.join("in").join("notes.txt")).unwrap(),
            text
        );
        assert_eq!(
            std::fs::read_to_string(back.join("in").join("sub").join("é ✓.txt")).unwrap(),
            "hi"
        );
        assert_eq!(
            std::fs::read_to_string(back.join("notes.txt")).unwrap(),
            "other"
        );
        assert_eq!(
            std::fs::read_to_string(back.join("notes (2).txt")).unwrap(),
            text
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
