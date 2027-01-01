use std::sync::atomic::AtomicBool;
use tinysfx_core::{Budget, encode, synthesize};
use tinysfx_inverse::{LossWeights, fit, loss, loss_with_weights};

fn noise(n: usize) -> Vec<f32> {
    let mut state = 77u32;
    (0..n)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state as f64 / 4294967296. * 2. - 1.) as f32
        })
        .collect()
}
#[test]
fn independent_impulses_get_localized() {
    let mut x = noise(24000);
    for (i, s) in x.iter_mut().enumerate() {
        let t = i as f32 / 24000.;
        *s *= [0.1, 0.4, 0.85]
            .into_iter()
            .filter(|a| t >= *a)
            .map(|a| 0.7 * (-(t - a) / 0.009).exp())
            .sum::<f32>();
    }
    let r = fit(&x, Budget::K1, 24, &AtomicBool::new(false), |_| {}).unwrap();
    for a in [0.1, 0.4, 0.85] {
        assert!(
            r.patch
                .transients
                .iter()
                .any(|h| (h.start - a).abs() < 0.01)
        );
    }
    let y = synthesize(&r.patch);
    assert!(loss(&x, &y) < loss(&x, &vec![0.; x.len()]));
}
#[test]
fn modulated_noise_keeps_rate_and_changes_density() {
    let mut x = noise(24000);
    for (i, s) in x.iter_mut().enumerate() {
        *s *= 0.14 * (1. + 0.85 * (std::f32::consts::TAU * 7. * i as f32 / 24000.).sin())
    }
    let mut sizes = vec![];
    for b in [Budget::B256, Budget::K1, Budget::K4] {
        let r = fit(&x, b, 24, &AtomicBool::new(false), |_| {}).unwrap();
        let data = encode(&r.patch).unwrap();
        assert!(data.len() <= b.bytes());
        let y = synthesize(&r.patch);
        assert!((loss(&x, &y) - r.loss).abs() < 1e-5);
        sizes.push(r.patch.noises.iter().map(|n| n.amp.len()).sum::<usize>());
        if b == Budget::K1 {
            assert!(
                r.patch
                    .noises
                    .iter()
                    .filter_map(|n| n.texture.as_ref())
                    .any(|t| (t.rate - 7.).abs() < 0.5 && t.depth > 0.4)
            );
        }
    }
    assert!(sizes[1] > sizes[0]);
}
#[test]
fn modulation_metric_tracks_temporal_order() {
    let mut x = noise(12000);
    for (i, s) in x.iter_mut().enumerate() {
        *s *= 0.2 * (1. + 0.9 * (std::f32::consts::TAU * i as f32 / 3000.).sin())
    }
    let mut shifted = x.clone();
    shifted.rotate_left(1500);
    let w = LossWeights {
        stft: [0.; 3],
        bands: 0.,
        envelope: 0.,
        transient: 0.,
        modulation: 1.,
        shape: 0.,
        level: 0.,
        transport: 0.,
        texture: 0.,
    };
    assert!(loss_with_weights(&x, &x, &w) < 1e-6);
    assert!(loss_with_weights(&x, &shifted, &w) > 0.1);
}

#[test]
fn moving_tonal_calls_survive_the_model_race() {
    // Independent chirp with vibrato, a harmonic and a band-independent breath.
    let mut x = noise(16801);
    let mut phase = 0f64;
    for (i, y) in x.iter_mut().enumerate() {
        let t = i as f64 / 24000.;
        let f = 650. + 900. * (t * 4.).sin() + 50. * (t * 85.).sin();
        phase += std::f64::consts::TAU * f / 24000.;
        *y = ((*y as f64) * 0.08 + 0.31 * phase.sin() + 0.085 * (2. * phase).sin()) as f32;
    }
    let mut initial = None;
    let result = fit(&x, Budget::K1, 48, &AtomicBool::new(false), |s| {
        initial.get_or_insert(s.loss);
    })
    .unwrap();
    assert!(result.loss <= initial.unwrap());
    let y = synthesize(&result.patch);
    assert!(result.patch.tones.iter().any(|tone| {
        let low = tone.freq.iter().copied().fold(f32::INFINITY, f32::min);
        let high = tone.freq.iter().copied().fold(0., f32::max);
        high - low > 500. && tone.amp.iter().any(|a| *a > 0.1)
    }));
    // Check local energy on the known pitch contour, independent of the loss.
    let mut power = 0.;
    let mut total = 0.;
    for (i, frame) in y.as_chunks::<240>().0.iter().enumerate() {
        let t = (i as f64 + 0.5) * 0.01;
        let f = 650. + 900. * (t * 4.).sin() + 50. * (t * 85.).sin();
        let mut re = 0.;
        let mut im = 0.;
        for (k, &s) in frame.iter().enumerate() {
            let (sin, cos) = (std::f64::consts::TAU * f * k as f64 / 24000.).sin_cos();
            re += cos * s as f64;
            im += sin * s as f64;
            total += (s as f64).powi(2);
        }
        power += 2. * (re * re + im * im) / frame.len() as f64;
    }
    assert!(
        power / total > 0.4,
        "weak pitched component: {}",
        power / total
    );
}

#[test]
fn noisy_input_stays_finite_at_the_duration_boundaries() {
    for n in [2400, 120_001, 239_905, 240_000] {
        let x = noise(n).iter().map(|v| v * 0.12).collect::<Vec<_>>();
        let result = fit(&x, Budget::K1, 0, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(result.loss.is_finite());
        assert_eq!(result.patch.samples as usize, n);
        assert!(result.patch.tones.is_empty());
        assert!(encode(&result.patch).unwrap().len() <= 1024);
    }
}
