//! tinysfx-core 公共 API 集成测试：格式幂等、音准、合成语义与健壮性。

use std::f32::consts::TAU;
use tinysfx_core::{
    Budget, MAX_SAMPLES, MIN_SAMPLES, Noise, Patch, SAMPLE_RATE, Tone, decode, encode, synthesize,
    validate,
};
#[cfg(feature = "json")]
use tinysfx_core::{from_json, to_json};

// ---------- 测试工具 ----------

/// 确定性 LCG，用于生成"随机"但可复现的合法参数。
struct Rng(u32);

impl Rng {
    fn next_u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16_777_216.0
    }
    fn log_freq(&mut self) -> f32 {
        20.0 * (11900.0f32 / 20.0).powf(self.unit())
    }
}

fn random_patch(budget: Budget, rng: &mut Rng) -> Patch {
    let (mt, mn, p) = budget.limits();
    let tones = (0..rng.next_u32() as usize % (mt + 1))
        .map(|_| Tone {
            times: vec![],
            freq: (0..p).map(|_| rng.log_freq()).collect(),
            amp: (0..p).map(|_| rng.unit()).collect(),
            decay: rng.unit() * 100.0,
            phase: rng.unit() * TAU,
        })
        .collect();
    let noises = (0..rng.next_u32() as usize % (mn + 1))
        .map(|_| Noise {
            texture: None,
            times: vec![],
            center: if rng.unit() < 0.2 {
                0.0
            } else {
                rng.log_freq()
            },
            bandwidth: 20.0 * (12000.0f32 / 20.0).powf(rng.unit()),
            amp: (0..p).map(|_| rng.unit()).collect(),
            decay: rng.unit() * 100.0,
        })
        .collect();
    Patch {
        transients: vec![],
        budget,
        seed: rng.next_u32(),
        samples: MIN_SAMPLES + rng.next_u32() % (MAX_SAMPLES - MIN_SAMPLES + 1),
        tones,
        noises,
    }
}

fn const_tone(freq: f32, amp: f32, decay: f32, phase: f32, p: usize) -> Tone {
    Tone {
        times: vec![],
        freq: vec![freq; p],
        amp: vec![amp; p],
        decay,
        phase,
    }
}

fn tone_patch(budget: Budget, tone: Tone, samples: u32) -> Patch {
    Patch {
        transients: vec![],
        budget,
        seed: 1,
        samples,
        tones: vec![tone],
        noises: vec![],
    }
}

fn rms(x: &[f32]) -> f64 {
    let s: f64 = x.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (s / x.len() as f64).sqrt()
}

/// 正向过零（线性插值）测纯音频率。
fn measure_freq(x: &[f32]) -> f64 {
    let mut first = f64::NAN;
    let mut last = f64::NAN;
    let mut count = 0usize;
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            let frac = -(x[i - 1] as f64) / (x[i] as f64 - x[i - 1] as f64);
            let pos = (i - 1) as f64 + frac;
            if count == 0 {
                first = pos;
            }
            last = pos;
            count += 1;
        }
    }
    assert!(count >= 2, "not enough zero crossings");
    (count - 1) as f64 / (last - first) * SAMPLE_RATE as f64
}

