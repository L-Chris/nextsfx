//! 真实样本质量诊断（手动运行）：
//! `cargo run -p tinysfx-inverse --release --example diag -- samples/*.wav`
//! 对每个 WAV 在三档预算下拟合，报告 loss、谱收敛 SC、谱质心与层数。

use std::sync::atomic::AtomicBool;
use tinysfx_core::{Budget, synthesize};
use tinysfx_inverse::{fit, load_wav, spectrum};

fn mags(spec: &[f32]) -> Vec<f32> {
    spec.iter().map(|db| 10f32.powf(db / 20.0)).collect()
}

fn sc(a: &[f32], b: &[f32]) -> f32 {
    let mut num = 0f64;
    let mut den = 0f64;
    for (x, y) in a.iter().zip(b) {
        let d = (*x - *y) as f64;
        num += d * d;
        den += (*y as f64) * (*y as f64);
    }
    (num / (den + 1e-12)).sqrt() as f32
}

fn centroid(m: &[f32], sr: f32, n: usize) -> f32 {
    let mut num = 0f64;
    let mut den = 0f64;
    for (k, &v) in m.iter().enumerate() {
        let f = k as f32 * sr / n as f32;
        num += f as f64 * v as f64;
        den += v as f64;
    }
    (num / den.max(1e-12)) as f32
}

fn main() {
    let sr = tinysfx_core::SAMPLE_RATE as f32;
    let args: Vec<String> = std::env::args().skip(1).collect();
    for path in &args {
        let x = load_wav(std::path::Path::new(path)).unwrap();
        let mr = mags(&spectrum(&x));
        let cr = centroid(&mr, sr, 2048);
        println!("\n== {path}  ({} samples, centroid {cr:.0} Hz) ==", x.len());
        for budget in [Budget::B256, Budget::K1, Budget::K4] {
            let r = fit(&x, budget, 96, &AtomicBool::new(false), |_| {}).unwrap();
            let y = synthesize(&r.patch);
            let mc = mags(&spectrum(&y));
            let cc = centroid(&mc, sr, 2048);
            println!(
                "  {budget:?}: loss {:.3}  average-spectrum SC {:.3}  centroid {cc:.0} Hz  tones {} noises {}",
                r.loss,
                sc(&mc, &mr),
                r.patch.tones.len(),
                r.patch.noises.len()
            );
        }
    }
}
