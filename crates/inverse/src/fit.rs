//! 拟合求解：初解 → 相位/种子探测 → encode/decode 量化 → **逐轮单坐标/组候选**优化。
//!
//! 每轮对每个仍在竞争的方案尝试一个坐标的两个方向或一个组候选，
//! 而非全参数扫描。坐标按影响力分层交错遍历（先各层全局参数，再按时间节点交错各层曲线点），
//! 使有限轮数优先命中高影响参数。每轮一次进度回调。
//!
//! 不变量：进度与最终 patch 永远是历史最佳且已 encode/decode 量化；报告 loss 等于
//! `loss(reference, synthesize(patch))`。参考特征 / FFT 计划缓存，取消每次评估前 Relaxed 检查。

use crate::analysis::initial_candidates;
use crate::dsp::wrap_phase;
use crate::loss::{LossContext, LossWeights};
use std::sync::atomic::{AtomicBool, Ordering};
use tinysfx_core::{Budget, Patch, decode, encode, synthesize};

/// 一次进度报告：迭代序号（0 为初始解）、历史最佳损失、已量化的最佳 patch。
#[derive(Clone, Debug)]
pub struct Progress {
    pub iteration: usize,
    pub loss: f32,
    pub patch: Patch,
}

#[derive(Clone, Copy)]
enum Coord {
    ToneFreq(usize, usize),
    ToneAmp(usize, usize),
    ToneDecay(usize),
    TonePhase(usize),
    NoiseCenter(usize),
    NoiseBw(usize),
    LowEdge(usize),
    HighEdge(usize),
    NoiseAmp(usize, usize),
    NoiseDecay(usize),
    ModRate(usize),
    ModDepth(usize),
    ModPhase(usize),
    HitStart(usize),
    HitAttack(usize),
    HitTail(usize),
    HitGain(usize),
    HitCenter(usize),
    HitBw(usize),
}

#[derive(Clone, Copy)]
enum Group {
    MuteNoise,
    NoiseScale(f32),
    ToneScale(f32),
}

#[derive(Clone, Copy)]
enum Move {
    Group(Group),
    Coord(usize),
}

fn quantize(p: &Patch) -> Result<Patch, String> {
    let bytes = encode(p)?;
    decode(&bytes)
}

