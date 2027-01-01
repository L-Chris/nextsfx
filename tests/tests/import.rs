use std::{f32::consts::TAU, fs};
use tinysfx_inverse::load_wav;

/// Independent fixture writer. The project directory and samples remain read-only.
fn source(name: &str, len: usize, hz: f32) -> Result<Vec<f32>, String> {
    let path = std::env::temp_dir().join(format!("nextsfx-{}-{name}.wav", std::process::id()));
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..len {
        let v = (TAU * hz * (i as f32 / 48000.)).sin();
        writer.write_sample((v * 7_000_000.) as i32).unwrap();
        writer.write_sample(0_i32).unwrap();
    }
    writer.finalize().unwrap();
    let result = load_wav(&path);
    fs::remove_file(path).unwrap();
    result
}

#[test]
fn exact_duration_limits_and_stereo_downmix() {
    assert!(source("short", 4799, 400.).is_err());
    assert!(source("long", 240001, 400.).is_err());
    assert_eq!(source("max", 240000, 400.).unwrap().len(), 120000);
    let x = source("min", 4800, 400.).unwrap();
    assert_eq!(x.len(), 2400);
    // Left channel peak is ~0.834, right is silent.
    let peak = x.iter().copied().fold(0f32, f32::max);
    assert!((0.39..0.45).contains(&peak), "mono peak was {peak}");
}

#[test]
fn resampling_suppresses_aliasing() {
    let x = source("alias", 12000, 18000.).unwrap();
    assert_eq!(x.len(), 6000);
    let y = &x[100..x.len() - 100];
    let rms = (y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32).sqrt();
    assert!(rms < 0.01, "18kHz aliases into audible band, RMS {rms}");
}

#[test]
fn pcm_bit_depth_does_not_change_loudness() {
    for bits in [8_u16, 16, 24, 32] {
        let path =
            std::env::temp_dir().join(format!("nextsfx-{}-pcm{bits}.wav", std::process::id()));
        let mut w = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 24000,
                bits_per_sample: bits,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..2400 {
            let amplitude = 1i32 << (bits - 2);
            w.write_sample(if i % 2 == 0 { amplitude } else { -amplitude })
                .unwrap();
        }
        w.finalize().unwrap();
        let y = load_wav(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(y.len(), 2400);
        assert!(
            (y[0] - 0.5).abs() < 1e-6 && (y[1] + 0.5).abs() < 1e-6,
            "{bits} bit input"
        );
    }
}

#[test]
fn malformed_float_audio_is_rejected() {
    let path = std::env::temp_dir().join(format!("nextsfx-{}-nan.wav", std::process::id()));
    let mut w = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 24000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..2400 {
        w.write_sample(f32::NAN).unwrap();
    }
    w.finalize().unwrap();
    let result = load_wav(&path);
    fs::remove_file(path).unwrap();
    assert!(result.is_err());
}

#[test]
fn browser_bytes_match_path_for_all_samples() {
    use tinysfx_inverse::decode_wav;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../samples");
    for name in [
        "metal",
        "glass",
        "button",
        "laser",
        "explosion",
        "wind",
        "magic",
    ] {
        let path = dir.join(format!("{name}.wav"));
        let bytes = fs::read(&path).unwrap();
        assert_eq!(decode_wav(&bytes).unwrap(), load_wav(&path).unwrap());
        assert!(decode_wav(&bytes[..bytes.len() / 2]).is_err());
    }
    assert!(decode_wav(b"not a wave").is_err());
}
