//! Stereo 48 kHz render mix. One short-time FFT per channel and 24 non-overlapping bands.
use super::{Levels, BLOCK};
const N: usize = 2048;
// FFT bins at 23.4375 Hz per bin. Preserve individual bass bins rather than
// drawing the same envelope at the bottom of a logarithmic scale.
const BINS: [usize; 25] = [
    2, 3, 4, 5, 6, 8, 10, 13, 17, 22, 29, 38, 49, 63, 81, 105, 136, 176, 228, 295, 382, 494, 638,
    824, 960,
];
pub(super) struct Analyzer {
    ring: [[f32; N]; 2],
    head: usize,
    window: [f32; N],
    twiddles: [(f32, f32); N / 2],
    scratch: [(f32, f32); N],
}
impl Analyzer {
    pub fn new() -> Self {
        Self {
            ring: [[0.; N]; 2],
            head: 0,
            scratch: [(0., 0.); N],
            window: std::array::from_fn(|i| {
                0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / (N - 1) as f32).cos()
            }),
            twiddles: std::array::from_fn(|i| {
                (-std::f32::consts::TAU * i as f32 / N as f32).sin_cos()
            }),
        }
    }
    pub fn analyze(&mut self, pcm: &[i16; BLOCK]) -> Levels {
        for pair in pcm.chunks_exact(2) {
            self.ring[0][self.head] = pair[0] as f32;
            self.ring[1][self.head] = pair[1] as f32;
            self.head = (self.head + 1) % N;
        }
        let mut levels = [[0; 24]; 2];
        for (channel, row) in levels.iter_mut().enumerate() {
            let ring = &self.ring[channel];
            if ring.iter().all(|&v| v.abs() < 2.) {
                continue;
            }
            let f = &mut self.scratch;
            for i in 0..N {
                let k = i.reverse_bits() >> (usize::BITS - N.ilog2());
                f[k] = (ring[(i + self.head) % N] * self.window[i], 0.);
            }
            let mut span = 2;
            while span <= N {
                for group in f.chunks_exact_mut(span) {
                    let (a, b) = group.split_at_mut(span / 2);
                    for j in 0..span / 2 {
                        let (sin, cos) = self.twiddles[j * (N / span)];
                        let (r, i) = b[j];
                        let (u, v) = (r * cos - i * sin, r * sin + i * cos);
                        b[j] = (a[j].0 - u, a[j].1 - v);
                        a[j] = (a[j].0 + u, a[j].1 + v);
                    }
                }
                span *= 2;
            }
            for (index, bins) in BINS.windows(2).enumerate() {
                let peak = f[bins[0]..bins[1]]
                    .iter()
                    .map(|(r, i)| r * r + i * i)
                    .fold(0.0, f32::max);
                let scale = N as f32 * 8192.;
                let db = 10. * (peak / (scale * scale)).max(1e-9).log10();
                row[index] = ((db + 68.) * (255. / 68.)).round().clamp(0., 255.) as u8;
            }
        }
        levels
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_bands_and_return_to_silence() {
        let mut analyzer = Analyzer::new();
        let mut v = [[0; 24]; 2];
        for t in 0..5 {
            let pcm = std::array::from_fn(|n| {
                let hz = if n % 2 == 0 { 93.75 } else { 6000. };
                (8000.
                    * ((t * BLOCK / 2 + n / 2) as f32 * hz * std::f32::consts::TAU / 48000.).sin())
                    as i16
            });
            v = analyzer.analyze(&pcm);
        }
        for (r, bin) in v.iter().zip([2, 18]) {
            assert_eq!(
                r.iter().position(|n| n == r.iter().max().unwrap()),
                Some(bin)
            );
            assert!(r[bin] > 198);
        }
        assert_eq!(v[0][18], 0);
        assert_eq!(v[1][2], 0);
        for _ in 0..3 {
            v = analyzer.analyze(&[0; BLOCK]);
        }
        assert_eq!(v, [[0; 24]; 2]);
    }
}
