//! Patch 数据结构、严格校验与 JSON 表示（JSON 需默认开启的 `json` feature）。

use crate::budget::Budget;
use crate::{MAX_SAMPLES, MIN_SAMPLES};

/// 正弦频率允许范围（Hz，含端点）。
pub(crate) const FREQ_MIN: f32 = 20.0;
pub(crate) const FREQ_MAX: f32 = 11900.0;
/// 噪声带宽允许范围（Hz，含端点）。
pub(crate) const BW_MIN: f32 = 20.0;
pub(crate) const BW_MAX: f32 = 12000.0;
/// 衰减系数上限（s^-1）。
pub(crate) const DECAY_MAX: f32 = 100.0;

fn in_range(x: f32, lo: f32, hi: f32) -> bool {
    x.is_finite() && x >= lo && x <= hi
}

/// 一个音效的完整参数描述。
///
/// 曲线长度按层独立。无显式时间网格时，纹理噪声等距采样，其余采用平方时间。
/// 显式时间网格用 u16 表达相对时间，端点为 0 和 65535。
/// 采样时按时间线性插值，并整体乘以 `exp(-decay * t)`。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Patch {
    pub transients: Vec<Transient>,
    /// 字节预算档位，决定数量上限、曲线点数与量化精度。
    pub budget: Budget,
    /// 噪声随机种子（确定性合成）。
    pub seed: u32,
    /// 采样数，必须在 `MIN_SAMPLES..=MAX_SAMPLES`（0.1–10 秒）。
    pub samples: u32,
    /// 正弦层。
    pub tones: Vec<Tone>,
    /// 噪声层。
    pub noises: Vec<Noise>,
}

/// 一个正弦层：时变频率与幅度包络 + 指数衰减。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Tone {
    pub times: Vec<u16>,
    /// 瞬时频率曲线（Hz，20..=11900）。
    pub freq: Vec<f32>,
    /// 幅度曲线（0..=1）。
    pub amp: Vec<f32>,
    /// 指数衰减系数（s^-1，0..=100），包络另乘 `exp(-decay*t)`。
    pub decay: f32,
    /// 初始相位（弧度，0..=TAU）。
    pub phase: f32,
}

/// 一个噪声层：白噪声或带通噪声 + 幅度包络与指数衰减。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Noise {
    pub times: Vec<u16>,
    pub texture: Option<Texture>,
    /// 带通中心频率（Hz）。`0` 表示白噪声；否则必须在 20..=11900。
    pub center: f32,
    /// 带通带宽（Hz，20..=12000），白噪声时忽略但仍需合法。
    pub bandwidth: f32,
    /// 幅度曲线（0..=1）。
    pub amp: Vec<f32>,
    /// 指数衰减系数（s^-1，0..=100）。
    pub decay: f32,
}

/// A noise burst with a linear attack followed by an exponential tail.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Transient {
    /// Position as a fraction of the clip.
    pub start: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub gain: f32,
    pub center: f32,
    pub bandwidth: f32,
}

/// Sinusoidal amplitude modulation and optional steep band edges.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Texture {
    pub sharp: bool,
    pub rate: f32,
    pub depth: f32,
    pub phase: f32,
}

fn check_times(times: &[u16], n: usize, max: usize) -> Result<(), String> {
    if !(2..=max).contains(&n)
        || (!times.is_empty()
            && (times.len() != n
                || times[0] != 0
                || times[n - 1] != 65535
                || times.windows(2).any(|w| w[1] <= w[0])))
    {
        return Err("invalid envelope length or time grid".into());
    }
    Ok(())
}

fn check_curve(curve: &[f32], points: usize, lo: f32, hi: f32, what: &str) -> Result<(), String> {
    if curve.len() != points {
        return Err(format!(
            "{what}: curve has {} points, expected exactly {points}",
            curve.len()
        ));
    }
    for (i, &v) in curve.iter().enumerate() {
        if !in_range(v, lo, hi) {
            return Err(format!("{what}[{i}] = {v} out of range [{lo}, {hi}]"));
        }
    }
    Ok(())
}

