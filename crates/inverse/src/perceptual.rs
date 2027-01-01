//! Complementary metrics on the existing 2048- and 128-point transform grids.
//! No additional FFTs or seed-dependent phase comparisons.
use crate::loss::RESOLUTIONS;

const BANDS: usize = 56;
const EDGES: [usize; 10] = [0, 2, 4, 8, 16, 24, 30, 40, 48, 65];
const CHANNELS: usize = EDGES.len() - 1;
type Envelope = [f32; CHANNELS];
type Profile = [f32; BANDS];

pub(super) struct Reference {
    // Fixed grid, six steps per octave. Aggregate empty low bins when
    // computing shape, but retain their widths in the transport metric.
    edges: [usize; BANDS + 1],
    frames: Vec<Profile>,
    shape: Profile,
    power: f32,
    texture: Statistics,
}

pub(super) struct Measure {
    shape: Profile,
    transport: f32,
    texture: Statistics,
}

fn power(x: &[f32]) -> f32 {
    x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32
}

fn spectrum(mag: &[f32], edges: &[usize; BANDS + 1], sum: &mut Profile) -> Profile {
    let mut cumulative = 0.;
    let mut cdf = [0.; BANDS];
    for (i, w) in edges.windows(2).enumerate() {
        let energy = mag[w[0]..w[1]].iter().map(|v| v * v).sum::<f32>();
        sum[i] += energy;
        cumulative += energy;
        cdf[i] = cumulative;
    }
    // A silent frame has no meaningful frequency distribution.
    let scale = 1. / cumulative.max(1e-10);
    for v in &mut cdf {
        *v *= scale;
    }
    cdf
}

impl Reference {
    pub fn new(x: &[f32], long: &[f32], short: &[f32]) -> Self {
        let hz = crate::SAMPLE_RATE as f32 / RESOLUTIONS[0] as f32;
        let edges = std::array::from_fn(|i| {
            ((20. * 2f32.powf(i as f32 / 6.) / hz).ceil() as usize).min(RESOLUTIONS[0] / 2 + 1)
        });
        let mut shape = [0.; BANDS];
        let frames = long
            .as_chunks::<{ RESOLUTIONS[0] / 2 + 1 }>()
            .0
            .iter()
            .map(|s| spectrum(s, &edges, &mut shape))
            .collect();
        let mut texture = Statistics::default();
        for row in short
            .as_chunks::<{ RESOLUTIONS[2] / 2 + 1 }>()
            .0
            .iter()
            .step_by(3)
        {
            texture.push(row);
        }
        Self {
            edges,
            frames,
            shape,
            power: power(x),
            texture,
        }
    }
}

impl Default for Measure {
    fn default() -> Self {
        Self {
            shape: [0.; BANDS],
            transport: 0.,
            texture: Statistics::default(),
        }
    }
}

impl Measure {
    pub fn long(&mut self, r: &Reference, frame: usize, mag: &[f32]) {
        let cdf = spectrum(mag, &r.edges, &mut self.shape);
        if let Some(other) = r.frames.get(frame) {
            // 1-D Wasserstein distance in octaves. Energy and level are
            // compared separately, including empty and unmatched frames.
            if other[BANDS - 1] > 0.99 && cdf[BANDS - 1] > 0.99 {
                self.transport += cdf
                    .iter()
                    .zip(other)
                    .map(|(a, b)| (a - b).abs())
                    .sum::<f32>()
                    / 6.;
            }
        }
    }
    pub fn short(&mut self, mag: &[f32]) {
        self.texture.push(mag);
    }
    pub fn score(&self, r: &Reference, x: &[f32], w: &crate::LossWeights) -> f32 {
        let floor = (r.shape.iter().sum::<f32>() * 1e-6).max(1e-10);
        let mut mismatch = 0.;
        let mut count = 0;
        for (i, edge) in r.edges.windows(2).enumerate() {
            if edge[0] == edge[1] {
                continue;
            }
            mismatch += ((self.shape[i] + floor) / (r.shape[i] + floor))
                .log10()
                .abs()
                .min(2.);
            count += 1;
        }
        let db = 10. * ((power(x) + 1e-10) / (r.power + 1e-10)).log10().abs();
        w.shape * (10. * mismatch / count as f32)
            + w.level * db.min(30.)
            + w.transport * self.transport / r.frames.len().max(1) as f32
            + w.texture * self.texture.distance(&r.texture)
    }
}

