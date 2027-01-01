//! Mono 32-bit float WAV files with a BWF `bext` chunk and an iXML chunk.
//!
//! Layout (all sizes fixed at creation, so updating is a few in-place writes):
//! `RIFF` `WAVE` | `fmt ` (18 B, format 3 = IEEE float) | `fact` (frames) |
//! `bext` (602 B, time reference = sample index of the first frame) | `iXML` | `data`.
//! The RIFF size, the `fact` count and the `data` size are rewritten by
//! [`WavWriter::flush`], so a file left by a crash is valid up to the last flush.
//! Files never exceed [`WavWriter::max_file_bytes`] (default just under 4 GiB, the
//! limit of the 32-bit RIFF sizes): the recorder starts a new part instead of using
//! RF64 (assumption A1 in IMPLEMENTATION_PLAN.md).

use std::fs::File;
use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use super::source::SAMPLE_RATE;

/// Largest file the recorder writes by default: 4 GiB minus 64 KiB.
pub const DEFAULT_MAX_FILE_BYTES: u64 = 0xFFFF_0000;
const BYTES_PER_SAMPLE: u64 = 4;
const FMT_LEN: u32 = 18;
const BEXT_LEN: u32 = 602;
/// Buffer of samples before a write to the file.
const BUF_BYTES: usize = 64 * 1024;

/// Metadata written into the headers.
#[derive(Debug, Clone)]
pub struct WavMeta {
    /// Sample index (platform clock x 48000) of the first frame: `bext` time reference.
    pub start_index: u64,
    /// Name of the channel (iXML `TRACK/NAME`).
    pub channel_name: String,
    /// 1-based channel number within the slot (iXML `CHANNEL_INDEX`).
    pub channel_index: u32,
    /// Take name (iXML `TAPE`).
    pub take_name: String,
    /// Part number, 1 for the first file of a channel in a take (iXML `NOTE`).
    pub part: u32,
    /// Origination date and time for `bext`: seconds since the Unix epoch (UTC).
    pub unix_seconds: u64,
}

pub struct WavWriter {
    file: File,
    path: PathBuf,
    header_len: u64,
    max_data_bytes: u64,
    /// Bytes of sample data accepted so far (written or buffered).
    data_bytes: u64,
    buf: Vec<u8>,
    /// Data bytes already in the file.
    flushed_bytes: u64,
    riff_size_pos: u64,
    fact_pos: u64,
    data_size_pos: u64,
}

pub(crate) fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' => {}
            c => o.push(c),
        }
    }
    o
}

fn ixml(meta: &WavMeta) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<BWFXML>\n<IXML_VERSION>1.5</IXML_VERSION>\n\
         <TAPE>{tape}</TAPE>\n<NOTE>part {part}</NOTE>\n\
         <SPEED><FILE_SAMPLE_RATE>{sr}</FILE_SAMPLE_RATE><AUDIO_BIT_DEPTH>32</AUDIO_BIT_DEPTH></SPEED>\n\
         <TRACK_LIST><TRACK_COUNT>1</TRACK_COUNT><TRACK><CHANNEL_INDEX>{ci}</CHANNEL_INDEX>\
         <INTERLEAVE_INDEX>1</INTERLEAVE_INDEX><NAME>{name}</NAME></TRACK></TRACK_LIST>\n</BWFXML>\n",
        tape = xml_escape(&meta.take_name),
        part = meta.part,
        sr = SAMPLE_RATE,
        ci = meta.channel_index,
        name = xml_escape(&meta.channel_name),
    )
}

/// (year, month, day) of a day count since 1970-01-01 (proleptic Gregorian).
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub(crate) fn put_str(buf: &mut Vec<u8>, s: &str, len: usize) {
    let b = s.as_bytes();
    let n = b.len().min(len);
    buf.extend_from_slice(&b[..n]);
    buf.resize(buf.len() + (len - n), 0);
}

fn bext(meta: &WavMeta) -> Vec<u8> {
    let mut b = Vec::with_capacity(BEXT_LEN as usize);
    put_str(&mut b, &meta.take_name, 256); // Description
    put_str(&mut b, "aRec", 32); // Originator
    put_str(&mut b, "", 32); // OriginatorReference
    let days = (meta.unix_seconds / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    let sod = meta.unix_seconds % 86_400;
    put_str(&mut b, &format!("{y:04}-{m:02}-{d:02}"), 10);
    put_str(
        &mut b,
        &format!("{:02}:{:02}:{:02}", sod / 3600, sod % 3600 / 60, sod % 60),
        8,
    );
    b.extend_from_slice(&(meta.start_index as u32).to_le_bytes()); // TimeReferenceLow
    b.extend_from_slice(&((meta.start_index >> 32) as u32).to_le_bytes()); // ...High
    b.extend_from_slice(&1u16.to_le_bytes()); // Version 1
    b.resize(b.len() + 64, 0); // UMID
    b.resize(b.len() + 10, 0); // Loudness (unset)
    b.resize(b.len() + 180, 0); // Reserved
    debug_assert_eq!(b.len(), BEXT_LEN as usize);
    b
}

pub(crate) fn chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
}