fn apply_coord(p: &mut Patch, c: Coord, d: f32) {
    match c {
        Coord::ModRate(i) => {
            let m = p.noises[i].texture.as_mut().unwrap();
            m.rate = (m.rate + d).clamp(0., 100.);
        }
        Coord::ModDepth(i) => {
            let m = p.noises[i].texture.as_mut().unwrap();
            m.depth = (m.depth + d).clamp(0., 1.);
        }
        Coord::ModPhase(i) => {
            let m = p.noises[i].texture.as_mut().unwrap();
            m.phase = wrap_phase(m.phase + d);
        }
        Coord::HitStart(i) => {
            let t = &mut p.transients[i];
            t.start = (t.start + d).clamp(0., 1.);
        }
        Coord::HitGain(i) => {
            let t = &mut p.transients[i];
            t.gain = (t.gain + d).clamp(0., 1.);
        }
        Coord::HitAttack(i) => {
            let t = &mut p.transients[i];
            t.attack_ms = (t.attack_ms + d).clamp(0., 50.);
        }
        Coord::HitTail(i) => {
            let t = &mut p.transients[i];
            t.release_ms = (t.release_ms + d).clamp(1., 1000.);
        }
        Coord::HitCenter(i) => {
            let t = &mut p.transients[i];
            t.center = (t.center + d).clamp(20., 11900.);
        }
        Coord::HitBw(i) => {
            let t = &mut p.transients[i];
            t.bandwidth = (t.bandwidth + d).clamp(20., 12000.);
        }
        Coord::ToneFreq(t, i) => p.tones[t].freq[i] = (p.tones[t].freq[i] + d).clamp(20.0, 11900.0),
        Coord::ToneAmp(t, i) => p.tones[t].amp[i] = (p.tones[t].amp[i] + d).clamp(0.0, 1.0),
        Coord::ToneDecay(t) => p.tones[t].decay = (p.tones[t].decay + d).clamp(0.0, 100.0),
        Coord::TonePhase(t) => p.tones[t].phase = wrap_phase(p.tones[t].phase + d),
        Coord::NoiseCenter(n) => p.noises[n].center = (p.noises[n].center + d).clamp(20.0, 11900.0),
        Coord::LowEdge(n) | Coord::HighEdge(n) => {
            let a = &mut p.noises[n];
            let mut low = (a.center - 0.5 * a.bandwidth).max(10.);
            let mut high = (a.center + 0.5 * a.bandwidth).min(11990.);
            if high - low < 20. {
                return;
            }
            if matches!(c, Coord::LowEdge(_)) {
                low = (low + d).clamp(10., high - 20.);
            } else {
                high = (high + d).clamp(low + 20., 11990.);
            }
            a.center = ((low + high) * 0.5).clamp(20., 11900.);
            a.bandwidth = high - low;
        }
        Coord::NoiseBw(n) => {
            p.noises[n].bandwidth = (p.noises[n].bandwidth + d).clamp(20.0, 12000.0)
        }
        Coord::NoiseAmp(n, i) => p.noises[n].amp[i] = (p.noises[n].amp[i] + d).clamp(0.0, 1.0),
        Coord::NoiseDecay(n) => p.noises[n].decay = (p.noises[n].decay + d).clamp(0.0, 100.0),
    }
}

fn apply_group(p: &mut Patch, g: Group) {
    match g {
        Group::MuteNoise => {
            for nz in p.noises.iter_mut() {
                nz.amp.fill(0.0);
            }
        }
        Group::NoiseScale(s) => {
            for nz in p.noises.iter_mut() {
                for a in nz.amp.iter_mut() {
                    *a = (*a * s).clamp(0.0, 1.0);
                }
            }
        }
        Group::ToneScale(s) => {
            for t in p.tones.iter_mut() {
                for a in t.amp.iter_mut() {
                    *a = (*a * s).clamp(0.0, 1.0);
                }
            }
        }
    }
}

fn base_step(p: &Patch, c: Coord) -> f32 {
    match c {
        Coord::ModRate(_) => 6000. / p.samples as f32,
        Coord::ModDepth(_) => 0.08,
        Coord::ModPhase(_) => 0.4,
        Coord::HitStart(_) => 24. / p.samples as f32,
        Coord::HitGain(i) => (p.transients[i].gain * 0.2).max(0.005),
        Coord::HitAttack(_) => 1.,
        Coord::HitTail(i) => p.transients[i].release_ms * 0.25,
        Coord::HitCenter(i) => p.transients[i].center * 0.1,
        Coord::HitBw(i) => p.transients[i].bandwidth * 0.2,
        Coord::ToneFreq(t, i) => (p.tones[t].freq[i] * 0.01).max(2.0),
        Coord::ToneAmp(_, _) => 0.08,
        Coord::NoiseAmp(n, i) if p.noises[n].texture.is_some() => {
            (p.noises[n].amp[i] * 0.18).max(0.002)
        }
        Coord::NoiseAmp(_, _) => 0.08,
        Coord::ToneDecay(t) => (p.tones[t].decay * 0.2 + 0.5).max(1.0),
        Coord::TonePhase(_) => std::f32::consts::FRAC_PI_4 / 2.0,
        Coord::NoiseCenter(n) => (p.noises[n].center * 0.05).max(5.0),
        Coord::LowEdge(n) => ((p.noises[n].center - 0.5 * p.noises[n].bandwidth) * 0.12).max(5.),
        Coord::HighEdge(n) => ((p.noises[n].center + 0.5 * p.noises[n].bandwidth) * 0.06).max(5.),
        Coord::NoiseBw(n) => (p.noises[n].bandwidth * 0.1).max(10.0),
        Coord::NoiseDecay(n) => (p.noises[n].decay * 0.2 + 0.5).max(1.0),
    }
}

