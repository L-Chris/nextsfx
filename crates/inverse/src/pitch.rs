//! Continuous fundamental tracking. The harmonic grouping is used only to
//! estimate the curves; the decoder receives ordinary sinusoidal layers.
use crate::balance::{Power, residual};

use std::sync::atomic::{AtomicBool, Ordering};
use tinysfx_core::{Budget, Patch, Tone};

const HOP: usize = 96;
const PAD: usize = 4;
const STEPS: f32 = 72.;
const STEP_COST: f32 = 0.041;
const RESET_COST: f32 = 1.65;

struct Probe {
    bin: usize,
    left: usize,
    right: usize,
    weight: f32,
}

// Max-plus distance transform for an absolute log-pitch transition cost.
// One forward and one backward pass replace a quadratic Viterbi search.
fn transition(previous: &mut [f32], parents: &mut [u16]) {
    let mut best = 0;
    for i in 0..previous.len() {
        parents[i] = i as u16;
        if previous[i] > previous[best] {
            best = i;
        }
        if i > 0 && previous[i - 1] - STEP_COST > previous[i] {
            previous[i] = previous[i - 1] - STEP_COST;
            parents[i] = parents[i - 1];
        }
    }
    for i in (0..previous.len() - 1).rev() {
        if previous[i + 1] - STEP_COST > previous[i] {
            previous[i] = previous[i + 1] - STEP_COST;
            parents[i] = parents[i + 1];
        }
    }
    let reset = previous[best] - RESET_COST;
    for (v, from) in previous.iter_mut().zip(parents) {
        if *v < reset {
            *v = reset;
            *from = best as u16;
        }
    }
}

fn track(grid: &Power, harmonics: usize, cancel: &AtomicBool) -> Option<Vec<f32>> {
    let pitches: Vec<f32> = (0..)
        .map(|i| 44. * 2f32.powf(i as f32 / STEPS))
        .take_while(|f| *f < 6800.)
        .collect();
    let width = pitches.len();
    let max_bin = grid.rows[0].len() - 1;
    let bin = |f: f32| ((f / grid.hz).round() as usize).min(max_bin);
    let flank = 2.3 * PAD as f32 * grid.hz;
    let probes: Vec<Vec<_>> = pitches
        .iter()
        .map(|f| {
            (1..=harmonics)
                .take_while(|&h| f * (h as f32) < 11200.)
                .map(|h| {
                    let center = f * h as f32;
                    Probe {
                        bin: bin(center),
                        left: bin(center - flank),
                        right: bin(center + flank),
                        weight: (h as f32).powf(-0.48),
                    }
                })
                .collect()
        })
        .collect();
    let peak = grid
        .rows
        .iter()
        .flatten()
        .copied()
        .fold(0., f32::max)
        .sqrt();
    if peak < 1e-6 {
        return None;
    }
    // Do not turn broadband hiss into a whistle. Compare peak concentration
    // with total power on the unpadded grid; weight frames by their energy.
    let mut peaks = 0.;
    let mut energy = 0.;
    for row in &grid.rows {
        energy += row.iter().sum::<f32>();
        peaks += row.iter().copied().fold(0., f32::max) * PAD as f32;
    }
    if peaks < 0.10 * energy {
        return None;
    }
    let mut score = vec![0.; width];
    let mut local = vec![0.; width];
    let mut back = vec![0u16; width * grid.rows.len()];
    for (row, prev) in grid.rows.iter().zip(back.chunks_exact_mut(width)) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        transition(&mut score, prev);
        let mut largest = 0f32;
        for (value, group) in local.iter_mut().zip(&probes) {
            *value = group
                .iter()
                .map(|p| {
                    let contrast = row[p.bin] - 0.3 * (row[p.left] + row[p.right]);
                    contrast.max(0.).sqrt() * p.weight
                })
                .sum();
            largest = largest.max(*value);
        }
        for (total, v) in score.iter_mut().zip(&local) {
            *total += v / (largest + 0.02 * peak);
        }
    }
    let mut k = score
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?
        .0;
    let mut ridge = Vec::with_capacity(grid.rows.len());
    for prev in back.chunks_exact(width).rev() {
        ridge.push(pitches[k]);
        k = prev[k] as usize;
    }
    ridge.reverse();
    Some(ridge)
}

