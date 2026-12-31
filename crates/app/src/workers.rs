//! 后台工作线程：文件加载、参数渲染、分析（fit）、文件对话框。
//!
//! - 加载/渲染为常驻单线程，任务经通道串行处理；渲染 latest-wins，
//!   拖动参数时积压请求被丢弃，只算最新一份。
//! - fit 每次分析一条线程，由 UI 侧会话号 + 取消标志保证不堆积、不竞态。
//! - 对话框线程由 `dialog_busy` 守卫，同一时刻至多一条。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use tinysfx_core::{Budget, Patch};

use crate::state::{LoadOutcome, Reference, SynthRender, UiEvent};
use crate::util::{self, FileKind};

pub struct LoadJob {
    pub generation: u64,
    pub path: PathBuf,
}

pub struct RenderJob {
    pub generation: u64,
    pub patch: Patch,
    pub reference: Option<Arc<Vec<f32>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveKind {
    Sfx,
    Json,
}

pub fn spawn_load_worker(
    events: mpsc::Sender<UiEvent>,
    ctx: eframe::egui::Context,
) -> mpsc::Sender<LoadJob> {
    let (tx, rx) = mpsc::channel::<LoadJob>();
    std::thread::Builder::new()
        .name("nextsfx-load".into())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                let result = load_file(&job.path);
                if events
                    .send(UiEvent::LoadDone {
                        generation: job.generation,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
            }
        })
        .expect("spawn load worker");
    tx
}

fn load_file(path: &std::path::Path) -> Result<LoadOutcome, String> {
    let mut head = [0u8; 16];
    let head_len = {
        use std::io::Read;
        let mut f = std::fs::File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
        f.read(&mut head)
            .map_err(|e| format!("读取文件失败：{e}"))?
    };
    let file_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());

    match util::classify_file(path, &head[..head_len]) {
        FileKind::Wav => {
            let samples = tinysfx_inverse::load_wav(path)?;
            if samples.is_empty() {
                return Err("WAV 不含任何采样".into());
            }
            if !samples.iter().all(|s| s.is_finite()) {
                return Err("WAV 含非法采样值".into());
            }
            let spectrum = tinysfx_inverse::spectrum(&samples);
            Ok(LoadOutcome::Reference(Reference {
                name,
                path: path.to_path_buf(),
                file_bytes,
                samples: Arc::new(samples),
                spectrum: Arc::new(spectrum),
            }))
        }
        FileKind::Sfx => {
            let bytes = util::read_param_file(path)?;
            let patch = tinysfx_core::decode(&bytes)?;
            Ok(LoadOutcome::Patch {
                patch,
                name,
                path: path.to_path_buf(),
                file_bytes,
            })
        }
        FileKind::Json => {
            let bytes = util::read_param_file(path)?;
            let text =
                std::str::from_utf8(&bytes).map_err(|_| "JSON 文件不是合法 UTF-8".to_string())?;
            let patch = tinysfx_core::from_json(text)?;
            Ok(LoadOutcome::Patch {
                patch,
                name,
                path: path.to_path_buf(),
                file_bytes,
            })
        }
    }
}