/// 影响力分层交错遍历顺序。
fn build_order(p: &Patch) -> Vec<Coord> {
    let npts = p
        .tones
        .iter()
        .map(|t| t.amp.len())
        .chain(p.noises.iter().map(|n| n.amp.len()))
        .max()
        .unwrap_or(0);
    let mut v = Vec::new();
    // 第一层：各层全局参数（衰减/相位/中心/带宽），跨层交错。
    for t in 0..p.tones.len() {
        v.push(Coord::ToneDecay(t));
        v.push(Coord::TonePhase(t));
    }
    for (n, noise) in p.noises.iter().enumerate() {
        v.push(Coord::NoiseDecay(n));
        if noise.texture.as_ref().is_some_and(|m| m.depth > 0.) {
            v.extend([Coord::ModRate(n), Coord::ModDepth(n), Coord::ModPhase(n)]);
        }
        if noise.center != 0.0 {
            if noise.texture.as_ref().is_some_and(|t| t.sharp) {
                v.extend([Coord::LowEdge(n), Coord::HighEdge(n)]);
            }
            v.push(Coord::NoiseCenter(n));
            v.push(Coord::NoiseBw(n));
        }
    }
    for i in 0..p.transients.len() {
        v.extend([
            Coord::HitGain(i),
            Coord::HitStart(i),
            Coord::HitAttack(i),
            Coord::HitTail(i),
            Coord::HitCenter(i),
            Coord::HitBw(i),
        ]);
    }
    // Visit both ends before refining the middle of long envelopes.
    for k in 0..npts {
        for (t, layer) in p.tones.iter().enumerate() {
            if k < layer.amp.len() {
                v.extend([Coord::ToneFreq(t, k), Coord::ToneAmp(t, k)]);
            }
        }
        for (n, layer) in p.noises.iter().enumerate() {
            if k < layer.amp.len() {
                let i = if k % 2 == 0 {
                    k / 2
                } else {
                    layer.amp.len() - 1 - k / 2
                };
                v.push(Coord::NoiseAmp(n, i));
            }
        }
    }
    v
}

/// Independent coordinate state for each topology. During a race each active model
/// gets one move per round. Only the best snapshot is published.
struct Search {
    patch: Patch,
    loss: f32,
    order: Vec<Coord>,
    base: Vec<f32>,
    step: Vec<f32>,
    schedule: Vec<Move>,
    cursor: usize,
}
impl Search {
    fn new(best_patch: Patch, loss: f32) -> Self {
        let order = build_order(&best_patch);
        let base: Vec<f32> = order.iter().map(|&c| base_step(&best_patch, c)).collect();
        let step = base.clone();

        // 调度：先结构组候选（去多余噪声 / 整体缩放），再交错坐标。
        let groups = [
            Group::MuteNoise,
            Group::NoiseScale(0.5),
            Group::NoiseScale(0.25),
            Group::ToneScale(1.5),
            Group::ToneScale(2.0),
            Group::ToneScale(0.75),
        ];
        let mut schedule: Vec<Move> = groups.iter().map(|&g| Move::Group(g)).collect();
        if best_patch.noises.iter().any(|n| n.texture.is_some()) {
            schedule.extend([
                Move::Group(Group::NoiseScale(1.12)),
                Move::Group(Group::NoiseScale(0.90)),
            ]);
        }
        schedule.extend((0..order.len()).map(Move::Coord));

        Self {
            patch: best_patch,
            loss,
            order,
            base,
            step,
            schedule,
            cursor: 0,
        }
    }
    fn advance(&mut self, eval: &mut impl FnMut(&Patch) -> f32, cancel: &AtomicBool) {
        let mv = self.schedule[self.cursor % self.schedule.len()];
        self.cursor += 1;
        match mv {
            Move::Group(g) => {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let mut cand = self.patch.clone();
                apply_group(&mut cand, g);
                if let Ok(q) = quantize(&cand) {
                    let l = eval(&q);
                    if l < self.loss - 1e-7 {
                        self.loss = l;
                        self.patch = q;
                    }
                }
            }
            Move::Coord(ci) => {
                let c = self.order[ci];
                for &dir in &[1.0f32, -1.0] {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let mut cand = self.patch.clone();
                    apply_coord(&mut cand, c, dir * self.step[ci]);
                    let q = match quantize(&cand) {
                        Ok(q) => q,
                        Err(_) => continue,
                    };
                    let l = eval(&q);
                    if l < self.loss - 1e-7 {
                        self.loss = l;
                        self.patch = q;
                        self.step[ci] = (self.step[ci] * 1.3).min(self.base[ci] * 4.0);
                    } else {
                        self.step[ci] = (self.step[ci] * 0.5).max(self.base[ci] / 64.0);
                    }
                }
            }
        }
    }
}