/// Goertzel 单频功率。
fn goertzel(x: &[f32], freq: f64) -> f64 {
    let coeff = 2.0 * (std::f64::consts::TAU * freq / SAMPLE_RATE as f64).cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &v in x {
        let s0 = v as f64 + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    s1 * s1 + s2 * s2 - coeff * s1 * s2
}

fn cents_error(actual: f64, target: f64) -> f64 {
    1200.0 * (actual / target).log2().abs()
}

const ALL: [Budget; 3] = [Budget::B256, Budget::K1, Budget::K4];

// ---------- 格式：幂等 / 容量 / 精度 ----------

#[test]
fn encode_decode_idempotent_random_patches() {
    let mut rng = Rng(0xC0FFEE);
    for budget in ALL {
        for _ in 0..40 {
            let p = random_patch(budget, &mut rng);
            let bytes = encode(&p).unwrap();
            assert!(bytes.len() <= budget.bytes());
            let q = decode(&bytes).unwrap();
            assert!(validate(&q).is_ok());
            // 编解码幂等：量化后的 patch 再编码必须逐字节一致。
            assert_eq!(encode(&q).unwrap(), bytes);
            // 二次往返参数完全一致。
            assert_eq!(decode(&encode(&q).unwrap()).unwrap(), q);
            // JSON 往返对量化后的 f32 精确无损。
            #[cfg(feature = "json")]
            assert_eq!(from_json(&to_json(&q).unwrap()).unwrap(), q);
        }
    }
}

#[test]
fn max_capacity_fits_budget() {
    let mut rng = Rng(7);
    let expected = [
        (Budget::B256, 252usize),
        (Budget::K1, 1008),
        (Budget::K4, 4016),
    ];
    for (budget, want) in expected {
        let (mt, mn, p) = budget.limits();
        let patch = Patch {
            transients: vec![],
            budget,
            seed: 9,
            samples: MAX_SAMPLES,
            tones: (0..mt)
                .map(|_| Tone {
                    times: vec![],
                    freq: (0..p).map(|_| rng.log_freq()).collect(),
                    amp: (0..p).map(|_| rng.unit()).collect(),
                    decay: 3.0,
                    phase: 1.0,
                })
                .collect(),
            noises: (0..mn)
                .map(|_| Noise {
                    texture: None,
                    times: vec![],
                    center: rng.log_freq(),
                    bandwidth: 500.0,
                    amp: (0..p).map(|_| rng.unit()).collect(),
                    decay: 1.0,
                })
                .collect(),
        };
        let bytes = encode(&patch).unwrap();
        assert_eq!(bytes.len(), want);
        assert!(bytes.len() <= budget.bytes());
        assert_eq!(encode(&decode(&bytes).unwrap()).unwrap(), bytes);
    }
}

#[test]
fn quantization_error_within_bounds() {
    let mut rng = Rng(99);
    for budget in ALL {
        let fbits = match budget {
            Budget::B256 => 16u32,
            Budget::K1 => 20,
            Budget::K4 => 24,
        };
        let abits = match budget {
            Budget::B256 => 8u32,
            Budget::K1 => 12,
            Budget::K4 => 16,
        };
        let max_rel = (11900.0f64 / 20.0).ln() / (2.0 * ((1u64 << fbits) - 1) as f64);
        let max_amp = 1.0 / (2.0 * ((1u64 << abits) - 1) as f64);
        for _ in 0..20 {
            let p = random_patch(budget, &mut rng);
            let q = decode(&encode(&p).unwrap()).unwrap();
            for (t, tq) in p.tones.iter().zip(&q.tones) {
                for (&f, &fq) in t.freq.iter().zip(&tq.freq) {
                    let rel = ((fq as f64 / f as f64) - 1.0).abs();
                    assert!(rel <= max_rel * 1.01 + 1e-7, "freq {f} -> {fq}");
                }
                for (&a, &aq) in t.amp.iter().zip(&tq.amp) {
                    assert!((aq - a).abs() <= max_amp as f32 + 1e-7);
                }
            }
        }
    }
}

#[test]
fn decode_rejects_malformed() {
    let p = tone_patch(Budget::K1, const_tone(440.0, 0.5, 0.0, 0.0, 19), 24000);
    let bytes = encode(&p).unwrap();

    // 所有真前缀都拒绝。
    for cut in 0..bytes.len() {
        assert!(decode(&bytes[..cut]).is_err(), "cut={cut}");
    }
    // 拖尾字节拒绝（无填充）。
    let mut tail = bytes.clone();
    tail.push(0);
    assert!(decode(&tail).is_err());
    // 坏 magic。
    let mut bad = bytes.clone();
    bad[0] = b'X';
    assert!(decode(&bad).is_err());
    // 未知档位。
    let mut bad = bytes.clone();
    bad[4] = 3;
    assert!(decode(&bad).is_err());
    // 层数超限。
    let mut bad = bytes.clone();
    bad[13] = 9;
    assert!(decode(&bad).is_err());
    let mut bad = bytes.clone();
    bad[14] = 5;
    assert!(decode(&bad).is_err());
    // 非法时长。
    let mut bad = bytes.clone();
    bad[9..13].copy_from_slice(&2399u32.to_le_bytes());
    assert!(decode(&bad).is_err());
    let mut bad = bytes.clone();
    bad[9..13].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode(&bad).is_err());
    // 非规范码字：K1 频率 20 bit 存 3 字节，0xFFFFFF 超范围。
    let mut bad = bytes.clone();
    bad[17..20].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
    assert!(decode(&bad).is_err());
    // 非规范码字：K1 幅度 12 bit 存 2 字节，0xFFFF 超范围。
    let mut bad = bytes.clone();
    let amp_off = 17 + 19 * 3;
    bad[amp_off..amp_off + 2].copy_from_slice(&[0xFF, 0xFF]);
    assert!(decode(&bad).is_err());
}

