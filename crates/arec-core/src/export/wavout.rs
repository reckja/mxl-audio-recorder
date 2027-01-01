//! The output files of the export: WAV with BWF chunks (`bext`, `iXML`), RF64 when the file
//! would not fit the 32-bit RIFF sizes, 16/24-bit integer with TPDF dither or 32-bit float
//! (SPECIFICATION.md 9.3).
//!
//! The length of a file is known before the first sample is written (range x channels x
//! bytes), so the header is final when it is written and the samples are appended in blocks.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::engine::wav::{chunk, civil_from_days, put_str, xml_escape};

/// Sample rate of all exports.
pub const SAMPLE_RATE: u32 = 48_000;
/// Largest plain RIFF file the export writes by default: 4 GiB minus 64 KiB (as the recorder).
pub const RIFF_LIMIT: u64 = 0xFFFF_0000;
const BEXT_LEN: usize = 602;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitDepth {
    B16,
    B24,
    F32,
}

impl BitDepth {
    pub fn from_bits(bits: u64) -> Option<Self> {
        match bits {
            16 => Some(Self::B16),
            24 => Some(Self::B24),
            32 => Some(Self::F32),
            _ => None,
        }
    }

    pub fn bits(self) -> u16 {
        match self {
            Self::B16 => 16,
            Self::B24 => 24,
            Self::F32 => 32,
        }
    }

    pub fn bytes(self) -> u64 {
        u64::from(self.bits() / 8)
    }

    pub fn is_float(self) -> bool {
        self == Self::F32
    }
}

/// What a file contains and says about itself.
#[derive(Debug, Clone)]
pub struct OutSpec {
    pub channels: u16,
    pub depth: BitDepth,
    pub frames: u64,
    /// `WAVE_FORMAT_EXTENSIBLE` channel mask; 0 = not specified.
    pub channel_mask: u32,
    /// `bext` time reference: absolute sample index of the first frame.
    pub time_reference: u64,
    /// Origination date and time (seconds since the Unix epoch, UTC).
    pub unix_seconds: u64,
    pub description: String,
    /// The complete iXML document (see [`ixml`]).
    pub ixml: String,
    /// Markers: (frame from the start of the file, label).
    pub cues: Vec<(u64, String)>,
}

/// The bytes around the samples of one file.
#[derive(Debug, Clone)]
pub struct Layout {
    /// Everything up to and including the header of the `data` chunk.
    pub head: Vec<u8>,
    /// What follows the samples: the pad byte of the `data` chunk, `cue ` and `LIST adtl`.
    pub tail: Vec<u8>,
    pub data_bytes: u64,
    pub rf64: bool,
    /// Size of the whole file.
    pub total: u64,
}

fn is_extensible(spec: &OutSpec) -> bool {
    spec.channels > 2 || spec.depth == BitDepth::B24 && spec.channels > 1
}

fn fmt_chunk(spec: &OutSpec) -> Vec<u8> {
    let ch = spec.channels;
    let bytes = spec.depth.bytes() as u16;
    let mut f = Vec::with_capacity(40);
    let tag: u16 = if spec.depth.is_float() { 3 } else { 1 };
    f.extend_from_slice(&(if is_extensible(spec) { 0xFFFEu16 } else { tag }).to_le_bytes());
    f.extend_from_slice(&ch.to_le_bytes());
    f.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    f.extend_from_slice(&(SAMPLE_RATE * u32::from(ch) * u32::from(bytes)).to_le_bytes());
    f.extend_from_slice(&(ch * bytes).to_le_bytes());
    f.extend_from_slice(&spec.depth.bits().to_le_bytes());
    if is_extensible(spec) {
        f.extend_from_slice(&22u16.to_le_bytes()); // cbSize
        f.extend_from_slice(&spec.depth.bits().to_le_bytes()); // valid bits
        f.extend_from_slice(&spec.channel_mask.to_le_bytes());
        f.extend_from_slice(&tag.to_le_bytes()); // sub-format GUID: tag + the KSDATAFORMAT tail
        f.extend_from_slice(&[
            0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
        ]);
    } else if spec.depth.is_float() {
        f.extend_from_slice(&0u16.to_le_bytes()); // cbSize
    }
    f
}

fn ascii(s: &str, max: usize) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii() && !c.is_control() {
                c
            } else {
                '_'
            }
        })
        .take(max)
        .collect()
}