// Every candidate entering the race has paid its complete storage cost.
// Keep each family independent until its global parameters have been probed.
struct Seed {
    patch: Patch,
    loss: f32,
}
impl Seed {
    fn consider(
        &mut self,
        candidate: Patch,
        eval: &mut impl FnMut(&Patch) -> f32,
    ) -> Result<(), String> {
        let q = quantize(&candidate)?;
        let loss = eval(&q);
        if loss < self.loss
            || (loss == self.loss
                && tinysfx_core::encoded_len(&q) < tinysfx_core::encoded_len(&self.patch))
        {
            self.patch = q;
            self.loss = loss;
        }
        Ok(())
    }

    fn balance(
        &mut self,
        eval: &mut impl FnMut(&Patch) -> f32,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let Some((i, band)) = self
            .patch
            .noises
            .iter()
            .enumerate()
            .filter(|(_, n)| n.texture.as_ref().is_some_and(|t| t.sharp))
            .min_by(|a, b| a.1.center.total_cmp(&b.1.center))
        else {
            return Ok(());
        };
        let low = (band.center - band.bandwidth * 0.5).max(10.);
        let seed = self.patch.clone();
        for scale in [1., 1.35, 1.5, 0.8, 1.15, 2.] {
            for gain_db in [0., 1., 2., 3., -1.] {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let mut p = seed.clone();
                apply_coord(&mut p, Coord::LowEdge(i), low * (scale - 1.));
                let gain = 10f32.powf(gain_db / 20.);
                apply_group(&mut p, Group::NoiseScale(gain));
                apply_group(&mut p, Group::ToneScale(gain));
                self.consider(p, eval)?;
            }
        }
        Ok(())
    }
}

