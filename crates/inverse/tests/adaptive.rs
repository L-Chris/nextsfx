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
    };
    assert!(loss_with_weights(&x, &x, &w) < 1e-6);
    assert!(loss_with_weights(&x, &shifted, &w) > 0.1);
}