fn smooth(values: &mut [f32], sigma: f32) {
    let input = values.to_vec();
    let end = input.len() - 1;
    let weights: [f32; 5] = std::array::from_fn(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp());
    let norm = 2. * weights.iter().sum::<f32>() - 1.;
    for (i, v) in values.iter_mut().enumerate() {
        let mut sum = input[i];
        for (j, w) in weights.iter().enumerate().skip(1) {
            sum += w * (input[i.saturating_sub(j)] + input[(i + j).min(end)]);
        }
        *v = sum / norm;
    }
}

// Keep knots at bends even when the voice is decaying. Frequency error is
// weighted by audibility so that pitch jumps during silence cost no bytes.
fn compress(grid: &Power, pitch: &[f32], amp: &[f32], h: f32, count: usize) -> Tone {
    let end = pitch.len();
    let at = |i: usize| {
        if i == end {
            grid.samples as f32
        } else {
            (i * HOP) as f32
        }
    };
    let f = |i: usize| (h * pitch[i.min(end - 1)]).clamp(20., 11900.);
    let a = |i: usize| amp[i.min(end - 1)].min(1.);
    let mut knots = vec![0, end];
    while knots.len() < count.min(127) {
        let mut best = 1e-6;
        let mut split = None;
        for (slot, w) in knots.windows(2).enumerate() {
            let (l, r) = (w[0], w[1]);
            for i in l + 1..r {
                let t = (at(i) - at(l)) / (at(r) - at(l));
                let df = (f(i) - (f(l) + (f(r) - f(l)) * t)).abs();
                let da = (a(i) - (a(l) + (a(r) - a(l)) * t)).abs();
                let error = 0.42 * da + a(i) * (df / (35. + 0.015 * f(i))).min(1.);
                if error > best {
                    best = error;
                    split = Some((slot + 1, i));
                }
            }
        }
        let Some((slot, i)) = split else { break };
        knots.insert(slot, i);
    }
    Tone {
        times: knots
            .iter()
            .map(|&i| (at(i) / at(end) * 65535.).round() as u16)
            .collect(),
        freq: knots.iter().map(|&i| f(i)).collect(),
        amp: knots.iter().map(|&i| a(i)).collect(),
        phase: 0.,
        decay: 0.,
    }
}

fn estimate(grid: &Power, budget: Budget, harmonics: usize, cancel: &AtomicBool) -> Option<Patch> {
    let ridge = track(grid, harmonics, cancel)?;
    let hz = grid.hz;
    let mut pitch = Vec::with_capacity(ridge.len());
    let mut amps = vec![Vec::with_capacity(ridge.len()); harmonics];
    for (row, &f) in grid.rows.iter().zip(&ridge) {
        let mut power = 0.;
        let mut weighted = 0.;
        for (i, amp) in amps.iter_mut().enumerate() {
            let h = (i + 1) as f32;
            let center = f * h;
            if center >= 11000. {
                amp.push(0.);
                continue;
            }
            let half = (1.3 * hz * PAD as f32).max(center * 0.034).min(f * 0.42);
            let l = (((center - half) / hz).round() as usize).max(1);
            let r = (((center + half) / hz).round() as usize).clamp(l + 1, row.len() - 1);
            let k = (l..r).max_by(|&i, &j| row[i].total_cmp(&row[j]))?;
            let [a, b, c] = [k - 1, k, k + 1].map(|j| row[j].max(1e-22).ln());
            let offset = (0.5 * (a - c) / (a + c - 2. * b).min(-1e-7)).clamp(-0.5, 0.5);
            let e = row[l..r].iter().sum::<f32>();
            power += e;
            weighted += e * (k as f32 + offset) * hz / h;
            amp.push((2. * e).sqrt());
        }
        pitch.push((weighted / power.max(1e-16)).clamp(0.95 * f, 1.05 * f));
    }
    smooth(&mut pitch, 0.65);
    for amp in &mut amps {
        smooth(amp, 1.2);
    }
    let benefits: Vec<_> = amps
        .iter()
        .map(|a| a.iter().map(|v| v * v).sum::<f32>().powf(0.29))
        .collect();
    let total = benefits.iter().sum::<f32>();
    if total <= 0. {
        return None;
    }
    let allowance = match budget {
        Budget::B256 => 24.,
        Budget::K1 => 76.,
        Budget::K4 => 320.,
    };
    let mut p = Patch {
        budget,
        seed: 3,
        samples: grid.samples as u32,
        tones: vec![],
        noises: vec![],
        transients: vec![],
    };
    let mut residual_grid = Power {
        rows: grid.rows.clone(),
        hz,
        hop: HOP,
        samples: grid.samples,
    };
    for (i, amp) in amps.iter().enumerate() {
        let count = (allowance * benefits[i] / total) as usize;
        if count < 5 {
            continue;
        }
        let h = (i + 1) as f32;
        p.tones.push(compress(grid, &pitch, amp, h, count));
        for (row, &f) in residual_grid.rows.iter_mut().zip(&pitch) {
            let mask = (0.44 * f).min(1.55 * hz * PAD as f32 + 0.022 * f * h);
            let l = (((f * h - mask) / hz).ceil() as usize).min(row.len());
            let r = (((f * h + mask) / hz).ceil() as usize).min(row.len());
            for v in &mut row[l..r] {
                *v *= 0.05;
            }
        }
    }
    if p.tones.is_empty() {
        return None;
    }
    residual(p, &residual_grid)
}

