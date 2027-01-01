use tinysfx_core::{
    Budget, Noise, Patch, Texture, Tone, Transient, decode, encode, encoded_len, synthesize,
    validate,
};

fn fixture(budget: Budget) -> Patch {
    Patch {
        budget,
        samples: 12000,
        seed: 37,
        tones: vec![Tone {
            times: vec![0, 9000, 65535],
            freq: vec![500., 900., 650.],
            amp: vec![0.02, 0.08, 0.],
            decay: 1.,
            phase: 0.,
        }],
        noises: vec![Noise {
            center: 2100.,
            bandwidth: 1000.,
            amp: vec![0., 0.12, 0.32, 0.16],
            times: vec![0, 1000, 30000, 65535],
            decay: 0.,
            texture: Some(Texture {
                sharp: true,
                rate: 8.,
                depth: 0.8,
                phase: 0.3,
            }),
        }],
        transients: vec![Transient {
            start: 0.4,
            attack_ms: 1.2,
            release_ms: 24.,
            gain: 0.34,
            center: 3400.,
            bandwidth: 2700.,
        }],
    }
}

#[test]
fn portable_variable_records() {
    for b in [Budget::B256, Budget::K1, Budget::K4] {
        let p = fixture(b);
        let data = encode(&p).unwrap();
        assert_eq!(data.len(), encoded_len(&p));
        assert_eq!(&data[..4], b"SFX\0");
        let q = decode(&data).unwrap();
        assert_eq!(q.tones[0].times, p.tones[0].times);
        assert_eq!(q.noises[0].times, p.noises[0].times);
        assert_eq!(encode(&q).unwrap(), data);
        assert_eq!(synthesize(&q), synthesize(&decode(&data).unwrap()));
        #[cfg(feature = "json")]
        assert_eq!(
            tinysfx_core::from_json(&tinysfx_core::to_json(&q).unwrap()).unwrap(),
            q
        );
        for i in 0..data.len() {
            assert!(decode(&data[..i]).is_err());
        }
        let mut bad = data.clone();
        bad[17] = 0;
        bad[18] = 0;
        assert!(decode(&bad).is_err());
        let mut bad = data.clone();
        bad[15] = 255;
        assert!(decode(&bad).is_err());
        let mut bad = data.clone();
        bad.push(0);
        assert!(decode(&bad).is_err());
    }
}

#[test]
fn exact_limit_and_invalid_curves() {
    let mut p = fixture(Budget::B256);
    p.noises[0].times.clear();
    let n = 256 - encoded_len(&p) + p.noises[0].amp.len();
    p.noises[0].amp = vec![0.2; n];
    assert_eq!(encode(&p).unwrap().len(), 256);
    p.noises[0].amp.push(0.);
    assert!(encode(&p).is_err());
    assert!(synthesize(&p).is_empty());
    let bad = fixture(Budget::K1);
    for t in [
        vec![0, 1, 1, 65535],
        vec![1, 2, 3, 65535],
        vec![0, 65535],
        vec![0, 2, 4, 8],
    ] {
        let mut q = bad.clone();
        q.noises[0].times = t;
        assert!(validate(&q).is_err());
    }
    let mut q = bad.clone();
    q.noises[0].texture.as_mut().unwrap().rate = f32::NAN;
    assert!(validate(&q).is_err());
    let mut q = bad;
    q.transients[0].release_ms = 0.;
    assert!(validate(&q).is_err());
}

#[test]
fn hit_has_a_start_and_texture_is_modulated() {
    let mut p = fixture(Budget::K1);
    p.tones.clear();
    p.noises.clear();
    let x = synthesize(&p);
    assert!(x[..4800].iter().all(|&s| s == 0.));
    assert!(x[4800..5200].iter().any(|s| s.abs() > 0.01));
    assert!(x[11000..].iter().all(|&s| s == 0.));
    let mut p = fixture(Budget::K1);
    p.tones.clear();
    p.transients.clear();
    let y = synthesize(&p);
    p.noises[0].texture.as_mut().unwrap().depth = 0.;
    assert_ne!(synthesize(&p), y);
    for center in [20., 11900.] {
        for width in [20., 12000.] {
            p.noises[0].center = center;
            p.noises[0].bandwidth = width;
            let out = synthesize(&p);
            assert_eq!(out.len(), p.samples as usize);
            assert!(out.iter().all(|v| v.is_finite() && v.abs() < 1.));
        }
    }
}
