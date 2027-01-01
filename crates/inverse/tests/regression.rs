//! 定量回归测试：简单提示音 / 金属 / 扫频 / 噪声的可辨认性、确定性、进度不变量与 WAV 导入契约。
//! 建议以 `cargo test -p tinysfx-inverse --release` 运行（DSP 较重）。

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use tinysfx_core::{Budget, Noise, Patch, SAMPLE_RATE, Tone, synthesize};
use tinysfx_inverse::{fit, load_wav, loss, spectrum};

const SR: f32 = SAMPLE_RATE as f32;

fn tone(freq: f32, amp: f32, decay: f32, phase: f32, p: usize) -> Tone {
    Tone {
        times: vec![],
        freq: vec![freq; p],
        amp: vec![amp; p],
        decay,
        phase,
    }
}

fn peak_near(spec: &[f32], target: f32, tol: f32) -> f32 {
    let lo = (((target - tol) * 2048.0 / SR).round() as usize).max(1);
    let hi = (((target + tol) * 2048.0 / SR).round() as usize).min(spec.len() - 2);
    let mut best = lo;
    for k in lo..=hi {
        if spec[k] > spec[best] {
            best = k;
        }
    }
    best as f32 * SR / 2048.0
}

#[test]
fn beep_recognizable() {
    let p = Budget::B256.limits().2;
    let patch = Patch {
        transients: vec![],
        budget: Budget::B256,
        seed: 42,
        samples: 9600,
        tones: vec![tone(880.0, 0.7, 6.0, 0.3, p)],
        noises: vec![],
    };
    let x = synthesize(&patch);
    let cancel = AtomicBool::new(false);
    let r = fit(&x, Budget::B256, 80, &cancel, |_| {}).unwrap();
    assert!(r.loss < 0.35, "beep loss {}", r.loss);
    let spec = spectrum(&synthesize(&r.patch));
    let f = peak_near(&spec, 880.0, 60.0);
    assert!((f - 880.0).abs() < 25.0, "beep peak {f}");
}

#[test]
fn metallic_partials_preserved() {
    let p = Budget::K1.limits().2;
    let patch = Patch {
        transients: vec![],
        budget: Budget::K1,
        seed: 42,
        samples: 12000,
        tones: vec![
            tone(523.25, 0.5, 12.0, 0.1, p),
            tone(1234.7, 0.35, 8.0, 0.5, p),
            tone(2789.3, 0.25, 20.0, 0.9, p),
        ],
        noises: vec![],
    };
    let x = synthesize(&patch);
    let cancel = AtomicBool::new(false);
    let r = fit(&x, Budget::K1, 96, &cancel, |_| {}).unwrap();
    assert!(r.loss < 0.9, "metal loss {}", r.loss);
    let spec = spectrum(&synthesize(&r.patch));
    for target in [523.25, 1234.7, 2789.3] {
        let f = peak_near(&spec, target, 80.0);
        assert!((f - target).abs() < 50.0, "partial {target} -> {f}");
    }
    // 不应退化为纯噪声（须保留正弦层）。
    assert!(!r.patch.tones.is_empty(), "metal became pure noise");
}

#[test]
fn sweep_direction_preserved() {
    let n = 8400;
    let dur = n as f32 / SR;
    let mut phase = 0.0f64;
    let mut x = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / SR;
        let f = 300.0 * (3200.0f32 / 300.0).powf(t / dur);
        x.push(0.7 * phase.sin() as f32);
        phase += TAU as f64 * f as f64 / SR as f64;
    }
    let cancel = AtomicBool::new(false);
    let init = fit(&x, Budget::K1, 0, &cancel, |_| {}).unwrap();
    let r = fit(&x, Budget::K1, 48, &cancel, |_| {}).unwrap();
    assert!(
        r.loss < init.loss - 1e-4,
        "sweep no improvement {} -> {}",
        init.loss,
        r.loss
    );
    assert!(r.loss < 1.0, "sweep loss {}", r.loss);
    assert!(!r.patch.tones.is_empty());
    let t = &r.patch.tones[0];
    assert!(t.freq[0] < 700.0, "sweep start {}", t.freq[0]);
    assert!(
        *t.freq.last().unwrap() > 2200.0,
        "sweep end {}",
        t.freq.last().unwrap()
    );
}

#[test]
fn noise_band_preserved() {
    let p = Budget::K1.limits().2;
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
    assert!(r.loss <= init.loss + 1e-6);
    assert!(r.loss < 2.6, "noise loss {}", r.loss);
    let spec = spectrum(&synthesize(&r.patch));
    let f = peak_near(&spec, 1800.0, 900.0);
    assert!((900.0..2900.0).contains(&f), "noise band peak {f}");
}

