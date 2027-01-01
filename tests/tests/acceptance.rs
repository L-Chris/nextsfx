//! Regression checks across crate boundaries, with independent sources.
use std::{
    f32::consts::TAU,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use tinysfx_core::{Budget, SAMPLE_RATE, decode, encode, from_json, synthesize, to_json};
use tinysfx_inverse::{fit, load_wav, loss};
const BUDGETS: [Budget; 3] = [Budget::B256, Budget::K1, Budget::K4];

fn sample(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../samples")
        .join(name);
    load_wav(&path).unwrap()
}

#[test]
fn exported_button_preserves_pitch_level_and_duration() {
    let x = sample("button.wav");
    assert_eq!(x.len(), 6240);
    for budget in BUDGETS {
        let best = fit(&x, budget, 12, &AtomicBool::new(false), |_| {}).unwrap();
        let bytes = encode(&best.patch).unwrap();
        assert!(bytes.len() <= budget.bytes());
        let mut patch = decode(&bytes).unwrap();
        assert_eq!(
            encode(&from_json(&to_json(&patch).unwrap()).unwrap()).unwrap(),
            bytes
        );
        let y = synthesize(&patch);
        assert_eq!(x.len(), y.len());
        let projection = |sig: &[f32], hz: f32| {
            let (mut a, mut b) = (0., 0.);
            for (i, v) in sig.iter().take(2400).enumerate() {
                let (s, c) = (TAU * i as f32 * hz / SAMPLE_RATE as f32).sin_cos();
                a += v * s;
                b += v * c;
            }
            f32::hypot(a, b)
        };
        let reference = projection(&x, 880.);
        let actual = projection(&y, 880.);
        assert!(
            (0.5..1.5).contains(&(actual / reference)),
            "{budget:?} 880Hz level {actual}/{reference}"
        );
        assert!(actual > projection(&y, 440.) * 4.);
        assert!((loss(&x, &y) - best.loss).abs() < 1e-5);
        for tone in &mut patch.tones {
            tone.freq.fill(440.);
        }
        let edited = synthesize(&decode(&encode(&patch).unwrap()).unwrap());
        assert!(projection(&edited, 440.) > projection(&edited, 880.) * 2.);
        assert_ne!(y, edited);
    }
}

#[test]
fn cancellation_keeps_the_best_quantized_result() {
    let x = sample("metal.wav");
    let cancel = AtomicBool::new(false);
    let mut seen = vec![];
    let outcome = fit(&x, Budget::B256, 80, &cancel, |p| {
        seen.push((p.iteration, p.loss, encode(&p.patch).unwrap()));
        if p.iteration >= 3 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert_eq!(seen.first().unwrap().0, 0);
    assert!(seen.windows(2).all(|p| p[1].1 <= p[0].1));
    assert!(outcome.iteration < 80);
    let (_, loss, bytes) = seen.last().unwrap();
    assert_eq!(*loss, outcome.loss);
    assert_eq!(*bytes, encode(&outcome.patch).unwrap());
    for i in 0..bytes.len() {
        assert!(decode(&bytes[..i]).is_err());
    }
    let mut extended = bytes.clone();
    extended.push(0);
    assert!(decode(&extended).is_err());
}

#[test]
fn matching_is_reproducible_and_improves_a_sweep() {
    let x = sample("laser.wav");
    let mut initial = 0.;
    let run = |init: &mut f32| {
        fit(&x, Budget::B256, 48, &AtomicBool::new(false), |p| {
            if p.iteration == 0 {
                *init = p.loss;
            }
        })
        .unwrap()
    };
    let a = run(&mut initial);
    assert!(a.loss < initial, "initial {initial}, final {}", a.loss);
    let b = run(&mut initial);
    assert_eq!(encode(&a.patch).unwrap(), encode(&b.patch).unwrap());
    assert_eq!(synthesize(&a.patch), synthesize(&b.patch));
}

/// Manually assembled v2 file, independent of the writer. Future versions must
/// not silently reinterpret a saved patch after changing the budget table.
#[test]
fn v2_minimal_noise_patch_still_plays() {
    let mut bytes = b"SFX2".to_vec();
    bytes.push(0); // 256 byte profile
    bytes.extend(1984_u32.to_le_bytes());
    bytes.extend(2400_u32.to_le_bytes());
    bytes.extend([0, 1, 0, 15, 0]); // no sinusoids, one noise source
    bytes.extend([0, 0, 0, 0, 0]); // white, minimum bandwidth, no decay
    bytes.extend([64; 15]);
    let p = decode(&bytes).unwrap();
    assert_eq!(p.seed, 1984);
    assert_eq!(p.samples, 2400);
    assert_eq!(encode(&p).unwrap(), bytes);
    let y = synthesize(&p);
    assert_eq!(y.len(), 2400);
    let rms = (y.iter().map(|v| v * v).sum::<f32>() / 2400.).sqrt();
    assert!((rms - 32. / 255.).abs() < 1e-4);
    let mut changed = p;
    changed.seed += 1;
    assert_ne!(synthesize(&changed), y);
}

#[test]
fn direct_fit_rejects_invalid_input_before_analysis() {
    let cancel = AtomicBool::new(false);
    for x in [vec![0.0; 2399], vec![0.0; 120001], vec![f32::NAN; 2400]] {
        assert!(
            fit(&x, Budget::B256, 5, &cancel, |_| panic!(
                "invalid input was analyzed"
            ))
            .is_err()
        );
    }
}
