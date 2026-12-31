//! 紧凑小端 `.sfx` 二进制格式（v1，magic `SFX1`）。
//!
//! 布局与量化规则详见 crate 根目录 `FORMAT.md`。要点：
//! - 变长编码，总长严守 `budget.bytes()` 上限，无填充、无 PCM。
//! - 频率/中心/带宽按对数量化（音准友好），幅度/衰减/相位线性量化。
//! - 所有量化中间计算用 f64，保证 24 bit 频率 decode→encode 幂等。
//! - 解码要求长度精确等于规范长度、码字不超范围，拒绝一切非规范输入。

use crate::budget::Budget;
use crate::patch::{BW_MAX, BW_MIN, DECAY_MAX, FREQ_MAX, FREQ_MIN, Noise, Patch, Tone, validate};
use crate::{MAX_SAMPLES, MIN_SAMPLES};

const MAGIC: &[u8; 4] = b"SFX1";
const HEADER_LEN: usize = 15;

fn max_code(bits: u32) -> u32 {
    (1u32 << bits) - 1
}

/// 对数量化：`code = round(ln(x/lo) / ln(hi/lo) * max)`（f64 中间计算）。
fn quant_log(x: f32, lo: f32, hi: f32, bits: u32) -> u32 {
    let ratio = (hi as f64 / lo as f64).ln();
    let t = ((x as f64 / lo as f64).ln() / ratio).clamp(0.0, 1.0);
    (t * max_code(bits) as f64).round() as u32
}

/// 对数反量化：`x = lo * (hi/lo)^(code/max)`（f64 中间计算）。
fn dequant_log(code: u32, lo: f32, hi: f32, bits: u32) -> f32 {
    let t = code as f64 / max_code(bits) as f64;
    (lo as f64 * (hi as f64 / lo as f64).powf(t)) as f32
}

/// 线性量化：`code = round(x/hi * max)`。
fn quant_lin(x: f32, hi: f32, bits: u32) -> u32 {
    let t = (x as f64 / hi as f64).clamp(0.0, 1.0);
    (t * max_code(bits) as f64).round() as u32
}

/// 线性反量化：`x = code/max * hi`。
fn dequant_lin(code: u32, hi: f32, bits: u32) -> f32 {
    (code as f64 / max_code(bits) as f64 * hi as f64) as f32
}

/// 噪声中心：码字 0 保留为白噪声，其余码字对数映射 20..=11900 Hz。
fn quant_center(center: f32, bits: u32) -> u32 {
    if center == 0.0 {
        return 0;
    }
    let span = (max_code(bits) - 1) as f64;
    let ratio = (FREQ_MAX as f64 / FREQ_MIN as f64).ln();
    let t = ((center as f64 / FREQ_MIN as f64).ln() / ratio).clamp(0.0, 1.0);
    1 + (t * span).round() as u32
}

fn dequant_center(code: u32, bits: u32) -> f32 {
    if code == 0 {
        return 0.0;
    }
    let span = (max_code(bits) - 1) as f64;
    let t = (code - 1) as f64 / span;
    (FREQ_MIN as f64 * (FREQ_MAX as f64 / FREQ_MIN as f64).powf(t)) as f32
}