#[test]
fn deterministic_across_runs() {
    let p = Budget::K1.limits().2;
    let patch = Patch {
        transients: vec![],
        budget: Budget::K1,
        seed: 3,
        samples: 9600,
        tones: vec![tone(660.0, 0.6, 8.0, 0.2, p)],
        noises: vec![Noise {
            texture: None,
            times: vec![],
            center: 0.0,
            bandwidth: 1000.0,
            amp: vec![0.2; p],
            decay: 2.0,
        }],
    };
    let x = synthesize(&patch);
    let cancel = AtomicBool::new(false);
    let a = fit(&x, Budget::K1, 40, &cancel, |_| {}).unwrap();
    let b = fit(&x, Budget::K1, 40, &cancel, |_| {}).unwrap();
    assert_eq!(
        tinysfx_core::encode(&a.patch).unwrap(),
        tinysfx_core::encode(&b.patch).unwrap()
    );
    assert_eq!(a.loss, b.loss);
}

#[test]
fn progress_always_best_quantized() {
    let p = Budget::B256.limits().2;
    let patch = Patch {
        transients: vec![],
        budget: Budget::B256,
        seed: 1,
        samples: 9600,
        tones: vec![tone(740.0, 0.6, 5.0, 0.0, p)],
        noises: vec![],
    };
    let x = synthesize(&patch);
    let cancel = AtomicBool::new(false);
    let mut prev = f32::INFINITY;
    let mut last_iter = 0;
    let r = fit(&x, Budget::B256, 30, &cancel, |pr| {
        assert!(pr.loss <= prev + 1e-6, "loss rose {} -> {}", prev, pr.loss);
        prev = pr.loss;
        assert!(pr.iteration >= last_iter);
        last_iter = pr.iteration;
        let bytes = tinysfx_core::encode(&pr.patch).unwrap();
        let back = tinysfx_core::decode(&bytes).unwrap();
        assert_eq!(tinysfx_core::encode(&back).unwrap(), bytes, "not quantized");
        let recomputed = loss(&x, &synthesize(&pr.patch));
        assert!(
            (recomputed - pr.loss).abs() < 1e-4,
            "reported loss mismatch"
        );
    })
    .unwrap();
    assert_eq!(r.iteration, 30);
}

#[test]
fn cancel_immediate() {
    let p = Budget::B256.limits().2;
    let patch = Patch {
        transients: vec![],
        budget: Budget::B256,
        seed: 1,
        samples: 9600,
        tones: vec![tone(880.0, 0.7, 6.0, 0.0, p)],
        noises: vec![],
    };
    let x = synthesize(&patch);
    let cancel = AtomicBool::new(false);
    let r = fit(&x, Budget::B256, 100000, &cancel, |pr| {
        if pr.iteration >= 3 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert!(r.iteration <= 4, "cancel slow: {}", r.iteration);
}

// ---- WAV 导入契约（与 tests/tests/import.rs 等价，独立覆盖）----

fn write_wav(name: &str, frames: usize, hz: f32, bits: u16, stereo: bool) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("nextsfx-inv-{}-{name}.wav", std::process::id()));
    let spec = hound::WavSpec {
        channels: if stereo { 2 } else { 1 },
        sample_rate: 48000,
        bits_per_sample: bits,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    let scale = (1u64 << (bits - 1)) as f32;
    for i in 0..frames {
        let v = (TAU * hz * (i as f32 / 48000.0)).sin() * 0.834 * scale;
        w.write_sample(v as i32).unwrap();
        if stereo {
            w.write_sample(0_i32).unwrap();
        }
    }
    w.finalize().unwrap();
    path
}

#[test]
fn wav_duration_limits_and_downmix() {
    let short = write_wav("short", 4799, 400.0, 24, true);
    assert!(load_wav(&short).is_err());
    std::fs::remove_file(short).unwrap();
    let long = write_wav("long", 240001, 400.0, 24, true);
    assert!(load_wav(&long).is_err());
    std::fs::remove_file(long).unwrap();
    let max = write_wav("max", 240000, 400.0, 24, true);
    assert_eq!(load_wav(&max).unwrap().len(), 120000);
    std::fs::remove_file(max).unwrap();
    let min = write_wav("min", 4800, 400.0, 24, true);
    let x = load_wav(&min).unwrap();
    assert_eq!(x.len(), 2400);
    let peak = x.iter().copied().fold(0f32, f32::max);
    assert!((0.39..0.45).contains(&peak), "downmix peak {peak}");
    std::fs::remove_file(min).unwrap();
}

#[test]
fn wav_bit_depths_and_rates() {
    for bits in [8u16, 16, 24, 32] {
        let path = write_wav(&format!("b{bits}"), 4800, 1000.0, bits, false);
        let x = load_wav(&path).unwrap();
        assert_eq!(x.len(), 2400);
        let spec = spectrum(&x);
        let f = peak_near(&spec, 1000.0, 60.0);
        assert!((f - 1000.0).abs() < 30.0, "bits {bits} peak {f}");
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn wav_alias_suppressed() {
    let path = write_wav("alias", 12000, 18000.0, 24, true);
    let x = load_wav(&path).unwrap();
    let y = &x[100..x.len() - 100];
    let rms = (y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32).sqrt();
    assert!(rms < 0.01, "18kHz alias RMS {rms}");
    std::fs::remove_file(path).unwrap();
}