impl WavWriter {
    /// Create `path` (it must not exist). `max_file_bytes` limits the whole file.
    pub fn create(path: &Path, meta: &WavMeta, max_file_bytes: u64) -> io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        let mut fmt = Vec::with_capacity(FMT_LEN as usize);
        fmt.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        fmt.extend_from_slice(&1u16.to_le_bytes()); // mono
        fmt.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
        fmt.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes());
        fmt.extend_from_slice(&4u16.to_le_bytes()); // block align
        fmt.extend_from_slice(&32u16.to_le_bytes()); // bits
        fmt.extend_from_slice(&0u16.to_le_bytes()); // cbSize
        let mut h = Vec::new();
        h.extend_from_slice(b"RIFF");
        let riff_size_pos = h.len() as u64;
        h.extend_from_slice(&0u32.to_le_bytes());
        h.extend_from_slice(b"WAVE");
        chunk(&mut h, b"fmt ", &fmt);
        let fact_pos = h.len() as u64 + 8;
        chunk(&mut h, b"fact", &0u32.to_le_bytes());
        chunk(&mut h, b"bext", &bext(meta));
        let mut xml = ixml(meta).into_bytes();
        if xml.len() % 2 == 1 {
            // Even length: no RIFF pad byte, which some readers (hound) do not skip.
            xml.push(b'\n');
        }
        chunk(&mut h, b"iXML", &xml);
        h.extend_from_slice(b"data");
        let data_size_pos = h.len() as u64;
        h.extend_from_slice(&0u32.to_le_bytes());
        let header_len = h.len() as u64;
        if max_file_bytes < header_len + BYTES_PER_SAMPLE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "max file size smaller than the header",
            ));
        }
        let w = Self {
            file,
            path: path.to_path_buf(),
            header_len,
            max_data_bytes: (max_file_bytes - header_len) / BYTES_PER_SAMPLE * BYTES_PER_SAMPLE,
            data_bytes: 0,
            buf: Vec::with_capacity(BUF_BYTES),
            flushed_bytes: 0,
            riff_size_pos,
            fact_pos,
            data_size_pos,
        };
        w.file.write_all_at(&h, 0)?;
        w.write_sizes()?;
        Ok(w)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Frames accepted so far.
    pub fn frames(&self) -> u64 {
        self.data_bytes / BYTES_PER_SAMPLE
    }

    /// Frames that still fit into this file.
    pub fn remaining_frames(&self) -> u64 {
        (self.max_data_bytes - self.data_bytes) / BYTES_PER_SAMPLE
    }

    /// Accept up to `samples.len()` frames; returns how many fitted.
    pub fn write(&mut self, samples: &[f32]) -> io::Result<usize> {
        let n = samples.len().min(self.remaining_frames() as usize);
        for s in &samples[..n] {
            self.buf.extend_from_slice(&s.to_le_bytes());
            if self.buf.len() >= BUF_BYTES {
                self.drain()?;
            }
        }
        self.data_bytes += n as u64 * BYTES_PER_SAMPLE;
        Ok(n)
    }

    fn drain(&mut self) -> io::Result<()> {
        if !self.buf.is_empty() {
            self.file
                .write_all_at(&self.buf, self.header_len + self.flushed_bytes)?;
            self.flushed_bytes += self.buf.len() as u64;
            self.buf.clear();
        }
        Ok(())
    }

    fn write_sizes(&self) -> io::Result<()> {
        let data = self.flushed_bytes as u32;
        let riff = (self.header_len - 8 + self.flushed_bytes) as u32;
        let frames = (self.flushed_bytes / BYTES_PER_SAMPLE) as u32;
        self.file
            .write_all_at(&riff.to_le_bytes(), self.riff_size_pos)?;
        self.file
            .write_all_at(&frames.to_le_bytes(), self.fact_pos)?;
        self.file
            .write_all_at(&data.to_le_bytes(), self.data_size_pos)
    }

    /// Write buffered samples and update the header sizes.
    pub fn flush(&mut self) -> io::Result<()> {
        self.drain()?;
        self.write_sizes()
    }

    /// Flush and close.
    pub fn finish(mut self) -> io::Result<()> {
        self.flush()?;
        self.file.flush()
    }

    pub fn max_file_bytes(&self) -> u64 {
        self.header_len + self.max_data_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> WavMeta {
        WavMeta {
            start_index: 0x1_2345_6789,
            channel_name: "Vox <1> & \"co\"".into(),
            channel_index: 3,
            take_name: "Take 7".into(),
            part: 1,
            unix_seconds: 1_798_761_600, // 2027-01-01T00:00:00Z
        }
    }

    fn find_chunk<'a>(bytes: &'a [u8], id: &[u8; 4]) -> Option<&'a [u8]> {
        let mut pos = 12;
        while pos + 8 <= bytes.len() {
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            if &bytes[pos..pos + 4] == id {
                return Some(&bytes[pos + 8..(pos + 8 + len).min(bytes.len())]);
            }
            pos += 8 + len + len % 2;
        }
        None
    }

    #[test]
    fn header_and_samples_read_back_with_hound() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let mut w = WavWriter::create(&p, &meta(), DEFAULT_MAX_FILE_BYTES).unwrap();
        let samples: Vec<f32> = (0..1000).map(|i| (i as f32 / 1000.0).sin()).collect();
        assert_eq!(w.write(&samples).unwrap(), 1000);
        w.finish().unwrap();
        let mut r = hound::WavReader::open(&p).unwrap();
        let spec = r.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, 48_000);
        assert_eq!(spec.bits_per_sample, 32);
        assert_eq!(spec.sample_format, hound::SampleFormat::Float);
        let got: Vec<f32> = r.samples::<f32>().map(|s| s.unwrap()).collect();
        assert_eq!(got, samples);
    }

    #[test]
    fn bext_and_ixml_carry_time_reference_and_channel_name() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let mut w = WavWriter::create(&p, &meta(), DEFAULT_MAX_FILE_BYTES).unwrap();
        w.write(&[0.5; 10]).unwrap();
        w.finish().unwrap();
        let bytes = std::fs::read(&p).unwrap();
        let b = find_chunk(&bytes, b"bext").unwrap();
        assert_eq!(b.len(), 602);
        assert_eq!(&b[..6], b"Take 7");
        assert_eq!(&b[256..260], b"aRec");
        assert_eq!(&b[320..330], b"2027-01-01");
        assert_eq!(&b[330..338], b"00:00:00");
        assert_eq!(
            u32::from_le_bytes(b[338..342].try_into().unwrap()),
            0x2345_6789
        );
        assert_eq!(u32::from_le_bytes(b[342..346].try_into().unwrap()), 0x1);
        assert_eq!(u16::from_le_bytes(b[346..348].try_into().unwrap()), 1);
        let x = std::str::from_utf8(find_chunk(&bytes, b"iXML").unwrap()).unwrap();
        assert!(
            x.contains("<NAME>Vox &lt;1&gt; &amp; &quot;co&quot;</NAME>"),
            "{x}"
        );
        assert!(x.contains("<CHANNEL_INDEX>3</CHANNEL_INDEX>"));
        assert!(x.contains("<TAPE>Take 7</TAPE>"));
        let fact = find_chunk(&bytes, b"fact").unwrap();
        assert_eq!(u32::from_le_bytes(fact.try_into().unwrap()), 10);
    }

    #[test]
    fn flush_keeps_a_crash_file_readable() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let mut w = WavWriter::create(&p, &meta(), DEFAULT_MAX_FILE_BYTES).unwrap();
        w.write(&[0.25; 500]).unwrap();
        w.flush().unwrap();
        w.write(&[0.75; 500]).unwrap(); // buffered, never flushed: "crash"
        std::mem::forget(w);
        let mut r = hound::WavReader::open(&p).unwrap();
        assert_eq!(r.len(), 500);
        assert!(r.samples::<f32>().all(|s| s.unwrap() == 0.25));
    }

    #[test]
    fn a_fresh_file_is_a_valid_empty_wav() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let w = WavWriter::create(&p, &meta(), DEFAULT_MAX_FILE_BYTES).unwrap();
        drop(w);
        let r = hound::WavReader::open(&p).unwrap();
        assert_eq!(r.len(), 0);
    }

    #[test]
    fn the_size_limit_is_respected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let header = {
            let w = WavWriter::create(&dir.path().join("h.wav"), &meta(), 1 << 20).unwrap();
            w.header_len
        };
        let mut w = WavWriter::create(&p, &meta(), header + 400).unwrap();
        assert_eq!(w.remaining_frames(), 100);
        assert_eq!(w.write(&[0.1; 70]).unwrap(), 70);
        assert_eq!(w.write(&[0.1; 70]).unwrap(), 30);
        assert_eq!(w.write(&[0.1; 1]).unwrap(), 0);
        w.finish().unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().len(), header + 400);
    }

    #[test]
    fn an_existing_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        std::fs::write(&p, b"x").unwrap();
        assert!(WavWriter::create(&p, &meta(), DEFAULT_MAX_FILE_BYTES).is_err());
    }

    #[test]
    fn default_limit_fits_32_bit_riff_sizes() {
        assert!(DEFAULT_MAX_FILE_BYTES < u32::MAX as u64);
        let days = civil_from_days(0);
        assert_eq!(days, (1970, 1, 1));
        assert_eq!(civil_from_days(20_819), (2027, 1, 1));
    }
}
