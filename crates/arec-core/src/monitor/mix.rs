//! The mix of one 10 ms block for the listening branch (SPECIFICATION.md 8.1, 8.1.2).
//!
//! Pure functions, no I/O, no allocation: the session thread owns the buffers. Blocks with
//! one channel go on both ears, stereo stays stereo, blocks from three channels are
//! downmixed with [`Gains`]; single channels add up as a mono power sum on both ears; the
//! result passes a soft limiter. Only the listening branch does this, never the recording.
//!
//! The soft limiter and the power sum follow aPlay's monitor (`src/preview/monitor.rs`,
//! MIT): above 0.9 the sum bends towards 1.0 with `tanh`.

use super::downmix::Gains;

/// Frames per block: 10 ms at 48 kHz.
pub const FRAME: usize = 480;

/// Where the limiter starts to bend the signal.
pub const KNEE: f32 = 0.9;

/// One source of the block: `channels` planar channels at `data[c * stride..][..FRAME]`.
pub struct Source<'a> {
    pub data: &'a [f32],
    pub channels: usize,
    pub stride: usize,
    /// `Some(c)`: only this channel (0-based), to the mono sum; `None`: the whole block.
    pub channel: Option<usize>,
}

/// A sample above [`KNEE`] bends towards 1.0 (never above) instead of clipping hard.
pub fn soft_limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        x.signum() * (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh())
    }
}

/// Can a whole block of `channels` be heard? Mono and stereo directly, from three channels
/// with a defined layout.
pub fn block_supported(channels: usize, gains: &Gains) -> bool {
    channels <= 2 || gains.rows(channels).is_some()
}

