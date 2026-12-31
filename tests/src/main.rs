//! End-to-end acceptance suite. Run with cargo run --release -p nextsfx-check.
use rustfft::{FftPlanner, num_complex::Complex32};
use std::{
    env, fmt::Write as _, fs, hint::black_box, path::Path, process::Command,
    sync::atomic::AtomicBool, time::Instant,
};
use tinysfx_core::{Budget, SAMPLE_RATE, decode, encode, from_json, synthesize, to_json};
use tinysfx_inverse::{fit, load_wav, loss};

const CASES: [&str; 7] = [
    "metal",
    "glass",
    "button",
    "laser",
    "explosion",
    "wind",
    "magic",
];
const BUDGETS: [Budget; 3] = [Budget::B256, Budget::K1, Budget::K4];
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// A separate measurement, independent of the optimizer's loss weights:
// spectral convergence || |STFT(x)| - |STFT(y)| ||_F / || |STFT(x)| ||_F.
fn convergence(reference: &[f32], rendered: &[f32]) -> f64 {
    const N: usize = 1024;
    let fft = FftPlanner::new().plan_fft_forward(N);
    let mut a = vec![Complex32::default(); N];
    let mut b = a.clone();
    let mut power = 0.0;
    let mut error = 0.0;
    // Center the first frame on sample zero so an immediate attack is measured.
    for center in (0..reference.len()).step_by(N / 4) {
        for j in 0..N {
            let window = (std::f32::consts::PI * j as f32 / N as f32).sin().powi(2);
            let offset = (center + j).wrapping_sub(N / 2);
            a[j] = (reference.get(offset).copied().unwrap_or(0.0) * window).into();
            b[j] = (rendered.get(offset).copied().unwrap_or(0.0) * window).into();
        }
        fft.process(&mut a);
        fft.process(&mut b);
        for (x, y) in a.iter().zip(&b) {
            error += f64::from(x.norm() - y.norm()).powi(2);
            power += f64::from(x.norm_sqr());
        }
    }
    (error / power.max(1e-20)).sqrt()
}

fn save(path: &Path, samples: &[f32]) -> Result<()> {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for &x in samples {
        wav.write_sample((x.clamp(-1., 1.) * 32767.).round() as i16)?;
    }
    wav.finalize()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().collect();
    // Fresh process with only a patch path. A reference WAV is never supplied.
    if args.len() == 4 && args[1] == "--render" {
        let patch = decode(&fs::read(&args[2])?)?;
        return save(args[3].as_ref(), &synthesize(&patch));
    }
    let rounds: usize = match args.get(1) {
        Some(x) => x.to_str().ok_or("invalid iteration count")?.parse()?,
        None => 96,
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let dir = root.join("target/listen");
    fs::create_dir_all(&dir)?;
    let mut table = String::from(
        "sample,budget_bytes,wav_bytes,sfx_bytes,ratio,fit_ms,synth_ms,initial,best,spectral_convergence,iterations\n",
    );
    let mut improved = 0;
    for case in CASES {
        let original = root.join(format!("samples/{case}.wav"));
        let size = fs::metadata(&original)?.len();
        let x = load_wav(&original)?;
        save(&dir.join(format!("{case}.wav")), &x)?;
        for budget in BUDGETS {
            let limit = budget.bytes();
            let stem = format!("{case}-{limit}");
            let mut history = vec![];
            let started = Instant::now();
            let fit = fit(&x, budget, rounds, &AtomicBool::new(false), |p| {
                assert!(p.loss.is_finite() && p.loss >= 0.);
                assert!(p.loss <= history.last().copied().unwrap_or(f32::INFINITY));
                history.push(p.loss);
            })?;
            let ms = started.elapsed().as_secs_f64() * 1000.;
            assert_eq!(fit.iteration, rounds);
            assert_eq!(fit.loss, *history.last().unwrap());
            let bytes = encode(&fit.patch)?;
            let n = bytes.len();
            assert!(n <= limit);
            let path = dir.join(format!("{stem}.sfx"));
            fs::write(&path, &bytes)?;
            let patch = decode(&fs::read(&path)?)?;
            assert_eq!(patch.budget, budget);
            assert_eq!(bytes, encode(&patch)?);
            let json = to_json(&patch)?;
            fs::write(dir.join(format!("{stem}.json")), &json)?;
            assert_eq!(encode(&from_json(&json)?)?, bytes);
            let y = synthesize(&patch);
            assert_eq!(x.len(), y.len());
            assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
            assert!(y.iter().any(|v| v.abs() > 0.001));
            assert!(
                (loss(&x, &y) - fit.loss).abs() < 1e-5,
                "reported error != saved sound"
            );
            let mut times = [0.; 11];
            for elapsed in &mut times {
                let t = Instant::now();
                let repeat = black_box(synthesize(black_box(&patch)));
                *elapsed = t.elapsed().as_secs_f64() * 1000.;
                assert_eq!(y, repeat);
            }
            times.sort_by(f64::total_cmp);
            let output = dir.join(format!("{stem}.wav"));
            let status = Command::new(env::current_exe()?)
                .arg("--render")
                .arg(&path)
                .arg(&output)
                .current_dir(&dir)
                .status()?;
            assert!(status.success());
            let again = load_wav(&output)?;
            assert_eq!(again.len(), y.len());
            assert!(again.iter().zip(&y).all(|(a, b)| (a - b).abs() < 0.00007));
            let sc = convergence(&x, &y);
            let ratio = size as f64 / n as f64;
            let (initial, best) = (history[0], fit.loss);
            improved += usize::from(initial > best);
            let row = format!(
                "{case},{limit},{size},{n},{ratio:.2},{ms:.2},{:.4},{initial:.6},{best:.6},{sc:.5},{rounds}",
                times[5]
            );
            println!("{row}");
            writeln!(table, "{row}")?;
        }
    }
    fs::write(dir.join("results.csv"), &table)?;
    fs::write(
        dir.join("index.html"),
        include_str!("../listen.html").replace("@@DATA@@", table.trim()),
    )?;
    println!(
        "{improved}/21 improved. Open {}",
        dir.join("index.html").display()
    );
    Ok(())
}