pub(super) fn candidates(x: &[f32], budget: Budget, cancel: &AtomicBool) -> Vec<Patch> {
    let mut out = vec![];
    for (window, counts) in [(512, &[1, 4][..]), (1024, &[5][..])] {
        let Some(grid) = Power::analyze(x, window, HOP, PAD, cancel) else {
            break;
        };
        for count in counts {
            if let Some(p) = estimate(&grid, budget, (*count).min(budget.limits().0), cancel) {
                out.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tinysfx_core::{decode, encode};
    #[test]
    fn smooth_path_can_restart_after_a_large_jump() {
        let mut prev = vec![0.; 100];
        prev[3] = 4.;
        prev[92] = 1.;
        let original = prev.clone();
        let mut back = vec![0; 100];
        transition(&mut prev, &mut back);
        for (i, &v) in prev.iter().enumerate() {
            let value = |k: usize| original[k] - (i.abs_diff(k) as f32 * STEP_COST).min(RESET_COST);
            let expected = (0..100).map(value).fold(f32::NEG_INFINITY, f32::max);
            assert!((v - expected).abs() < 1e-4);
            assert!((v - value(back[i] as usize)).abs() < 1e-4);
        }
    }

    #[test]
    fn continuous_vibrato_and_harmonics_use_existing_codec() {
        let mut ph = 0f64;
        let x: Vec<_> = (0..14401)
            .map(|i| {
                let t = i as f64 / 24000.;
                let f = 325. + 300. * t + 30. * (std::f64::consts::TAU * 8. * t).sin();
                ph += std::f64::consts::TAU * f / 24000.;
                (0.3 * ph.sin() + 0.23 * (ph * 2.).sin() + 0.1 * (ph * 3.).sin()) as f32
            })
            .collect();
        for budget in [Budget::B256, Budget::K1, Budget::K4] {
            let models = candidates(&x, budget, &AtomicBool::new(false));
            let p = models.iter().find(|p| p.tones.len() >= 2).unwrap();
            let main = &p.tones[0];
            assert!(main.freq.last().unwrap() - main.freq[0] > 100.);
            assert!(main.times.windows(2).all(|w| w[0] < w[1]));
            for patch in models {
                let bytes = encode(&patch).unwrap();
                assert!(bytes.len() <= budget.bytes());
                assert_eq!(decode(&bytes).unwrap().samples, 14401);
            }
        }
        assert!(candidates(&x, Budget::K1, &AtomicBool::new(true)).is_empty());
    }
}