/// 严格校验 patch 的全部约束。合法返回 `Ok(())`，否则给出具体原因。
///
/// 校验内容：时长范围、层数上限、时间严格递增、所有参数有限且落在
/// 规定区间（频率 20..=11900 Hz、幅度 0..=1、衰减 0..=100、相位 0..=TAU、
/// 噪声中心为 0 或 20..=11900、带宽 20..=12000）。
pub fn validate(patch: &Patch) -> Result<(), String> {
    let (max_tones, max_noises, _) = patch.budget.limits();
    if patch.samples < MIN_SAMPLES || patch.samples > MAX_SAMPLES {
        return Err(format!(
            "samples {} out of range [{MIN_SAMPLES}, {MAX_SAMPLES}] (0.1..=10 s)",
            patch.samples
        ));
    }
    if patch.tones.len() > max_tones {
        return Err(format!(
            "{} tones exceed budget limit {max_tones}",
            patch.tones.len()
        ));
    }
    if patch.noises.len() > max_noises {
        return Err(format!(
            "{} noises exceed budget limit {max_noises}",
            patch.noises.len()
        ));
    }
    if patch.transients.len() > 32 {
        return Err("too many transients".into());
    }
    for hit in &patch.transients {
        if !in_range(hit.start, 0., 1.)
            || !in_range(hit.attack_ms, 0., 50.)
            || !in_range(hit.release_ms, 1., 1000.)
            || !in_range(hit.gain, 0., 1.)
            || !(hit.center == 0. || in_range(hit.center, FREQ_MIN, FREQ_MAX))
            || !in_range(hit.bandwidth, BW_MIN, BW_MAX)
        {
            return Err("invalid transient".into());
        }
    }
    for (i, tone) in patch.tones.iter().enumerate() {
        let points = tone.amp.len();
        check_times(&tone.times, points, 127)?;
        check_curve(
            &tone.freq,
            points,
            FREQ_MIN,
            FREQ_MAX,
            &format!("tone[{i}].freq"),
        )?;
        check_curve(&tone.amp, points, 0.0, 1.0, &format!("tone[{i}].amp"))?;
        if !in_range(tone.decay, 0.0, DECAY_MAX) {
            return Err(format!("tone[{i}].decay = {} out of [0, 100]", tone.decay));
        }
        if !in_range(tone.phase, 0.0, std::f32::consts::TAU) {
            return Err(format!("tone[{i}].phase = {} out of [0, TAU]", tone.phase));
        }
    }
    for (i, noise) in patch.noises.iter().enumerate() {
        let points = noise.amp.len();
        check_times(&noise.times, points, 512)?;
        if let Some(t) = &noise.texture
            && (!in_range(t.rate, 0., 100.)
                || !in_range(t.depth, 0., 1.)
                || !in_range(t.phase, 0., std::f32::consts::TAU))
        {
            return Err("invalid noise modulation".into());
        }
        let center_ok = noise.center == 0.0 || in_range(noise.center, FREQ_MIN, FREQ_MAX);
        if !center_ok {
            return Err(format!(
                "noise[{i}].center = {} must be 0 (white) or in [20, 11900]",
                noise.center
            ));
        }
        if !in_range(noise.bandwidth, BW_MIN, BW_MAX) {
            return Err(format!(
                "noise[{i}].bandwidth = {} out of [20, 12000]",
                noise.bandwidth
            ));
        }
        check_curve(&noise.amp, points, 0.0, 1.0, &format!("noise[{i}].amp"))?;
        if !in_range(noise.decay, 0.0, DECAY_MAX) {
            return Err(format!(
                "noise[{i}].decay = {} out of [0, 100]",
                noise.decay
            ));
        }
    }
    if crate::encoded_len(patch) > patch.budget.bytes() {
        return Err("parameter budget exceeded".into());
    }
    Ok(())
}

/// 序列化为紧凑 JSON（先严格校验）。f32 以最短可往返表示输出。
///
/// 需要默认开启的 `json` feature。
#[cfg(feature = "json")]
pub fn to_json(patch: &Patch) -> Result<String, String> {
    validate(patch)?;
    serde_json::to_string(patch).map_err(|e| format!("json serialize: {e}"))
}