#[test]
fn decode_fuzz_never_panics() {
    let mut rng = Rng(0xBEEF);
    let base = encode(&random_patch(Budget::K4, &mut rng)).unwrap();
    for _ in 0..2000 {
        let len = rng.next_u32() as usize % 600;
        let data: Vec<u8> = (0..len).map(|_| (rng.next_u32() >> 24) as u8).collect();
        if let Ok(p) = decode(&data) {
            assert!(validate(&p).is_ok());
            assert!(encode(&p).unwrap().len() <= p.budget.bytes());
        }
        // 对合法编码做随机单字节变异。
        let mut mutated = base.clone();
        let idx = rng.next_u32() as usize % mutated.len();
        mutated[idx] ^= 1 << (rng.next_u32() % 8);
        if let Ok(p) = decode(&mutated) {
            assert!(validate(&p).is_ok());
            assert_eq!(encode(&p).unwrap(), mutated);
        }
    }
}

#[test]
fn encode_rejects_invalid_patch() {
    let mut p = tone_patch(Budget::B256, const_tone(440.0, 0.5, 0.0, 0.0, 15), 24000);
    p.tones[0].freq[0] = f32::NAN;
    assert!(encode(&p).is_err());
    p.tones[0].freq[0] = 440.0;
    p.samples = 0;
    assert!(encode(&p).is_err());
}

// ---------- 合成：语义 / 音准 / 频谱 / 限幅 ----------

#[test]
fn synthesize_basic_properties() {
    let mut rng = Rng(5);
    for budget in ALL {
        let p = decode(&encode(&random_patch(budget, &mut rng)).unwrap()).unwrap();
        let a = synthesize(&p);
        assert_eq!(a.len(), p.samples as usize);
        assert!(a.iter().all(|x| x.is_finite() && x.abs() < 1.0));
        // 同构建环境同参数同种子逐位可重复。
        assert_eq!(a, synthesize(&p));
    }
}

#[test]
fn silence_patch_is_zero() {
    let p = Patch {
        transients: vec![],
        budget: Budget::B256,
        seed: 0,
        samples: 2400,
        tones: vec![],
        noises: vec![],
    };
    let out = synthesize(&p);
    assert_eq!(out.len(), 2400);
    assert!(out.iter().all(|&x| x == 0.0));
}

#[test]
fn invalid_patch_synthesizes_empty() {
    let good = tone_patch(Budget::B256, const_tone(440.0, 0.5, 0.0, 0.0, 15), 24000);
    let mut bad = good.clone();
    bad.samples = 0;
    assert!(synthesize(&bad).is_empty());
    bad = good.clone();
    bad.samples = u32::MAX; // 不得触发超大分配
    assert!(synthesize(&bad).is_empty());
    bad = good.clone();
    bad.tones[0].freq[0] = f32::NAN;
    assert!(synthesize(&bad).is_empty());
    bad = good.clone();
    bad.tones[0].amp.pop();
    assert!(synthesize(&bad).is_empty());
    bad = good.clone();
    bad.tones[0].decay = f32::INFINITY;
    assert!(synthesize(&bad).is_empty());
}

#[test]
fn duration_bounds() {
    for samples in [MIN_SAMPLES, MAX_SAMPLES] {
        let p = tone_patch(Budget::B256, const_tone(440.0, 0.5, 0.0, 0.0, 15), samples);
        assert_eq!(synthesize(&p).len(), samples as usize);
    }
}

#[test]
fn pitch_accuracy_common_timbres() {
    // 常见音高经 encode→decode 量化后合成，音准误差须远小于可闻阈。
    for budget in ALL {
        let p = budget.limits().2;
        for target in [100.0f32, 440.0, 1000.0, 8000.0] {
            let patch = tone_patch(budget, const_tone(target, 0.5, 0.0, 0.0, p), 48000);
            let q = decode(&encode(&patch).unwrap()).unwrap();
            let out = synthesize(&q);
            let measured = measure_freq(&out);
            let err = cents_error(measured, target as f64);
            assert!(
                err < 0.5,
                "budget={budget:?} target={target} measured={measured} cents={err}"
            );
        }
    }
}

#[test]
fn phase_at_onset() {
    let budget = Budget::K4;
    let p = budget.limits().2;
    let patch = tone_patch(budget, const_tone(440.0, 0.5, 0.0, 1.234, p), 2400);
    let q = decode(&encode(&patch).unwrap()).unwrap();
    let out = synthesize(&q);
    let expected = q.tones[0].amp[0] * q.tones[0].phase.sin();
    assert!(
        (out[0] - expected).abs() < 1e-6,
        "got {} want {expected}",
        out[0]
    );
}

#[test]
fn white_noise_rms_about_half() {
    let p = Budget::K1.limits().2;
    let patch = Patch {
        transients: vec![],
        budget: Budget::K1,
        seed: 2024,
        samples: 24000,
        tones: vec![],
        noises: vec![Noise {
            texture: None,
            times: vec![],
            center: 0.0,
            bandwidth: 1000.0,
            amp: vec![1.0; p],
            decay: 0.0,
        }],
    };
    let out = synthesize(&patch);
    let r = rms(&out);
    assert!((0.45..0.55).contains(&r), "rms={r}");
}