/// 拟合参考音频到给定预算的 patch。
///
/// `iterations` 为优化轮数（每轮每个在选模型一次坐标或组搜索；0 表示仅返回量化初解）。
pub fn fit(
    samples: &[f32],
    budget: Budget,
    iterations: usize,
    cancel: &AtomicBool,
    mut progress: impl FnMut(&Progress),
) -> Result<Progress, String> {
    if !(tinysfx_core::MIN_SAMPLES as usize..=tinysfx_core::MAX_SAMPLES as usize)
        .contains(&samples.len())
    {
        return Err("需要 0.1 到 10 秒的单声道输入".into());
    }
    if samples.iter().any(|s| !s.is_finite()) {
        return Err("音频包含非有限采样".into());
    }
    let mut ctx = LossContext::new(samples, LossWeights::default());
    let mut eval = |p: &Patch| -> f32 { ctx.evaluate(&synthesize(p)) };

    // 候选竞争：音调+屏蔽噪声 vs 纯噪声(全谱)。各做相位约定 / 种子探测，按 loss 取最优。
    let inits = initial_candidates(samples, budget, cancel);
    let mut best_patch = inits[0].clone();
    let tracked = best_patch.clone();
    let mut best_loss = f32::INFINITY;
    let offsets = [
        0.0,
        std::f32::consts::FRAC_PI_2,
        std::f32::consts::PI,
        3.0 * std::f32::consts::FRAC_PI_2,
    ];
    let seeds = [0u32, 1, 2, 3, 5, 7, 42, 1234];
    for init in &inits {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut local = init.clone();
        let mut local_loss = f32::INFINITY;
        if init.tones.is_empty() {
            local_loss = eval(&local);
        } else {
            for off in offsets {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let mut cand = init.clone();
                for t in cand.tones.iter_mut() {
                    t.phase = wrap_phase(t.phase + off);
                }
                let l = eval(&cand);
                if l < local_loss {
                    local_loss = l;
                    local = cand;
                }
            }
        }
        for seed in seeds {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let mut cand = local.clone();
            cand.seed = seed;
            let l = eval(&cand);
            if l < local_loss {
                local_loss = l;
                local = cand;
            }
        }
        if local_loss < best_loss {
            best_loss = local_loss;
            best_patch = local;
        }
    }

    let conventional = quantize(&best_patch)?;
    let conventional_loss = eval(&conventional);
    let mut prior = Seed {
        patch: conventional.clone(),
        loss: conventional_loss,
    };
    if !cancel.load(Ordering::Relaxed) {
        for p in crate::texture::candidates(samples, budget, &tracked, cancel) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            prior.consider(p, &mut eval)?;
        }
    }
    let mut alternative = Seed {
        patch: prior.patch.clone(),
        loss: prior.loss,
    };
    // Sparse hits separated by silence already have explicit event times.
    // Replacing them with a continuous envelope loses the sharp attack.
    let mut sum = 0.;
    let mut square = 0.;
    for block in samples.chunks(96) {
        let e = block.iter().map(|v| v * v).sum::<f32>();
        sum += e;
        square += e * e;
    }
    let isolated = !prior.patch.transients.is_empty()
        && sum * sum < 0.12 * square * samples.len().div_ceil(96) as f32;
    if !cancel.load(Ordering::Relaxed) && prior.loss > 0. && !isolated {
        let mut noise = Seed {
            patch: prior.patch.clone(),
            loss: f32::INFINITY,
        };
        for p in crate::balance::candidates(samples, &prior.patch, cancel) {
            for scale in [1., 0.82] {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let mut candidate = p.clone();
                apply_group(&mut candidate, Group::NoiseScale(scale));
                noise.consider(candidate, &mut eval)?;
            }
        }
        if noise.loss.is_finite() {
            noise.balance(&mut eval, cancel)?;
            alternative.consider(noise.patch, &mut eval)?;
        }
        for p in crate::pitch::candidates(samples, budget, cancel) {
            for tone in [1., 0.75] {
                for noise in [1., 0.65] {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let mut candidate = p.clone();
                    apply_group(&mut candidate, Group::ToneScale(tone));
                    apply_group(&mut candidate, Group::NoiseScale(noise));
                    alternative.consider(candidate, &mut eval)?;
                }
            }
        }
    }
    let mut best = Progress {
        iteration: 0,
        loss: alternative.loss,
        patch: alternative.patch.clone(),
    };
    progress(&best);
    if iterations == 0 || cancel.load(Ordering::Relaxed) {
        return Ok(best);
    }
    let mut winner = Search::new(alternative.patch, alternative.loss);
    let mut challenger = if prior.patch != winner.patch {
        Some(Search::new(prior.patch, prior.loss))
    } else if winner.patch != conventional && conventional_loss < 1.5 * best.loss {
        Some(Search::new(conventional, conventional_loss))
    } else {
        None
    };
    // Preserve the same search prefix for 200, 500 and 1000 round runs.
    // A compact model can improve faster than a large initial winner.
    // At 200 rounds keep a close race, or a rapidly closing gap, alive
    // through round 500. A clear loser does not double the full search.
    let initial_gap = challenger.as_ref().map_or(0., |s| s.loss - winner.loss);
    for it in 1..=iterations {
        if cancel.load(Ordering::Relaxed) {
            return Ok(best);
        }
        winner.advance(&mut eval, cancel);
        if let Some(other) = challenger.as_mut()
            && it <= 500
        {
            other.advance(&mut eval, cancel);
            if other.loss < winner.loss {
                std::mem::swap(other, &mut winner);
            }
        }
        if it == 200
            && let Some(other) = challenger.as_ref()
        {
            let gap = other.loss - winner.loss;
            let closing = gap <= initial_gap * 0.3 && gap < 0.15 * winner.loss;
            if gap > 0.035 * winner.loss && !closing {
                challenger = None;
            }
        }
        best.iteration = it;
        if winner.loss < best.loss {
            best.loss = winner.loss;
            best.patch = winner.patch.clone();
        }
        progress(&best);
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use tinysfx_core::{Noise, SAMPLE_RATE, Tone};

    fn beep_patch(budget: Budget, freq: f32, decay: f32, samples: u32) -> Patch {
        let (_, _, p) = budget.limits();
        Patch {
            transients: vec![],
            budget,
            seed: 42,
            samples,
            tones: vec![Tone {
                times: vec![],
                freq: vec![freq; p],
                amp: vec![0.7; p],
                decay,
                phase: 0.3,
            }],
            noises: vec![],
        }
    }

    #[test]
    fn iterations_zero_returns_quantized_initial() {
        let p = beep_patch(Budget::B256, 880.0, 6.0, 9600);
        let x = synthesize(&p);
        let cancel = AtomicBool::new(false);
        let mut count = 0;
        let r = fit(&x, Budget::B256, 0, &cancel, |_| count += 1).unwrap();
        assert_eq!(r.iteration, 0);
        assert!(count >= 1);
        let bytes = encode(&r.patch).unwrap();
        assert_eq!(encode(&decode(&bytes).unwrap()).unwrap(), bytes);
    }

    #[test]
    fn precancelled_returns_initial_fast() {
        let p = beep_patch(Budget::B256, 880.0, 6.0, 9600);
        let x = synthesize(&p);
        let cancel = AtomicBool::new(true);
        let r = fit(&x, Budget::B256, 50, &cancel, |_| {}).unwrap();
        assert_eq!(r.iteration, 0);
    }

    #[test]
    fn progress_monotonic_and_quantized() {
        let p = beep_patch(Budget::B256, 880.0, 6.0, 9600);
        let x = synthesize(&p);
        let cancel = AtomicBool::new(false);
        let mut losses = Vec::new();
        let mut iters = Vec::new();
        let r = fit(&x, Budget::B256, 12, &cancel, |pr| {
            losses.push(pr.loss);
            iters.push(pr.iteration);
            let b = encode(&pr.patch).unwrap();
            assert_eq!(
                encode(&decode(&b).unwrap()).unwrap(),
                b,
                "not quantized at {}",
                pr.iteration
            );
        })
        .unwrap();
        for w in losses.windows(2) {
            assert!(w[1] <= w[0] + 1e-6, "loss increased {} -> {}", w[0], w[1]);
        }
        // 每轮一次进度，序号递增。
        assert_eq!(iters, (0..=12).collect::<Vec<_>>());
        let recomputed = crate::loss(&x, &synthesize(&r.patch));
        assert!(
            (recomputed - r.loss).abs() < 1e-4,
            "{} vs {}",
            recomputed,
            r.loss
        );
    }

    #[test]
    fn deterministic() {
        let p = beep_patch(Budget::K1, 660.0, 8.0, 9600);
        let x = synthesize(&p);
        let cancel = AtomicBool::new(false);
        let a = fit(&x, Budget::K1, 20, &cancel, |_| {}).unwrap();
        let b = fit(&x, Budget::K1, 20, &cancel, |_| {}).unwrap();
        assert_eq!(encode(&a.patch).unwrap(), encode(&b.patch).unwrap());
        assert_eq!(a.loss, b.loss);
    }

    #[test]
    fn cancel_mid_run() {
        let p = beep_patch(Budget::B256, 880.0, 6.0, 9600);
        let x = synthesize(&p);
        let cancel = AtomicBool::new(false);
        let r = fit(&x, Budget::B256, 1000, &cancel, |pr| {
            if pr.iteration >= 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap();
        assert!(r.iteration <= 3, "ran too long: {}", r.iteration);
    }

    #[test]
    fn improves_beep() {
        let p = beep_patch(Budget::B256, 880.0, 6.0, 9600);
        let x = synthesize(&p);
        let cancel = AtomicBool::new(false);
        let init = fit(&x, Budget::B256, 0, &cancel, |_| {}).unwrap();
        let fitted = fit(&x, Budget::B256, 80, &cancel, |_| {}).unwrap();
        assert!(fitted.loss <= init.loss + 1e-6);
        assert!(fitted.loss < 0.35, "beep loss {}", fitted.loss);
        let t = &fitted.patch.tones[0];
        let f = t.freq.iter().sum::<f32>() / t.freq.len() as f32;
        assert!((f - 880.0).abs() < 20.0, "freq {f}");
    }

    #[test]
    fn empty_input_err() {
        let cancel = AtomicBool::new(false);
        assert!(fit(&[], Budget::B256, 1, &cancel, |_| {}).is_err());
    }

    #[test]
    fn noise_sound_fits() {
        let (_, _, p) = Budget::K1.limits();
        let patch = Patch {
            transients: vec![],
            budget: Budget::K1,
            seed: 7,
            samples: 9600,
            tones: vec![],
            noises: vec![Noise {
                texture: None,
                times: vec![],
                center: 1800.0,
                bandwidth: 1200.0,
                amp: vec![0.6; p],
                decay: 3.0,
            }],
        };
        let x = synthesize(&patch);
        let cancel = AtomicBool::new(false);
        let init = fit(&x, Budget::K1, 0, &cancel, |_| {}).unwrap();
        let r = fit(&x, Budget::K1, 60, &cancel, |_| {}).unwrap();
        // 噪声为随机实现，SC 项有 ~2.1 本底；要求不劣化且可辨认（保留噪声层）。
        assert!(
            r.loss <= init.loss + 1e-6,
            "worsened: {} -> {}",
            init.loss,
            r.loss
        );
        assert!(r.loss < 2.6, "noise loss {}", r.loss);
        assert!(!r.patch.noises.is_empty());
    }

    #[test]
    fn sweep_improves_within_48() {
        // 48 轮内快扫频须改善。
        let n = 8400;
        let dur = n as f32 / SAMPLE_RATE as f32;
        let mut phase = 0.0f64;
        let mut x = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / SAMPLE_RATE as f32;
            let f = 300.0 * (3200.0f32 / 300.0).powf(t / dur);
            x.push(0.7 * phase.sin() as f32);
            phase += TAU as f64 * f as f64 / SAMPLE_RATE as f64;
        }
        let cancel = AtomicBool::new(false);
        let init = fit(&x, Budget::K1, 0, &cancel, |_| {}).unwrap();
        let fitted = fit(&x, Budget::K1, 48, &cancel, |_| {}).unwrap();
        assert!(
            fitted.loss < init.loss - 1e-4,
            "no improvement: {} -> {}",
            init.loss,
            fitted.loss
        );
        assert!(fitted.loss < 1.0, "sweep loss {}", fitted.loss);
    }
}