fn put_uint(buf: &mut Vec<u8>, value: u32, bytes: usize) {
    for i in 0..bytes {
        buf.push((value >> (8 * i)) as u8);
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    fn uint(&mut self, bytes: usize) -> Result<u32, String> {
        if self.pos + bytes > self.data.len() {
            return Err("truncated .sfx data".into());
        }
        let mut v = 0u32;
        for i in 0..bytes {
            v |= (self.data[self.pos + i] as u32) << (8 * i);
        }
        self.pos += bytes;
        Ok(v)
    }

    /// 读取码字并拒绝超出量化范围的非规范值。
    fn code(&mut self, bytes: usize, bits: u32) -> Result<u32, String> {
        let v = self.uint(bytes)?;
        if v > max_code(bits) {
            return Err(format!("non-canonical code {v} for {bits}-bit field"));
        }
        Ok(v)
    }
}

/// 满配时的规范文件长度（也是解码要求的精确长度）。
fn expected_len(budget: Budget, tones: usize, noises: usize) -> usize {
    let (_, _, p) = budget.limits();
    let (fb, ab) = (budget.freq_bytes(), budget.amp_bytes());
    let tone_len = p * fb + p * ab + 2 * ab;
    let noise_len = 2 * fb + ab + p * ab;
    HEADER_LEN + tones * tone_len + noises * noise_len
}

/// 将 patch 编码为紧凑小端 `.sfx` 字节串。
///
/// 先严格校验；参数被量化到该档位的网格上。返回长度 `<= budget.bytes()`。
/// 编码是幂等的：`encode(decode(encode(p))) == encode(p)`。
pub fn encode(patch: &Patch) -> Result<Vec<u8>, String> {
    validate(patch)?;
    let b = patch.budget;
    let (fb, ab) = (b.freq_bytes(), b.amp_bytes());
    let (fbits, abits) = (b.freq_bits(), b.amp_bits());

    let mut buf = Vec::with_capacity(expected_len(b, patch.tones.len(), patch.noises.len()));
    buf.extend_from_slice(MAGIC);
    buf.push(b.to_byte());
    buf.extend_from_slice(&patch.seed.to_le_bytes());
    buf.extend_from_slice(&patch.samples.to_le_bytes());
    buf.push(patch.tones.len() as u8);
    buf.push(patch.noises.len() as u8);

    for tone in &patch.tones {
        for &f in &tone.freq {
            put_uint(&mut buf, quant_log(f, FREQ_MIN, FREQ_MAX, fbits), fb);
        }
        for &a in &tone.amp {
            put_uint(&mut buf, quant_lin(a, 1.0, abits), ab);
        }
        put_uint(&mut buf, quant_lin(tone.decay, DECAY_MAX, abits), ab);
        put_uint(
            &mut buf,
            quant_lin(tone.phase, std::f32::consts::TAU, abits),
            ab,
        );
    }
    for noise in &patch.noises {
        put_uint(&mut buf, quant_center(noise.center, fbits), fb);
        put_uint(
            &mut buf,
            quant_log(noise.bandwidth, BW_MIN, BW_MAX, fbits),
            fb,
        );
        put_uint(&mut buf, quant_lin(noise.decay, DECAY_MAX, abits), ab);
        for &a in &noise.amp {
            put_uint(&mut buf, quant_lin(a, 1.0, abits), ab);
        }
    }

    debug_assert_eq!(
        buf.len(),
        expected_len(b, patch.tones.len(), patch.noises.len())
    );
    if buf.len() > b.bytes() {
        return Err(format!(
            "encoded size {} exceeds budget cap {}",
            buf.len(),
            b.bytes()
        ));
    }
    Ok(buf)
}

/// 解码 `.sfx` 字节串为 patch（已量化到网格上的规范参数）。
///
/// 严格拒绝：错误 magic、未知档位、超限额层数、非法时长、长度不精确
/// （截断/拖尾/填充）、非规范码字。任何输入都不会 panic。
pub fn decode(data: &[u8]) -> Result<Patch, String> {
    if data.len() < HEADER_LEN {
        return Err(format!(
            "too short: {} bytes, need at least {HEADER_LEN}",
            data.len()
        ));
    }
    if &data[0..4] != MAGIC {
        return Err("bad magic (expected SFX1)".into());
    }
    let budget = Budget::from_byte(data[4]).ok_or("unknown budget byte")?;
    let seed = u32::from_le_bytes([data[5], data[6], data[7], data[8]]);
    let samples = u32::from_le_bytes([data[9], data[10], data[11], data[12]]);
    if !(MIN_SAMPLES..=MAX_SAMPLES).contains(&samples) {
        return Err(format!(
            "samples {samples} out of range [{MIN_SAMPLES}, {MAX_SAMPLES}]"
        ));
    }
    let (max_tones, max_noises, p) = budget.limits();
    let tone_count = data[13] as usize;
    let noise_count = data[14] as usize;
    if tone_count > max_tones {
        return Err(format!("tone count {tone_count} exceeds limit {max_tones}"));
    }
    if noise_count > max_noises {
        return Err(format!(
            "noise count {noise_count} exceeds limit {max_noises}"
        ));
    }
    let want = expected_len(budget, tone_count, noise_count);
    if data.len() != want {
        return Err(format!(
            "length {} != canonical length {want} (no padding or trailing bytes allowed)",
            data.len()
        ));
    }
    if want > budget.bytes() {
        return Err("canonical length exceeds budget cap".into());
    }

    let (fb, ab) = (budget.freq_bytes(), budget.amp_bytes());
    let (fbits, abits) = (budget.freq_bits(), budget.amp_bits());
    let mut r = Reader::new(data);
    r.pos = HEADER_LEN;

    let mut tones = Vec::with_capacity(tone_count);
    for _ in 0..tone_count {
        let mut freq = Vec::with_capacity(p);
        for _ in 0..p {
            freq.push(dequant_log(r.code(fb, fbits)?, FREQ_MIN, FREQ_MAX, fbits));
        }
        let mut amp = Vec::with_capacity(p);
        for _ in 0..p {
            amp.push(dequant_lin(r.code(ab, abits)?, 1.0, abits));
        }
        let decay = dequant_lin(r.code(ab, abits)?, DECAY_MAX, abits);
        let phase = dequant_lin(r.code(ab, abits)?, std::f32::consts::TAU, abits);
        tones.push(Tone {
            freq,
            amp,
            decay,
            phase,
        });
    }
    let mut noises = Vec::with_capacity(noise_count);
    for _ in 0..noise_count {
        let center = dequant_center(r.code(fb, fbits)?, fbits);
        let bandwidth = dequant_log(r.code(fb, fbits)?, BW_MIN, BW_MAX, fbits);
        let decay = dequant_lin(r.code(ab, abits)?, DECAY_MAX, abits);
        let mut amp = Vec::with_capacity(p);
        for _ in 0..p {
            amp.push(dequant_lin(r.code(ab, abits)?, 1.0, abits));
        }
        noises.push(Noise {
            center,
            bandwidth,
            amp,
            decay,
        });
    }

    let patch = Patch {
        budget,
        seed,
        samples,
        tones,
        noises,
    };
    validate(&patch)?;
    Ok(patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 对数量化往返：反量化值重新量化必须回到原码字（f32 存储后）。
    fn log_roundtrip(lo: f32, hi: f32, bits: u32, stride: u32) {
        let max = max_code(bits);
        let mut code = 0u32;
        loop {
            let x = dequant_log(code, lo, hi, bits);
            assert!(x.is_finite() && x >= lo && x <= hi, "code {code} -> {x}");
            assert_eq!(quant_log(x, lo, hi, bits), code, "bits={bits} code={code}");
            if code == max {
                break;
            }
            code = (code + stride).min(max);
        }
    }

    #[test]
    fn log_quant_idempotent_all_tiers() {
        // 16 bit 全量；20/24 bit 抽样（含端点），f64 中间计算保证余量。
        log_roundtrip(FREQ_MIN, FREQ_MAX, 16, 1);
        log_roundtrip(FREQ_MIN, FREQ_MAX, 20, 251);
        log_roundtrip(FREQ_MIN, FREQ_MAX, 24, 4099);
        log_roundtrip(BW_MIN, BW_MAX, 16, 1);
        log_roundtrip(BW_MIN, BW_MAX, 20, 251);
        log_roundtrip(BW_MIN, BW_MAX, 24, 4099);
    }

    #[test]
    fn center_quant_idempotent() {
        for bits in [16u32, 20, 24] {
            let max = max_code(bits);
            assert_eq!(dequant_center(0, bits), 0.0);
            assert_eq!(quant_center(0.0, bits), 0);
            let mut code = 1u32;
            loop {
                let x = dequant_center(code, bits);
                assert!((FREQ_MIN..=FREQ_MAX).contains(&x));
                assert_eq!(quant_center(x, bits), code, "bits={bits} code={code}");
                if code == max {
                    break;
                }
                code = (code + 4099).min(max);
            }
        }
    }

    #[test]
    fn lin_quant_idempotent() {
        for bits in [8u32, 12, 16] {
            let max = max_code(bits);
            for code in 0..=max {
                for hi in [1.0f32, DECAY_MAX, std::f32::consts::TAU] {
                    let x = dequant_lin(code, hi, bits);
                    assert_eq!(quant_lin(x, hi, bits), code, "bits={bits} code={code}");
                }
            }
        }
    }

    #[test]
    fn worst_case_sizes_fit() {
        // 满配最坏长度：243 / 991 / 4079，均严守上限。
        for (b, want) in [
            (Budget::B256, 243usize),
            (Budget::K1, 991),
            (Budget::K4, 4079),
        ] {
            let (t, n, _) = b.limits();
            assert_eq!(expected_len(b, t, n), want);
            assert!(want <= b.bytes());
        }
    }

    #[test]
    fn frequency_precision_cents() {
        // 16 bit 最坏相对误差 ln(595)/(2*65535) ≈ 4.87e-5 → 约 0.084 音分。
        let rel = (FREQ_MAX as f64 / FREQ_MIN as f64).ln() / (2.0 * 65535.0);
        let cents = 1200.0 * (1.0 + rel).log2();
        assert!(cents < 0.1, "cents={cents}");
    }
}