/// 从 JSON 解析并严格校验。拒绝未知字段与任何非法参数。
///
/// 需要默认开启的 `json` feature。
#[cfg(feature = "json")]
pub fn from_json(text: &str) -> Result<Patch, String> {
    let patch: Patch = serde_json::from_str(text).map_err(|e| format!("json parse: {e}"))?;
    validate(&patch)?;
    Ok(patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn tone(freq: f32, amp: f32, points: usize) -> Tone {
        Tone {
            times: vec![],
            freq: vec![freq; points],
            amp: vec![amp; points],
            decay: 0.0,
            phase: 0.0,
        }
    }

    pub(crate) fn valid_patch(budget: Budget) -> Patch {
        let (_, _, p) = budget.limits();
        Patch {
            transients: vec![],
            budget,
            seed: 42,
            samples: 24000,
            tones: vec![tone(440.0, 0.8, p)],
            noises: vec![Noise {
                texture: None,
                times: vec![],
                center: 0.0,
                bandwidth: 1000.0,
                amp: vec![0.3; p],
                decay: 2.0,
            }],
        }
    }

    #[test]
    fn valid_passes() {
        for b in [Budget::B256, Budget::K1, Budget::K4] {
            assert!(validate(&valid_patch(b)).is_ok());
        }
    }

    #[test]
    fn empty_layers_allowed() {
        let mut p = valid_patch(Budget::B256);
        p.tones.clear();
        p.noises.clear();
        assert!(validate(&p).is_ok());
    }

    #[test]
    fn rejects_bad_inputs() {
        let base = valid_patch(Budget::B256);
        let p = base.budget.limits().2;
        let mut bad = base.clone();
        bad.samples = 2399;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.samples = MAX_SAMPLES + 1;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.samples = u32::MAX;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones = vec![tone(440.0, 0.5, p); 5];
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].freq.pop();
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].freq[0] = 19.9;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].freq[0] = 11900.1;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].freq[0] = f32::NAN;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].amp[0] = f32::INFINITY;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].amp[0] = -0.1;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].decay = 100.1;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.tones[0].phase = 7.0;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.noises[0].center = 10.0;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.noises[0].bandwidth = 12000.1;
        assert!(validate(&bad).is_err());
        bad = base.clone();
        bad.noises[0].amp[0] = f32::NAN;
        assert!(validate(&bad).is_err());
    }

    #[test]
    fn boundary_values_valid() {
        let mut p = valid_patch(Budget::B256);
        let n = p.budget.limits().2;
        p.samples = MIN_SAMPLES;
        let t = &mut p.tones[0];
        t.freq = vec![FREQ_MIN; n];
        t.amp = vec![1.0; n];
        t.decay = DECAY_MAX;
        t.phase = std::f32::consts::TAU;
        p.noises[0].center = FREQ_MAX;
        p.noises[0].bandwidth = BW_MAX;
        assert!(validate(&p).is_ok());
        p.samples = MAX_SAMPLES;
        p.tones[0].freq = vec![FREQ_MAX; n];
        p.noises[0].bandwidth = BW_MIN;
        assert!(validate(&p).is_ok());
    }

    #[test]
    #[cfg(feature = "json")]
    fn json_roundtrip_exact() {
        for b in [Budget::B256, Budget::K1, Budget::K4] {
            let p = valid_patch(b);
            let text = to_json(&p).unwrap();
            let back = from_json(&text).unwrap();
            assert_eq!(p, back);
        }
    }

    #[test]
    #[cfg(feature = "json")]
    fn json_rejects_invalid() {
        assert!(from_json("{}").is_err());
        assert!(from_json("not json").is_err());
        let p = valid_patch(Budget::B256);
        let text = to_json(&p).unwrap();
        let extra = text.replacen("{", "{\"extra\":1,", 1);
        assert!(from_json(&extra).is_err());
        let mut bad = p.clone();
        bad.tones[0].freq[0] = f32::NAN;
        assert!(to_json(&bad).is_err());
    }
}