fn bext(spec: &OutSpec) -> Vec<u8> {
    let mut b = Vec::with_capacity(BEXT_LEN);
    put_str(&mut b, &ascii(&spec.description, 256), 256); // Description
    put_str(&mut b, "aRec", 32); // Originator
    put_str(&mut b, "", 32); // OriginatorReference
    let (y, m, d) = civil_from_days((spec.unix_seconds / 86_400) as i64);
    let sod = spec.unix_seconds % 86_400;
    put_str(&mut b, &format!("{y:04}-{m:02}-{d:02}"), 10);
    put_str(
        &mut b,
        &format!("{:02}:{:02}:{:02}", sod / 3600, sod % 3600 / 60, sod % 60),
        8,
    );
    b.extend_from_slice(&(spec.time_reference as u32).to_le_bytes());
    b.extend_from_slice(&((spec.time_reference >> 32) as u32).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // BWF version 1
    b.resize(b.len() + 64 + 10 + 180, 0); // UMID, loudness (unset), reserved
    debug_assert_eq!(b.len(), BEXT_LEN);
    b
}

fn cue_chunks(cues: &[(u64, String)]) -> Vec<u8> {
    if cues.is_empty() {
        return Vec::new();
    }
    let mut body = Vec::new();
    body.extend_from_slice(&(cues.len() as u32).to_le_bytes());
    for (i, (frame, _)) in cues.iter().enumerate() {
        let frame = (*frame).min(u64::from(u32::MAX)) as u32;
        body.extend_from_slice(&(i as u32 + 1).to_le_bytes()); // id
        body.extend_from_slice(&(i as u32).to_le_bytes()); // position (play order)
        body.extend_from_slice(b"data");
        body.extend_from_slice(&0u32.to_le_bytes()); // chunk start
        body.extend_from_slice(&0u32.to_le_bytes()); // block start
        body.extend_from_slice(&frame.to_le_bytes()); // sample offset
    }
    let mut out = Vec::new();
    chunk(&mut out, b"cue ", &body);
    let mut list = b"adtl".to_vec();
    for (i, (_, label)) in cues.iter().enumerate() {
        let mut l = (i as u32 + 1).to_le_bytes().to_vec();
        l.extend_from_slice(ascii_or_utf8(label).as_bytes());
        l.push(0);
        chunk(&mut list, b"labl", &l);
    }
    chunk(&mut out, b"LIST", &list);
    out
}

/// Labels keep their characters (the `labl` text is not restricted to ASCII in practice),
/// without control characters.
fn ascii_or_utf8(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// Build the bytes around the samples. `rf64` selects the RF64 form.
pub fn layout(spec: &OutSpec, rf64: bool) -> Layout {
    let data_bytes = spec.frames * u64::from(spec.channels) * spec.depth.bytes();
    let mut h = Vec::new();
    h.extend_from_slice(if rf64 { b"RF64" } else { b"RIFF" });
    h.extend_from_slice(&0u32.to_le_bytes()); // patched below
    h.extend_from_slice(b"WAVE");
    let ds64_at = h.len() + 8;
    if rf64 {
        chunk(&mut h, b"ds64", &[0u8; 28]);
    }
    chunk(&mut h, b"fmt ", &fmt_chunk(spec));
    if spec.depth.is_float() {
        chunk(
            &mut h,
            b"fact",
            &(spec.frames.min(u64::from(u32::MAX)) as u32).to_le_bytes(),
        );
    }
    chunk(&mut h, b"bext", &bext(spec));
    let mut xml = spec.ixml.clone().into_bytes();
    if xml.len() % 2 == 1 {
        // Even length: no RIFF pad byte, which some readers (hound) do not skip.
        xml.push(b'\n');
    }
    chunk(&mut h, b"iXML", &xml);
    h.extend_from_slice(b"data");
    let data_field = if rf64 {
        u32::MAX
    } else {
        data_bytes.min(u64::from(u32::MAX)) as u32
    };
    h.extend_from_slice(&data_field.to_le_bytes());

    let mut tail = Vec::new();
    if data_bytes % 2 == 1 {
        tail.push(0);
    }
    tail.extend_from_slice(&cue_chunks(&spec.cues));

    let total = h.len() as u64 + data_bytes + tail.len() as u64;
    let riff = total - 8;
    if rf64 {
        h[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        h[ds64_at..ds64_at + 8].copy_from_slice(&riff.to_le_bytes());
        h[ds64_at + 8..ds64_at + 16].copy_from_slice(&data_bytes.to_le_bytes());
        h[ds64_at + 16..ds64_at + 24].copy_from_slice(&spec.frames.to_le_bytes());
        // table length (4 bytes) stays 0
    } else {
        h[4..8].copy_from_slice(&(riff.min(u64::from(u32::MAX)) as u32).to_le_bytes());
    }
    Layout {
        head: h,
        tail,
        data_bytes,
        rf64,
        total,
    }
}

/// Whether a file is written as RF64: always with `force`, else when the plain RIFF form would
/// be larger than `threshold` (at most [`RIFF_LIMIT`]).
pub fn needs_rf64(spec: &OutSpec, force: bool, threshold: u64) -> bool {
    force || layout(spec, false).total > threshold.min(RIFF_LIMIT)
}

// ---- iXML -------------------------------------------------------------------------------

/// What the iXML block of a file says (SPECIFICATION.md 9.3).
pub struct IxmlInfo<'a> {
    pub tape: &'a str,
    pub note: &'a str,
    pub bits: u16,
    /// One name per channel, in file order.
    pub track_names: &'a [String],
    /// Fields of the `USER` block (name, value).
    pub user: &'a [(String, String)],
}

pub fn ixml(i: &IxmlInfo) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<BWFXML>\n");
    x.push_str("<IXML_VERSION>1.5</IXML_VERSION>\n");
    x.push_str(&format!("<TAPE>{}</TAPE>\n", xml_escape(i.tape)));
    x.push_str(&format!("<NOTE>{}</NOTE>\n", xml_escape(i.note)));
    x.push_str(&format!(
        "<SPEED><FILE_SAMPLE_RATE>{SAMPLE_RATE}</FILE_SAMPLE_RATE><AUDIO_BIT_DEPTH>{}</AUDIO_BIT_DEPTH></SPEED>\n",
        i.bits
    ));
    x.push_str(&format!(
        "<TRACK_LIST><TRACK_COUNT>{}</TRACK_COUNT>",
        i.track_names.len()
    ));
    for (n, name) in i.track_names.iter().enumerate() {
        x.push_str(&format!(
            "<TRACK><CHANNEL_INDEX>{0}</CHANNEL_INDEX><INTERLEAVE_INDEX>{0}</INTERLEAVE_INDEX><NAME>{1}</NAME></TRACK>",
            n + 1,
            xml_escape(name)
        ));
    }
    x.push_str("</TRACK_LIST>\n");
    if !i.user.is_empty() {
        x.push_str("<USER>");
        for (k, v) in i.user {
            x.push_str(&format!("<{k}>{}</{k}>", xml_escape(v)));
        }
        x.push_str("</USER>\n");
    }
    x.push_str("</BWFXML>\n");
    x
}

// ---- quantising -------------------------------------------------------------------------

/// float32 to 16/24-bit integers: TPDF dither (two uniform numbers of one LSB each, so the
/// noise is triangular over +-1 LSB), rounding to the nearest step, and limiting to the range
/// of the integer (counted in `clipped`).
pub struct Quantizer {
    scale: f64,
    min: f64,
    max: f64,
    dither: bool,
    state: u64,
    pub clipped: u64,
}

impl Quantizer {
    pub fn new(depth: BitDepth, dither: bool, seed: u64) -> Self {
        let bits = u32::from(depth.bits());
        let scale = f64::from(1u32 << (bits - 1));
        Quantizer {
            scale,
            min: -scale,
            max: scale - 1.0,
            dither,
            state: seed | 1,
            clipped: 0,
        }
    }

    /// xorshift64*, high 32 bits.
    fn next(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    /// Uniform in [-0.5, 0.5).
    fn uniform(&mut self) -> f64 {
        f64::from(self.next() >> 8) / 16_777_216.0 - 0.5
    }

    pub fn quantize(&mut self, x: f32) -> i32 {
        if x.is_nan() {
            return 0;
        }
        let mut v = f64::from(x) * self.scale;
        if self.dither {
            v += self.uniform() + self.uniform();
        }
        let q = v.round();
        if q < self.min {
            self.clipped += 1;
            self.min as i32
        } else if q > self.max {
            self.clipped += 1;
            self.max as i32
        } else {
            q as i32
        }
    }
}

// ---- the file ---------------------------------------------------------------------------

pub struct OutWriter {
    file: File,
    path: PathBuf,
    depth: BitDepth,
    channels: usize,
    quant: Option<Quantizer>,
    buf: Vec<u8>,
    frames: u64,
    expected: u64,
    tail: Vec<u8>,
    total: u64,
    written: u64,
}

impl OutWriter {
    /// Create `path` (it must not exist) and write the header.
    pub fn create(
        path: &Path,
        spec: &OutSpec,
        layout: &Layout,
        dither: bool,
        seed: u64,
    ) -> io::Result<Self> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        file.write_all(&layout.head)?;
        Ok(OutWriter {
            file,
            path: path.to_path_buf(),
            depth: spec.depth,
            channels: usize::from(spec.channels),
            quant: (!spec.depth.is_float()).then(|| Quantizer::new(spec.depth, dither, seed)),
            buf: Vec::new(),
            frames: 0,
            expected: spec.frames,
            tail: layout.tail.clone(),
            total: layout.total,
            written: layout.head.len() as u64,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append `frames` frames; `planar[c][..frames]` is channel `c`. Returns the bytes written.
    pub fn write_block(&mut self, planar: &[Vec<f32>], frames: usize) -> io::Result<u64> {
        debug_assert_eq!(planar.len(), self.channels);
        if self.frames + frames as u64 > self.expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "more frames than the file was planned for",
            ));
        }
        self.buf.clear();
        let bytes = self.depth.bytes() as usize;
        self.buf.reserve(frames * self.channels * bytes);
        for i in 0..frames {
            for ch in planar {
                let x = ch[i];
                match (&mut self.quant, self.depth) {
                    (Some(q), BitDepth::B16) => {
                        self.buf
                            .extend_from_slice(&(q.quantize(x) as i16).to_le_bytes());
                    }
                    (Some(q), _) => {
                        self.buf
                            .extend_from_slice(&q.quantize(x).to_le_bytes()[..3]);
                    }
                    (None, _) => self.buf.extend_from_slice(&x.to_le_bytes()),
                }
            }
        }
        self.file.write_all(&self.buf)?;
        self.frames += frames as u64;
        self.written += self.buf.len() as u64;
        Ok(self.buf.len() as u64)
    }

    /// Write what follows the samples and close. Returns the number of limited samples.
    pub fn finish(mut self) -> io::Result<u64> {
        if self.frames != self.expected {
            return Err(io::Error::other(format!(
                "{} frames written, {} planned",
                self.frames, self.expected
            )));
        }
        self.file.write_all(&self.tail)?;
        self.written += self.tail.len() as u64;
        debug_assert_eq!(self.written, self.total);
        self.file.flush()?;
        Ok(self.quant.map_or(0, |q| q.clipped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(ch: u16, depth: BitDepth, frames: u64) -> OutSpec {
        OutSpec {
            channels: ch,
            depth,
            frames,
            channel_mask: 0,
            time_reference: 0x1_2345_6789,
            unix_seconds: 1_798_761_600,
            description: "Test".into(),
            ixml: ixml(&IxmlInfo {
                tape: "T",
                note: "",
                bits: depth.bits(),
                track_names: &vec!["a".to_string(); usize::from(ch)],
                user: &[],
            }),
            cues: vec![],
        }
    }

    #[test]
    fn the_dither_is_triangular_and_unbiased() {
        // A constant a quarter of a step above a level: without dither the output is always
        // that level; with TPDF dither the mean is the input and the total error power is
        // 1/12 + 1/6 = 1/4 LSB^2 for any input.
        let n = 2_000_000;
        let x = 0.25f32 / 32768.0;
        let mut plain = Quantizer::new(BitDepth::B16, false, 1);
        assert!((0..1000).all(|_| plain.quantize(x) == 0));
        let mut q = Quantizer::new(BitDepth::B16, true, 42);
        let (mut sum, mut sq) = (0f64, 0f64);
        let mut hist = [0u64; 5];
        for _ in 0..n {
            let v = q.quantize(x);
            sum += f64::from(v);
            let e = f64::from(v) - 0.25;
            sq += e * e;
            hist[(v + 2) as usize] += 1;
        }
        let mean = sum / f64::from(n);
        assert!((mean - 0.25).abs() < 0.004, "mean {mean}");
        let power = sq / f64::from(n);
        assert!((power - 0.25).abs() < 0.01, "error power {power}");
        // Triangular over +-1 LSB: the outputs are -1, 0 and 1 only, with
        // P(1) = P(d >= 0.25) = 0.75^2 / 2 and P(-1) = P(d < -0.75) = 0.25^2 / 2.
        assert_eq!(hist[0] + hist[4], 0, "{hist:?}");
        let p = |k: usize| hist[k] as f64 / f64::from(n);
        assert!((p(3) - 0.28125).abs() < 0.004, "{hist:?}");
        assert!((p(1) - 0.03125).abs() < 0.003, "{hist:?}");
    }

    #[test]
    fn values_are_limited_and_counted() {
        let mut q = Quantizer::new(BitDepth::B24, false, 1);
        assert_eq!(q.quantize(1.5), 8_388_607);
        assert_eq!(q.quantize(-2.0), -8_388_608);
        assert_eq!(q.quantize(0.5), 4_194_304);
        assert_eq!(q.quantize(f32::NAN), 0);
        assert_eq!(q.clipped, 2);
    }

    #[test]
    fn a_plain_riff_file_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let s = spec(2, BitDepth::B16, 4);
        let l = layout(&s, false);
        let mut w = OutWriter::create(&p, &s, &l, false, 1).unwrap();
        let planar = vec![vec![0.0, 0.5, -0.5, 0.25], vec![1.0, -1.0, 0.0, 0.125]];
        w.write_block(&planar, 4).unwrap();
        assert_eq!(w.finish().unwrap(), 1); // +1.0 does not fit
        assert_eq!(std::fs::metadata(&p).unwrap().len(), l.total);
        let mut r = hound::WavReader::open(&p).unwrap();
        assert_eq!(r.spec().channels, 2);
        assert_eq!(r.spec().bits_per_sample, 16);
        let got: Vec<i16> = r.samples::<i16>().map(|x| x.unwrap()).collect();
        assert_eq!(got, vec![0, 32767, 16384, -32768, -16384, 0, 8192, 4096]);
    }

    #[test]
    fn rf64_is_chosen_by_the_threshold_and_has_a_ds64() {
        let s = spec(1, BitDepth::F32, 1000);
        let plain = layout(&s, false);
        assert!(!needs_rf64(&s, false, plain.total));
        assert!(needs_rf64(&s, false, plain.total - 1));
        assert!(needs_rf64(&s, true, u64::MAX));
        let l = layout(&s, true);
        assert_eq!(&l.head[0..4], b"RF64");
        assert_eq!(
            u32::from_le_bytes(l.head[4..8].try_into().unwrap()),
            u32::MAX
        );
        assert_eq!(&l.head[12..16], b"ds64");
        let ds = &l.head[20..48];
        let riff = u64::from_le_bytes(ds[0..8].try_into().unwrap());
        let data = u64::from_le_bytes(ds[8..16].try_into().unwrap());
        let frames = u64::from_le_bytes(ds[16..24].try_into().unwrap());
        assert_eq!(riff, l.total - 8);
        assert_eq!(data, 4000);
        assert_eq!(frames, 1000);
        // the data chunk says 0xFFFFFFFF
        let at = l.head.len() - 4;
        assert_eq!(&l.head[at - 4..at], b"data");
        assert_eq!(
            u32::from_le_bytes(l.head[at..].try_into().unwrap()),
            u32::MAX
        );
    }

    #[test]
    fn multichannel_24_bit_is_extensible_with_the_mask() {
        let mut s = spec(6, BitDepth::B24, 2);
        s.channel_mask = 0x3F;
        let l = layout(&s, false);
        let fmt = l.head.windows(4).position(|w| w == b"fmt ").unwrap() + 8;
        let f = &l.head[fmt..fmt + 40];
        assert_eq!(u16::from_le_bytes([f[0], f[1]]), 0xFFFE);
        assert_eq!(u16::from_le_bytes([f[2], f[3]]), 6);
        assert_eq!(u16::from_le_bytes([f[14], f[15]]), 24);
        assert_eq!(u32::from_le_bytes(f[20..24].try_into().unwrap()), 0x3F);
        assert_eq!(u16::from_le_bytes([f[24], f[25]]), 1);
    }

    #[test]
    fn cues_are_written_after_the_data() {
        let mut s = spec(1, BitDepth::B16, 3); // 6 bytes: even
        s.cues = vec![(0, "Start".into()), (2, "Ende".into())];
        let l = layout(&s, false);
        assert_eq!(&l.tail[0..4], b"cue ");
        let count = u32::from_le_bytes(l.tail[8..12].try_into().unwrap());
        assert_eq!(count, 2);
        assert!(l.tail.windows(4).any(|w| w == b"labl"));
        assert!(l.tail.windows(5).any(|w| w == b"Start"));
        // odd data length gets a pad byte first
        let mut s = spec(1, BitDepth::B24, 1);
        s.cues = vec![];
        assert_eq!(layout(&s, false).tail, vec![0, 0, 0][..1].to_vec());
    }
}
