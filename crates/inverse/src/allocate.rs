//! Rate allocation for variable SFX2 records. Each layer competes with silence,
//! a coarse approximation and successively denser grids. Envelope distortion
//! is a cheap proxy here. The fitter scores the quantized mix in full.
use tinysfx_core::{Noise, Patch, Tone, Transient, decode, encode, encoded_len};

#[derive(Clone)]
enum Layer {
    Tone(Tone),
    Noise(Noise),
    Hit(Transient),
}
impl Layer {
    fn push(&self, p: &mut Patch) {
        match self {
            Self::Tone(t) => p.tones.push(t.clone()),
            Self::Noise(t) => p.noises.push(t.clone()),
            Self::Hit(t) => p.transients.push(t.clone()),
        }
    }
    fn amp(&self) -> &[f32] {
        match self {
            Self::Tone(t) => &t.amp,
            Self::Noise(t) => &t.amp,
            Self::Hit(_) => &[],
        }
    }
    fn time(&self, i: usize) -> f32 {
        let (times, linear) = match self {
            Self::Tone(t) => (&t.times, false),
            Self::Noise(t) => (&t.times, t.texture.is_some()),
            Self::Hit(_) => unreachable!(),
        };
        if !times.is_empty() {
            return times[i] as f32 / 65535.;
        }
        let u = i as f32 / (self.amp().len() - 1) as f32;
        if linear { u } else { u * u }
    }
    fn approx(&self, indices: &[usize]) -> Self {
        let times = if indices.len() == self.amp().len() || indices.len() == 2 {
            vec![]
        } else {
            indices
                .iter()
                .map(|&i| (self.time(i) * 65535.).round() as u16)
                .collect()
        };
        let amp = indices.iter().map(|&i| self.amp()[i]).collect();
        match self {
            Self::Tone(t) => Self::Tone(Tone {
                amp,
                times,
                freq: indices.iter().map(|&i| t.freq[i]).collect(),
                ..t.clone()
            }),
            Self::Noise(t) => Self::Noise(Noise {
                amp,
                times,
                ..t.clone()
            }),
            Self::Hit(_) => unreachable!(),
        }
    }

    // Predict the error of a piecewise linear segment. Pitch error only
    // costs bits where the oscillator is audible.
    fn error(&self, i: usize, l: usize, r: usize) -> f32 {
        let u = (self.time(i) - self.time(l)) / (self.time(r) - self.time(l));
        let interp = |a: &[f32]| a[l] + u * (a[r] - a[l]);
        let a = self.amp();
        let mut e = (a[i] - interp(a)).powi(2);
        if let Self::Tone(t) = self {
            let delta = (t.freq[i] - interp(&t.freq)).abs() / t.freq[i];
            e += a[i].powi(2) * (40. * delta).min(1.).powi(2);
        }
        e
    }
}
struct Choice {
    layer: Layer,
    bytes: usize,
    benefit: f32,
}

fn options(layer: Layer, empty: &Patch) -> Vec<Choice> {
    let mut result = vec![];
    let mut add = |layer: Layer, benefit: f32| {
        let mut q = empty.clone();
        layer.push(&mut q);
        let bytes = encoded_len(&q) - encoded_len(empty);
        if encoded_len(&q) <= empty.budget.bytes() && benefit > 0. {
            result.push(Choice {
                layer,
                bytes,
                benefit,
            });
        }
    };
    if let Layer::Hit(h) = &layer {
        let duration = empty.samples as f32 / 24.;
        // Short attacks have little integrated energy but a high peak salience.
        let weight = (h.release_ms / duration).clamp(0.001, 1.).sqrt();
        add(layer.clone(), h.gain * h.gain * weight);
        return result;
    }
    let a = layer.amp();
    let n = a.len();
    let energy = a.iter().map(|x| x * x).sum::<f32>() / n as f32;
    let mut idx = vec![0, n - 1];
    loop {
        let (mut sum, mut peak, mut next) = (0., 0., 0);
        for seg in idx.windows(2) {
            for i in seg[0] + 1..seg[1] {
                let e = layer.error(i, seg[0], seg[1]);
                sum += e;
                if e > peak {
                    peak = e;
                    next = i;
                }
            }
        }
        let count = idx.len();
        if count <= 8 || count.is_power_of_two() || peak <= 1e-10 {
            add(layer.approx(&idx), energy - sum / n as f32);
        }
        if peak <= 1e-10 || count >= n.min(128) {
            break;
        }
        idx.insert(idx.partition_point(|&v| v < next), next);
    }
    // Dense uniform envelopes avoid spending two bytes per time stamp.
    if let Layer::Noise(t) = &layer
        && t.texture.is_some()
    {
        for m in [8, 16, 32, 64, 128, 256].into_iter().filter(|&m| m < n) {
            let at = |i: usize| ((n - 1) * i + (m - 1) / 2) / (m - 1);
            let amp: Vec<_> = (0..m).map(|i| a[at(i)]).collect();
            let mse = a
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    let u = (i * (m - 1)) as f32 / (n - 1) as f32;
                    let k = (u as usize).min(m - 2);
                    (x - amp[k] - (amp[k + 1] - amp[k]) * (u - k as f32)).powi(2)
                })
                .sum::<f32>()
                / n as f32;
            add(
                Layer::Noise(Noise {
                    amp,
                    times: vec![],
                    ..t.clone()
                }),
                energy - mse,
            );
        }
    }
    add(layer, energy);
    result
}

