//! A streaming ZIP writer without compression (method "store"), with ZIP64 where a size or
//! offset needs it (SPECIFICATION.md 9.4). The audio files are large and hardly compress, so
//! the archive is only a container. Sizes are known in advance, the CRC goes into a data
//! descriptor after each file, so nothing is held in memory.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;

pub struct ZipEntry {
    /// Name inside the archive (no directories).
    pub name: String,
    pub path: PathBuf,
    /// Size of the file; it must not change while it is written.
    pub size: u64,
}

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
static CRC_TABLE: [u32; 256] = crc_table();

pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    for b in data {
        c = CRC_TABLE[((c ^ u32::from(*b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

struct Counting<'a, W: Write> {
    w: &'a mut W,
    pos: u64,
}

impl<W: Write> Counting<'_, W> {
    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.w.write_all(b)?;
        self.pos += b.len() as u64;
        Ok(())
    }
}

const DOS_DATE: u16 = (1 << 5) | 1; // 1980-01-01
const FLAGS: u16 = 0x0008 | 0x0800; // data descriptor, UTF-8 names
const BIG: u64 = 0xFFFF_FFFF;

/// Write the archive. `stop` is asked between chunks; `true` ends with an error.
pub fn write_zip<W: Write>(
    out: &mut W,
    entries: &[ZipEntry],
    stop: &dyn Fn() -> bool,
) -> io::Result<()> {
    let mut o = Counting { w: out, pos: 0 };
    struct Done {
        offset: u64,
        crc: u32,
        size: u64,
    }
    let mut done = Vec::new();
    for e in entries {
        let offset = o.pos;
        let z64 = e.size >= BIG;
        let name = e.name.as_bytes();
        let mut h = Vec::new();
        h.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        h.extend_from_slice(&(if z64 { 45u16 } else { 20 }).to_le_bytes());
        h.extend_from_slice(&FLAGS.to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes()); // store
        h.extend_from_slice(&0u16.to_le_bytes()); // time
        h.extend_from_slice(&DOS_DATE.to_le_bytes());
        h.extend_from_slice(&0u32.to_le_bytes()); // crc (descriptor)
        let sz = if z64 { u32::MAX } else { 0 };
        h.extend_from_slice(&sz.to_le_bytes());
        h.extend_from_slice(&sz.to_le_bytes());
        h.extend_from_slice(&(name.len() as u16).to_le_bytes());
        h.extend_from_slice(&(if z64 { 20u16 } else { 0 }).to_le_bytes());
        h.extend_from_slice(name);
        if z64 {
            h.extend_from_slice(&1u16.to_le_bytes());
            h.extend_from_slice(&16u16.to_le_bytes());
            h.extend_from_slice(&[0u8; 16]);
        }
        o.put(&h)?;
        let mut f = File::open(&e.path)?;
        let mut buf = vec![0u8; 256 * 1024];
        let (mut crc, mut size) = (0u32, 0u64);
        loop {
            if stop() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
            }
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            crc = crc32_update(crc, &buf[..n]);
            size += n as u64;
            o.put(&buf[..n])?;
        }
        if size != e.size {
            return Err(io::Error::other(format!("{} changed while read", e.name)));
        }
        let mut d = Vec::new();
        d.extend_from_slice(&0x0807_4b50u32.to_le_bytes());
        d.extend_from_slice(&crc.to_le_bytes());
        if z64 {
            d.extend_from_slice(&size.to_le_bytes());
            d.extend_from_slice(&size.to_le_bytes());
        } else {
            d.extend_from_slice(&(size as u32).to_le_bytes());
            d.extend_from_slice(&(size as u32).to_le_bytes());
        }
        o.put(&d)?;
        done.push(Done { offset, crc, size });
    }
    let cd_start = o.pos;
    for (e, d) in entries.iter().zip(&done) {
        let name = e.name.as_bytes();
        let (big_size, big_off) = (d.size >= BIG, d.offset >= BIG);
        let mut extra = Vec::new();
        if big_size || big_off {
            let mut body = Vec::new();
            if big_size {
                body.extend_from_slice(&d.size.to_le_bytes());
                body.extend_from_slice(&d.size.to_le_bytes());
            }
            if big_off {
                body.extend_from_slice(&d.offset.to_le_bytes());
            }
            extra.extend_from_slice(&1u16.to_le_bytes());
            extra.extend_from_slice(&(body.len() as u16).to_le_bytes());
            extra.extend_from_slice(&body);
        }
        let mut c = Vec::new();
        c.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        c.extend_from_slice(&45u16.to_le_bytes()); // made by
        c.extend_from_slice(&(if big_size || big_off { 45u16 } else { 20 }).to_le_bytes());
        c.extend_from_slice(&FLAGS.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&DOS_DATE.to_le_bytes());
        c.extend_from_slice(&d.crc.to_le_bytes());
        let s32 = if big_size { u32::MAX } else { d.size as u32 };
        c.extend_from_slice(&s32.to_le_bytes());
        c.extend_from_slice(&s32.to_le_bytes());
        c.extend_from_slice(&(name.len() as u16).to_le_bytes());
        c.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        c.extend_from_slice(&[0u8; 2 + 2 + 2 + 4]); // comment, disk, internal, external
        let off32 = if big_off { u32::MAX } else { d.offset as u32 };
        c.extend_from_slice(&off32.to_le_bytes());
        c.extend_from_slice(name);
        c.extend_from_slice(&extra);
        o.put(&c)?;
    }
    let cd_size = o.pos - cd_start;
    let n = entries.len() as u64;
    let z64 = cd_start >= BIG || n >= 0xFFFF || cd_size >= BIG;
    if z64 {
        let rec_at = o.pos;
        let mut z = Vec::new();
        z.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
        z.extend_from_slice(&44u64.to_le_bytes());
        z.extend_from_slice(&45u16.to_le_bytes());
        z.extend_from_slice(&45u16.to_le_bytes());
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&cd_size.to_le_bytes());
        z.extend_from_slice(&cd_start.to_le_bytes());
        z.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&rec_at.to_le_bytes());
        z.extend_from_slice(&1u32.to_le_bytes());
        o.put(&z)?;
    }
    let mut e = Vec::new();
    e.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    e.extend_from_slice(&[0u8; 4]);
    let n16 = if z64 { 0xFFFF } else { n as u16 };
    e.extend_from_slice(&n16.to_le_bytes());
    e.extend_from_slice(&n16.to_le_bytes());
    e.extend_from_slice(&(if z64 { u32::MAX } else { cd_size as u32 }).to_le_bytes());
    e.extend_from_slice(&(if z64 { u32::MAX } else { cd_start as u32 }).to_le_bytes());
    e.extend_from_slice(&0u16.to_le_bytes());
    o.put(&e)?;
    o.w.flush()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_known_value() {
        assert_eq!(crc32_update(0, b"123456789"), 0xCBF4_3926);
        let half = crc32_update(0, b"1234");
        assert_eq!(crc32_update(half, b"56789"), 0xCBF4_3926);
    }

    /// Read a stored archive through its central directory.
    pub(crate) fn read_zip(z: &[u8]) -> Vec<(String, Vec<u8>, u32)> {
        let eocd = z.windows(4).rposition(|w| w == b"PK\x05\x06").unwrap();
        let n = u16::from_le_bytes([z[eocd + 10], z[eocd + 11]]) as usize;
        let mut pos = u32::from_le_bytes(z[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        let mut out = Vec::new();
        for _ in 0..n {
            assert_eq!(&z[pos..pos + 4], b"PK\x01\x02");
            let crc = u32::from_le_bytes(z[pos + 16..pos + 20].try_into().unwrap());
            let size = u32::from_le_bytes(z[pos + 24..pos + 28].try_into().unwrap()) as usize;
            let nl = u16::from_le_bytes([z[pos + 28], z[pos + 29]]) as usize;
            let el = u16::from_le_bytes([z[pos + 30], z[pos + 31]]) as usize;
            let off = u32::from_le_bytes(z[pos + 42..pos + 46].try_into().unwrap()) as usize;
            let name = String::from_utf8(z[pos + 46..pos + 46 + nl].to_vec()).unwrap();
            let lnl = u16::from_le_bytes([z[off + 26], z[off + 27]]) as usize;
            let lel = u16::from_le_bytes([z[off + 28], z[off + 29]]) as usize;
            let data = z[off + 30 + lnl + lel..off + 30 + lnl + lel + size].to_vec();
            out.push((name, data, crc));
            pos += 46 + nl + el;
        }
        out
    }

    #[test]
    fn an_archive_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::write(&a, b"hello").unwrap();
        std::fs::write(&b, vec![7u8; 300_000]).unwrap();
        let entries = vec![
            ZipEntry {
                name: "a.wav".into(),
                path: a,
                size: 5,
            },
            ZipEntry {
                name: "b.wav".into(),
                path: b,
                size: 300_000,
            },
        ];
        let mut out = Vec::new();
        write_zip(&mut out, &entries, &|| false).unwrap();
        let got = read_zip(&out);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0, "a.wav");
        assert_eq!(got[0].1, b"hello");
        assert_eq!(got[0].2, crc32_update(0, b"hello"));
        assert_eq!(got[1].1.len(), 300_000);
    }
}