/// Mix `sources` into `out` (interleaved L R, `FRAME` frames). A source that cannot be heard
/// (block without a layout, channel out of range) is silent. `mono` is scratch of `FRAME`
/// samples. Returns the number of sources that were mixed.
pub fn mix<'a>(
    sources: impl IntoIterator<Item = Source<'a>>,
    gains: &Gains,
    out: &mut [f32; FRAME * 2],
    mono: &mut [f32; FRAME],
) -> usize {
    out.fill(0.0);
    mono.fill(0.0);
    let (mut mixed, mut singles) = (0, 0u32);
    for s in sources {
        let s = &s;
        let ch = |c: usize| &s.data[c * s.stride..c * s.stride + FRAME];
        match s.channel {
            Some(c) => {
                if c >= s.channels {
                    continue;
                }
                for (m, x) in mono.iter_mut().zip(ch(c)) {
                    *m += x;
                }
                singles += 1;
            }
            None => match s.channels {
                0 => continue,
                1 => {
                    for (k, x) in ch(0).iter().enumerate() {
                        out[2 * k] += x;
                        out[2 * k + 1] += x;
                    }
                }
                2 => {
                    for (k, (l, r)) in ch(0).iter().zip(ch(1)).enumerate() {
                        out[2 * k] += l;
                        out[2 * k + 1] += r;
                    }
                }
                n => {
                    let Some((gl, gr)) = gains.rows(n) else {
                        continue;
                    };
                    for c in 0..n {
                        let (l, r) = (gl[c], gr[c]);
                        if l == 0.0 && r == 0.0 {
                            continue;
                        }
                        for (k, x) in ch(c).iter().enumerate() {
                            out[2 * k] += l * x;
                            out[2 * k + 1] += r * x;
                        }
                    }
                }
            },
        }
        mixed += 1;
    }
    if singles > 0 {
        // several channels add up as power, so the sum is about as loud as each of them
        let g = 1.0 / (singles as f32).sqrt();
        for (k, m) in mono.iter().enumerate() {
            out[2 * k] += m * g;
            out[2 * k + 1] += m * g;
        }
    }
    for x in out.iter_mut() {
        *x = soft_limit(*x);
    }
    mixed
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: f32 = std::f32::consts::FRAC_1_SQRT_2;

    /// A planar block where channel `c` holds the constant `values[c]`.
    fn block(values: &[f32]) -> Vec<f32> {
        values
            .iter()
            .flat_map(|v| std::iter::repeat_n(*v, FRAME))
            .collect()
    }

    fn run(data: &[f32], channels: usize, channel: Option<usize>) -> Box<[f32; FRAME * 2]> {
        run_many(&[(data, channels, channel)])
    }

    fn run_many(list: &[(&[f32], usize, Option<usize>)]) -> Box<[f32; FRAME * 2]> {
        let sources: Vec<Source> = list
            .iter()
            .map(|(d, c, ch)| Source {
                data: d,
                channels: *c,
                stride: FRAME,
                channel: *ch,
            })
            .collect();
        let mut out = Box::new([0.0; FRAME * 2]);
        let mut mono = [0.0; FRAME];
        mix(sources, &Gains::reference(), &mut out, &mut mono);
        out
    }

    #[test]
    fn mono_goes_on_both_ears_and_stereo_stays() {
        let o = run(&block(&[0.25]), 1, None);
        assert_eq!(&o[..4], &[0.25, 0.25, 0.25, 0.25]);
        let o = run(&block(&[0.25, -0.5]), 2, None);
        assert_eq!(&o[..2], &[0.25, -0.5]);
        assert_eq!(&o[FRAME * 2 - 2..], &[0.25, -0.5]);
    }

    #[test]
    fn a_5_1_block_is_downmixed_after_bs775_without_the_lfe() {
        // L R C LFE Ls Rs
        let d = block(&[0.1, 0.2, 0.4, 0.9, 0.2, 0.3]);
        let o = run(&d, 6, None);
        assert!((o[0] - (0.1 + K * 0.4 + K * 0.2)).abs() < 1e-6);
        assert!((o[1] - (0.2 + K * 0.4 + K * 0.3)).abs() < 1e-6);
    }

    #[test]
    fn the_immersive_and_the_small_formats_use_their_coefficients() {
        // 3.0: L R C
        let o = run(&block(&[0.1, 0.2, 0.4]), 3, None);
        assert!((o[0] - (0.1 + K * 0.4)).abs() < 1e-6);
        assert!((o[1] - (0.2 + K * 0.4)).abs() < 1e-6);
        // 4.0 Quadro: L R Ls Rs
        let o = run(&block(&[0.1, 0.2, 0.4, 0.3]), 4, None);
        assert!((o[0] - (0.1 + K * 0.4)).abs() < 1e-6);
        assert!((o[1] - (0.2 + K * 0.3)).abs() < 1e-6);
        // 7.1: L R C LFE Lss Rss Lrs Rrs
        let o = run(&block(&[0.1, 0.1, 0.2, 0.9, 0.1, 0.2, 0.3, 0.05]), 8, None);
        assert!((o[0] - (0.1 + K * 0.2 + K * 0.1 + K * 0.3)).abs() < 1e-6);
        assert!((o[1] - (0.1 + K * 0.2 + K * 0.2 + K * 0.05)).abs() < 1e-6);
        // 7.1.4 heights at -6 dB: L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltr Rtr
        let mut v = [0.0; 12];
        v[8] = 0.4; // Ltf
        v[9] = 0.2; // Rtf
        v[10] = 0.2; // Ltr
        v[11] = 0.6; // Rtr
        let o = run(&block(&v), 12, None);
        assert!((o[0] - 0.5 * (0.4 + 0.2)).abs() < 1e-6);
        assert!((o[1] - 0.5 * (0.2 + 0.6)).abs() < 1e-6);
    }

    #[test]
    fn a_block_without_a_layout_is_silent_and_not_counted() {
        let d = block(&[0.5; 5]);
        let sources = [Source {
            data: &d,
            channels: 5,
            stride: FRAME,
            channel: None,
        }];
        let mut out = Box::new([1.0; FRAME * 2]);
        let mut mono = [0.0; FRAME];
        let n = mix(sources, &Gains::reference(), &mut out, &mut mono);
        assert_eq!(n, 0);
        assert!(out.iter().all(|x| *x == 0.0));
        assert!(!block_supported(5, &Gains::reference()));
        assert!(block_supported(6, &Gains::reference()));
        assert!(block_supported(2, &Gains::reference()));
    }

    #[test]
    fn one_channel_is_mono_on_both_ears_and_several_add_as_power() {
        let d = block(&[0.1, 0.3, 0.5, 0.7, 0.2, 0.2]);
        let o = run(&d, 6, Some(3));
        assert!((o[0] - 0.7).abs() < 1e-6 && o[0] == o[1]);
        // two channels: the sum over the square root of two
        let o = run_many(&[(&d, 6, Some(0)), (&d, 6, Some(1))]);
        assert!((o[0] - 0.4 / 2f32.sqrt()).abs() < 1e-6 && o[0] == o[1]);
        // a channel out of range is silent
        let o = run(&d, 6, Some(6));
        assert!(o.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn blocks_and_single_channels_add_up() {
        let stereo = block(&[0.1, -0.1]);
        let six = block(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let mut six = six;
        six[5 * FRAME..].fill(0.4);
        let o = run_many(&[(&stereo, 2, None), (&six, 6, Some(5))]);
        assert!((o[0] - (0.1 + 0.4)).abs() < 1e-6);
        assert!((o[1] - (-0.1 + 0.4)).abs() < 1e-6);
    }

    #[test]
    fn the_limiter_is_soft_and_never_above_full_scale() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.9), -0.9);
        assert!(soft_limit(1.5) < 1.0 && soft_limit(1.5) > 0.95);
        assert!(soft_limit(-8.0) > -1.0001 && soft_limit(-8.0) < -0.99);
        assert!(soft_limit(1.2) > soft_limit(1.0), "still rising");
        // two loud blocks add above full scale and come out below it
        let loud = block(&[0.8]);
        let o = run_many(&[(&loud, 1, None), (&loud, 1, None)]);
        assert!(o[0] < 1.0 && o[0] > 0.9, "{}", o[0]);
    }

    #[test]
    fn the_mix_does_not_allocate() {
        use crate::engine::testing::allocations;
        let d = block(&[0.1, 0.2, 0.4, 0.9, 0.2, 0.3]);
        let sources = [
            Source {
                data: &d,
                channels: 6,
                stride: FRAME,
                channel: None,
            },
            Source {
                data: &d,
                channels: 6,
                stride: FRAME,
                channel: Some(2),
            },
        ];
        let gains = Gains::reference();
        let mut out = Box::new([0.0; FRAME * 2]);
        let mut mono = [0.0; FRAME];
        let before = allocations();
        mix(sources, &gains, &mut out, &mut mono);
        assert_eq!(allocations(), before);
    }
}