/// Return candidates at different byte targets. Quantize before comparing
/// whole-mix loss, including layer counts, time grid and modulation overhead.
pub fn allocate(src: &Patch) -> Vec<Patch> {
    let empty = Patch {
        budget: src.budget,
        seed: src.seed,
        samples: src.samples,
        tones: vec![],
        noises: vec![],
        transients: vec![],
    };
    let menus = src
        .tones
        .iter()
        .cloned()
        .map(Layer::Tone)
        .chain(src.noises.iter().cloned().map(Layer::Noise))
        .chain(src.transients.iter().cloned().map(Layer::Hit))
        .map(|l| options(l, &empty))
        .collect::<Vec<_>>();
    let mut chosen: Vec<Option<&Choice>> = vec![None; menus.len()];
    let mut used = encoded_len(&empty);
    let mut patches = vec![];
    for limit in [src.budget.bytes() / 2, src.budget.bytes()] {
        loop {
            let mut winner = None;
            let mut best = 0.;
            for (i, menu) in menus.iter().enumerate() {
                let bytes = chosen[i].map_or(0, |s| s.bytes);
                let benefit = chosen[i].map_or(0., |s| s.benefit);
                for c in menu {
                    if c.bytes <= bytes || used + c.bytes - bytes > limit {
                        continue;
                    }
                    let rate = (c.benefit - benefit) / (c.bytes - bytes) as f32;
                    if rate > best {
                        winner = Some((i, c, c.bytes - bytes));
                        best = rate;
                    }
                }
            }
            let Some((i, c, cost)) = winner else { break };
            chosen[i] = Some(c);
            used += cost;
        }
        let mut p = empty.clone();
        for c in chosen.iter().flatten() {
            c.layer.push(&mut p)
        }
        debug_assert_eq!(used, encoded_len(&p));
        if let Ok(q) = encode(&p).and_then(|b| decode(&b))
            && patches.last() != Some(&q)
        {
            patches.push(q)
        }
    }
    patches
}

#[cfg(test)]
mod tests {
    use super::*;
    use tinysfx_core::Budget;

    #[test]
    fn sharp_bends_get_nonuniform_knots_and_silence_costs_nothing() {
        let mut amp = vec![0.; 40];
        amp[8] = 1.;
        let p = Patch {
            seed: 7,
            budget: Budget::B256,
            samples: 24000,
            tones: vec![Tone {
                freq: vec![940.; 40],
                times: vec![],
                phase: 0.,
                decay: 0.,
                amp,
            }],
            noises: vec![Noise {
                texture: None,
                times: vec![],
                center: 0.,
                bandwidth: 200.,
                decay: 0.,
                amp: vec![0.; 50],
            }],
            transients: vec![],
        };
        let q = allocate(&p).pop().unwrap();
        assert!(q.noises.is_empty());
        assert!(q.tones[0].amp.len() < 10);
        assert!(q.tones[0].times.iter().any(|&t| t > 2700 && t < 2800));
        assert!(encoded_len(&q) < encoded_len(&p));
    }
}