#[test]
fn bandpass_noise_spectral_concentration() {
    let p = Budget::K1.limits().2;
    let patch = Patch {
        transients: vec![],
        budget: Budget::K1,
        seed: 7,
        samples: 24000,
        tones: vec![],
        noises: vec![Noise {
            texture: None,
            times: vec![],
            center: 1000.0,
            bandwidth: 100.0,
            amp: vec![1.0; p],
            decay: 0.0,
        }],
    };
    let out = synthesize(&patch);
    let in_band = goertzel(&out, 1000.0);
    let out_band = goertzel(&out, 4000.0);
    assert!(in_band > 20.0 * out_band, "in={in_band} out={out_band}");
    // 归一化后整体 RMS 仍约 0.5。
    let r = rms(&out);
    assert!((0.4..0.6).contains(&r), "rms={r}");
}

#[test]
fn noise_seed_changes_output() {
    let p = Budget::B256.limits().2;
    let mut a = Patch {
        transients: vec![],
        budget: Budget::B256,
        seed: 1,
        samples: 4800,
        tones: vec![],
        noises: vec![Noise {
            texture: None,
            times: vec![],
            center: 0.0,
            bandwidth: 1000.0,
            amp: vec![0.5; p],
            decay: 0.0,
        }],
    };
    let out1 = synthesize(&a);
    a.seed = 2;
    let out2 = synthesize(&a);
    assert_ne!(out1, out2);
}

#[test]
fn exponential_decay_envelope() {
    let p = Budget::B256.limits().2;
    let patch = tone_patch(Budget::B256, const_tone(440.0, 0.7, 30.0, 0.0, p), 24000);
    let out = synthesize(&patch);
    let early = rms(&out[..2400]);
    let late = rms(&out[21600..]);
    assert!(late < early * 0.01, "early={early} late={late}");
}

#[test]
fn curve_quadratic_spacing_time_interp() {
    // 幅度沿索引线性 0→1，时间二次分布：t=0.25 处包络 0.5，
    // t=0.75 处约 0.866，窗口 RMS 比应约 0.577。
    let budget = Budget::K1;
    let p = budget.limits().2;
    let amp: Vec<f32> = (0..p).map(|i| i as f32 / (p - 1) as f32).collect();
    let patch = Patch {
        transients: vec![],
        budget,
        seed: 0,
        samples: 24000,
        tones: vec![Tone {
            times: vec![],
            freq: vec![440.0; p],
            amp,
            decay: 0.0,
            phase: 0.0,
        }],
        noises: vec![],
    };
    let out = synthesize(&patch);
    let w = 480; // ±20 ms
    let r1 = rms(&out[6000 - w..6000 + w]);
    let r2 = rms(&out[18000 - w..18000 + w]);
    let ratio = r1 / r2;
    assert!((0.52..0.63).contains(&ratio), "ratio={ratio}");
}

#[test]
fn fast_sweep_tracks_curve() {
    let budget = Budget::K4;
    let p = budget.limits().2;
    let freq: Vec<f32> = (0..p)
        .map(|i| 200.0 + 1800.0 * i as f32 / (p - 1) as f32)
        .collect();
    let patch = Patch {
        transients: vec![],
        budget,
        seed: 0,
        samples: 24000,
        tones: vec![Tone {
            times: vec![],
            freq,
            amp: vec![0.5; p],
            decay: 0.0,
            phase: 0.0,
        }],
        noises: vec![],
    };
    let out = synthesize(&patch);
    let early = measure_freq(&out[..1200]);
    let late = measure_freq(&out[22800..]);
    assert!(late > early * 3.0, "early={early} late={late}");
    assert!(late > 1800.0 && late < 2100.0, "late={late}");
}

#[test]
fn loud_mix_limited_no_clipping() {
    let budget = Budget::K4;
    let (mt, _, p) = budget.limits();
    let patch = Patch {
        transients: vec![],
        budget,
        seed: 0,
        samples: 24000,
        tones: (0..mt)
            .map(|_| const_tone(440.0, 1.0, 0.0, 0.0, p))
            .collect(),
        noises: vec![],
    };
    let out = synthesize(&patch);
    let peak = out.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    assert!(peak < 1.0 && peak > 0.9, "peak={peak}");
    assert!(out.iter().all(|x| x.is_finite()));
}

#[test]
#[cfg(feature = "json")]
fn json_roundtrip_random_patches() {
    let mut rng = Rng(31337);
    for budget in ALL {
        for _ in 0..10 {
            let p = random_patch(budget, &mut rng);
            let text = to_json(&p).unwrap();
            assert_eq!(from_json(&text).unwrap(), p);
        }
    }
}