// Sample band envelopes every 4 ms. Normalized moments measure intermittency;
// lag products measure modulation over 8 and 40 ms, and adjacent products
// distinguish coherent bursts from independent noise in neighboring channels.
#[derive(Default)]
struct Statistics {
    history: [Envelope; 10],
    frames: usize,
    sum: Envelope,
    sq: Envelope,
    fourth: Envelope,
    short: Envelope,
    long: Envelope,
    adjacent: Envelope,
}
impl Statistics {
    fn push(&mut self, mag: &[f32]) {
        let mut row = [0.; CHANNELS];
        for (i, edge) in EDGES.windows(2).enumerate() {
            let p = mag[edge[0]..edge[1]].iter().map(|v| v * v).sum::<f32>();
            let a = p.sqrt();
            row[i] = a;
            self.sum[i] += a;
            self.sq[i] += p;
            self.fourth[i] += p * p;
            self.short[i] += a * self.history[(self.frames + 8) % 10][i];
            self.long[i] += a * self.history[self.frames % 10][i];
            if i > 0 {
                self.adjacent[i] += a * row[i - 1];
            }
        }
        self.history[self.frames % 10] = row;
        self.frames += 1;
    }
    fn features(&self, i: usize) -> [f32; 5] {
        let n = self.frames.max(1) as f32;
        let e = self.sq[i] + n * 1e-10;
        [
            self.sum[i] / (e * n).sqrt(),
            (1. + n * self.fourth[i] / (e * e)).ln(),
            self.short[i] / e,
            self.long[i] / e,
            self.adjacent[i] / (e * (self.sq[i.saturating_sub(1)] + n * 1e-10)).sqrt(),
        ]
    }
    fn distance(&self, r: &Self) -> f32 {
        let floor = r.sq.iter().sum::<f32>() * 1e-5 + 1e-9;
        let mut total = 0.;
        let mut mass = 0.;
        for i in 0..CHANNELS {
            let weight = r.sq[i] / (r.sq[i] + floor);
            let [mean, burst, short, long, adjacent] = std::array::from_fn::<_, 5, _>({
                let a = self.features(i);
                let b = r.features(i);
                move |j| (a[j] - b[j]).abs()
            });
            total += weight * (mean + 0.35 * burst + short + long + adjacent);
            mass += weight;
        }
        total / mass.max(1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LossWeights, loss_with_weights};
    use std::f32::consts::TAU;
    fn sine(hz: f32) -> Vec<f32> {
        (0..12000)
            .map(|i| 0.25 * (TAU * hz * i as f32 / 24000.).sin())
            .collect()
    }
    fn isolated() -> LossWeights {
        LossWeights {
            stft: [0.; 3],
            bands: 0.,
            envelope: 0.,
            transient: 0.,
            modulation: 0.,
            shape: 0.,
            level: 0.,
            transport: 0.,
            texture: 0.,
        }
    }

    #[test]
    fn transport_measures_pitch_distance_and_ignores_gain() {
        let w = LossWeights {
            transport: 1.,
            ..isolated()
        };
        let x = sine(600.);
        let scaled = x.iter().map(|v| v * 0.5).collect::<Vec<_>>();
        assert!(loss_with_weights(&x, &scaled, &w) < 1e-5);
        let near = loss_with_weights(&x, &sine(750.), &w);
        let octave = loss_with_weights(&x, &sine(1200.), &w);
        assert!(near > 0.1 && near < octave && (octave - 1.).abs() < 0.1);
    }
    #[test]
    fn separate_rms_and_spectral_terms() {
        let x = sine(200.);
        let y = sine(6500.);
        let rms = LossWeights {
            level: 1.,
            ..isolated()
        };
        assert!(loss_with_weights(&x, &y, &rms) < 0.01);
        let half = x.iter().map(|v| v * 0.5).collect::<Vec<_>>();
        assert!((loss_with_weights(&x, &half, &rms) - 6.02).abs() < 0.01);
        let shape = LossWeights {
            shape: 1.,
            ..isolated()
        };
        assert!(loss_with_weights(&x, &y, &shape) > 1.);
    }
    #[test]
    fn texture_distinguishes_burst_density_and_coherent_bands() {
        fn stats(offset: usize, period: usize) -> Statistics {
            let mut s = Statistics::default();
            for i in 0..240 {
                let mut frame = [0.; 65];
                frame[25] = if i % period < 2 { 1. } else { 0. };
                frame[32] = if (i + offset) % period < 2 { 1. } else { 0. };
                s.push(&frame);
            }
            s
        }
        let sync = stats(0, 10);
        assert_eq!(sync.distance(&sync), 0.);
        assert!(stats(5, 10).distance(&sync) > 0.3);
        assert!(stats(0, 2).distance(&sync) > 0.5);
    }
}