pub fn spawn_render_worker(
    events: mpsc::Sender<UiEvent>,
    ctx: eframe::egui::Context,
) -> mpsc::Sender<RenderJob> {
    let (tx, rx) = mpsc::channel::<RenderJob>();
    std::thread::Builder::new()
        .name("nextsfx-render".into())
        .spawn(move || {
            while let Ok(mut job) = rx.recv() {
                // latest-wins：丢弃积压，只渲染最新请求。
                while let Ok(next) = rx.try_recv() {
                    job = next;
                }
                let result = render_patch(&job);
                if events
                    .send(UiEvent::RenderDone {
                        generation: job.generation,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
            }
        })
        .expect("spawn render worker");
    tx
}

fn render_patch(job: &RenderJob) -> Result<SynthRender, String> {
    let t0 = Instant::now();
    let samples = tinysfx_core::synthesize(&job.patch);
    let synth_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if samples.is_empty() {
        return Err("合成失败：参数非法".into());
    }
    let spectrum = tinysfx_inverse::spectrum(&samples);
    let loss = job
        .reference
        .as_ref()
        .map(|r| tinysfx_inverse::loss(r, &samples));
    Ok(SynthRender {
        samples: Arc::new(samples),
        spectrum: Arc::new(spectrum),
        loss,
        synth_ms,
    })
}

/// 启动一次分析。取消标志由 UI 持有；进度/结果带会话号。
pub fn spawn_fit(
    events: mpsc::Sender<UiEvent>,
    ctx: eframe::egui::Context,
    session: u64,
    samples: Arc<Vec<f32>>,
    budget: Budget,
    iterations: usize,
    cancel: Arc<AtomicBool>,
) {
    std::thread::Builder::new()
        .name("nextsfx-fit".into())
        .spawn(move || {
            let progress_tx = events.clone();
            let result = tinysfx_inverse::fit(&samples, budget, iterations, &cancel, |p| {
                let _ = progress_tx.send(UiEvent::FitProgress {
                    session,
                    progress: p.clone(),
                });
                ctx.request_repaint();
            });
            let _ = events.send(UiEvent::FitDone { session, result });
            ctx.request_repaint();
        })
        .expect("spawn fit thread");
}

pub fn spawn_open_dialog(
    events: mpsc::Sender<UiEvent>,
    busy: Arc<AtomicBool>,
    ctx: eframe::egui::Context,
) {
    if busy.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::Builder::new()
        .name("nextsfx-dialog".into())
        .spawn(move || {
            let path = rfd::FileDialog::new()
                .set_title("导入 WAV / .sfx / JSON")
                .add_filter("音频与参数", &["wav", "sfx", "json"])
                .add_filter("所有文件", &["*"])
                .pick_file();
            busy.store(false, Ordering::Relaxed);
            let _ = events.send(UiEvent::FileChosen(path));
            ctx.request_repaint();
        })
        .ok();
}

// Save the patch selected when the user clicked Export, even if fitting
// continues while the native dialog is open. File I/O stays off the UI thread.
fn write_patch(path: &std::path::Path, kind: SaveKind, patch: &Patch) -> Result<(), String> {
    let bytes = match kind {
        SaveKind::Sfx => tinysfx_core::encode(patch)?,
        SaveKind::Json => tinysfx_core::to_json(patch)?.into_bytes(),
    };
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

pub fn spawn_save_dialog(
    events: mpsc::Sender<UiEvent>,
    busy: Arc<AtomicBool>,
    kind: SaveKind,
    default_name: String,
    patch: Patch,
    ctx: eframe::egui::Context,
) {
    if busy.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::Builder::new()
        .name("nextsfx-dialog".into())
        .spawn(move || {
            let (title, filter_name, ext) = match kind {
                SaveKind::Sfx => ("导出 .sfx 参数", "tinysfx 参数", "sfx"),
                SaveKind::Json => ("导出 JSON 参数", "JSON 参数", "json"),
            };
            let path = rfd::FileDialog::new()
                .set_title(title)
                .set_file_name(&default_name)
                .add_filter(filter_name, &[ext])
                .save_file();
            if let Some(path) = path {
                let result = write_patch(&path, kind, &patch).map(|()| path);
                let _ = events.send(UiEvent::Saved(result));
            }
            busy.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav(path: &std::path::Path, rate: u32, secs: f32) {
        // 手写 16-bit PCM 单声道 WAV。
        let n = (rate as f32 * secs) as usize;
        let data_len = (n * 2) as u32;
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data_len).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // PCM
        v.extend_from_slice(&1u16.to_le_bytes()); // mono
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 2).to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..n {
            let s = (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin();
            v.extend_from_slice(&((s * 30000.0) as i16).to_le_bytes());
        }
        std::fs::write(path, v).unwrap();
    }

    #[test]
    fn load_wav_sfx_json_roundtrip() {
        let dir = std::env::temp_dir().join(format!("nextsfx-workers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let wav = dir.join("tone.wav");
        write_wav(&wav, 44100, 0.2);
        match load_file(&wav).unwrap() {
            LoadOutcome::Reference(r) => {
                assert!(!r.samples.is_empty());
                assert!(r.samples.iter().all(|s| s.is_finite()));
                assert_eq!(r.spectrum.len(), 1025);
                // load_wav 应重采样到 24 kHz：0.2 s ≈ 4800 采样。
                let expect = 0.2 * tinysfx_core::SAMPLE_RATE as f32;
                assert!(
                    (r.samples.len() as f32 - expect).abs() < expect * 0.05,
                    "len={}",
                    r.samples.len()
                );
            }
            other => panic!("expected reference, got {other:?}"),
        }

        let patch = util::default_patch();
        let sfx = dir.join("p.sfx");
        write_patch(&sfx, SaveKind::Sfx, &patch).unwrap();
        match load_file(&sfx).unwrap() {
            LoadOutcome::Patch { patch: p, .. } => assert_eq!(p, patch),
            other => panic!("expected patch, got {other:?}"),
        }

        let json = dir.join("p.json");
        write_patch(&json, SaveKind::Json, &patch).unwrap();
        match load_file(&json).unwrap() {
            LoadOutcome::Patch { patch: p, .. } => assert_eq!(p, patch),
            other => panic!("expected patch, got {other:?}"),
        }

        // 无扩展名时按内容嗅探
        let noext = dir.join("blob");
        std::fs::write(&noext, tinysfx_core::encode(&patch).unwrap()).unwrap();
        assert!(matches!(load_file(&noext), Ok(LoadOutcome::Patch { .. })));

        // 损坏文件给出错误而非 panic
        let bad = dir.join("bad.sfx");
        std::fs::write(&bad, [0u8; 3]).unwrap();
        assert!(load_file(&bad).is_err());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn render_produces_spectrum_and_loss() {
        let patch = util::default_patch();
        let pcm = tinysfx_core::synthesize(&patch);
        let job = RenderJob {
            generation: 1,
            patch: patch.clone(),
            reference: Some(Arc::new(pcm.clone())),
        };
        let r = render_patch(&job).unwrap();
        assert_eq!(r.samples.len(), patch.samples as usize);
        assert_eq!(r.spectrum.len(), 1025);
        // 与自身比较损失应接近 0
        let loss = r.loss.unwrap();
        assert!(loss.is_finite() && loss < 1e-3, "loss={loss}");
        assert!(r.synth_ms >= 0.0);
    }
}
