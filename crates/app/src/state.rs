//! 应用状态与事件编排。
//!
//! 线程模型（避免线程堆积与过期结果）：
//! - 1 条常驻音频线程（cpal 流）、1 条常驻加载线程、1 条常驻渲染线程
//!   （latest-wins，拖动参数时只渲染最新请求）；
//! - 分析线程同一时刻至多 1 条：`running` 直到 FitDone 才清除，
//!   Stop 仅置取消标志；会话号使迟到的进度/结果被丢弃；
//! - 文件对话框线程同一时刻至多 1 条（dialog_busy 守卫）。
//!
//! 所有耗时结果经 [`UiEvent`] 回到 UI 线程，按 generation/session 校验后
//! 应用；worker 发送事件后显式 request_repaint，空闲时也有低频重绘兜底。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use tinysfx_core::{Budget, Patch, SAMPLE_RATE};
use tinysfx_inverse::Progress;

use crate::audio::{self, AudioHandle, AudioStatus, SRC_ORIG, SRC_SYNTH};
use crate::plots::WaveCache;
use crate::util::{self, quantize_patch};
use crate::workers::{self, LoadJob, RenderJob, SaveKind};

#[derive(Debug)]
pub struct Reference {
    pub name: String,
    pub path: PathBuf,
    pub file_bytes: u64,
    pub samples: Arc<Vec<f32>>,
    pub spectrum: Arc<Vec<f32>>,
}

impl Reference {
    pub fn duration(&self) -> f32 {
        self.samples.len() as f32 / SAMPLE_RATE as f32
    }
}

#[derive(Clone)]
pub struct SynthRender {
    pub samples: Arc<Vec<f32>>,
    pub spectrum: Arc<Vec<f32>>,
    pub loss: Option<f32>,
    pub synth_ms: f64,
}

#[derive(Debug)]
pub enum LoadOutcome {
    Reference(Reference),
    Patch {
        patch: Patch,
        name: String,
        path: PathBuf,
        file_bytes: u64,
    },
}

pub enum UiEvent {
    LoadDone {
        generation: u64,
        result: Result<LoadOutcome, String>,
    },
    RenderDone {
        generation: u64,
        result: Result<SynthRender, String>,
    },
    FitProgress {
        session: u64,
        progress: Progress,
    },
    FitDone {
        session: u64,
        result: Result<Progress, String>,
    },
    AudioStatus(AudioStatus),
    FileChosen(Option<PathBuf>),
    Saved(Result<PathBuf, String>),
    SamplesFound(Vec<PathBuf>),
}

pub struct AnalysisState {
    pub session: u64,
    pub cancel: Arc<AtomicBool>,
    pub iterations: usize,
    pub started: Instant,
    pub running: bool,
    pub finished: bool,
    pub best: Option<Progress>,
    pub history: Vec<(usize, f32)>,
    pub final_elapsed: Option<Duration>,
    pub error: Option<String>,
}

impl AnalysisState {
    pub fn elapsed(&self) -> Duration {
        self.final_elapsed.unwrap_or_else(|| self.started.elapsed())
    }

    pub fn fraction(&self) -> f32 {
        let it = self.best.as_ref().map(|p| p.iteration).unwrap_or(0);
        (it as f32 / self.iterations.max(1) as f32).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Good,
    Bad,
}

pub struct Status {
    pub text: String,
    pub kind: StatusKind,
    pub at: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditorTab {
    Tones,
    Noises,
}

pub struct AppState {
    pub patch: Patch,
    pub reference: Option<Reference>,
    pub synth: Option<SynthRender>,
    pub analysis: Option<AnalysisState>,
    pub iterations_setting: usize,

    pub audio: AudioHandle,
    pub audio_status: AudioStatus,
    pub ctx: egui::Context,

    pub events_rx: mpsc::Receiver<UiEvent>,
    pub events_tx: mpsc::Sender<UiEvent>,
    pub load_tx: mpsc::Sender<LoadJob>,
    pub render_tx: mpsc::Sender<RenderJob>,

    pub load_generation: u64,
    pub load_inflight: bool,
    pub render_generation: u64,
    pub fit_session: u64,
    pub render_inflight: bool,
    pub dialog_busy: Arc<AtomicBool>,

    pub status: Option<Status>,
    pub encoded_len: usize,
    pub patch_source: Option<(String, PathBuf, u64)>,

    // ---- UI 状态 ----
    pub sel_tone: usize,
    pub sel_noise: usize,
    pub editor_tab: EditorTab,
    pub left_open: bool,
    pub right_open: bool,
    pub looping: bool,
    pub play_source: u8,
    pub playing: bool,
    pub pos_secs: f32,
    pub device_rate: u32,
    pub wave_cache_orig: WaveCache,
    pub wave_cache_synth: WaveCache,
    pub sample_files: Vec<PathBuf>,
}

impl AppState {
    pub fn new(ctx: &egui::Context, initial: Option<PathBuf>) -> Self {
        let (events_tx, events_rx) = mpsc::channel::<UiEvent>();
        let audio = audio::spawn_audio_thread(events_tx.clone(), ctx.clone());
        let load_tx = workers::spawn_load_worker(events_tx.clone(), ctx.clone());
        let render_tx = workers::spawn_render_worker(events_tx.clone(), ctx.clone());

        let patch = util::default_patch();
        let encoded_len = tinysfx_core::encode(&patch).map(|b| b.len()).unwrap_or(0);

        let mut state = Self {
            patch,
            reference: None,
            synth: None,
            analysis: None,
            iterations_setting: 200,
            audio,
            audio_status: AudioStatus::Starting,
            ctx: ctx.clone(),
            events_rx,
            events_tx,
            load_tx,
            render_tx,
            load_generation: 0,
            load_inflight: false,
            render_generation: 0,
            fit_session: 0,
            render_inflight: false,
            dialog_busy: Arc::new(AtomicBool::new(false)),
            status: None,
            encoded_len,
            patch_source: None,
            sel_tone: 0,
            sel_noise: 0,
            editor_tab: EditorTab::Tones,
            left_open: true,
            right_open: true,
            looping: false,
            play_source: SRC_SYNTH,
            playing: false,
            pos_secs: 0.0,
            device_rate: SAMPLE_RATE,
            wave_cache_orig: WaveCache::default(),
            wave_cache_synth: WaveCache::default(),
            sample_files: Vec::new(),
        };
        // 样本发现在后台线程，避免阻塞启动（外部目录可能很大/很慢）。
        {
            let tx = state.events_tx.clone();
            let ctx2 = ctx.clone();
            std::thread::Builder::new()
                .name("nextsfx-samples".into())
                .spawn(move || {
                    let files = find_sample_files();
                    let _ = tx.send(UiEvent::SamplesFound(files));
                    ctx2.request_repaint();
                })
                .ok();
        }
        state.request_render(state.patch.clone());
        if let Some(path) = initial {
            state.begin_load(path);
        }
        state
    }

    // ---- 状态提示 ----

    pub fn say(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            kind,
            at: Instant::now(),
        });
    }

    // ---- 加载 ----

    pub fn begin_load(&mut self, path: PathBuf) {
        // 新加载使旧分析作废：取消并提升会话号。
        self.cancel_analysis();
        self.fit_session += 1;
        self.analysis = None;
        self.load_generation += 1;
        self.load_inflight = true;
        let generation = self.load_generation;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.say(StatusKind::Info, format!("正在加载 {name} …"));
        let _ = self.load_tx.send(LoadJob { generation, path });
    }

    fn apply_load(&mut self, generation: u64, result: Result<LoadOutcome, String>) {
        if generation != self.load_generation {
            return; // 过期结果
        }
        self.load_inflight = false;
        match result {
            Ok(LoadOutcome::Reference(r)) => {
                let dur = r.duration();
                self.audio
                    .send(audio::AudioCommand::SetOriginal(r.samples.clone()));
                self.reference = Some(r);
                self.wave_cache_orig = WaveCache::default();
                // 参考变了，损失需要重算。
                self.request_render(self.patch.clone());
                self.say(
                    StatusKind::Good,
                    format!("已加载参考音频（{}）", util::fmt_secs(dur)),
                );
            }
            Ok(LoadOutcome::Patch {
                patch,
                name,
                path,
                file_bytes,
            }) => {
                self.sel_tone = 0;
                self.sel_noise = 0;
                self.patch_source = Some((name.clone(), path, file_bytes));
                self.request_render(patch);
                self.say(StatusKind::Good, format!("已加载参数 {name}"));
            }
            Err(e) => self.say(StatusKind::Bad, e),
        }
    }

    // ---- 渲染（试听/波形/频谱/损失） ----

    /// 参数编辑/分析最佳统一入口：量化 → 提升代数 → 后台渲染。
    pub fn request_render(&mut self, patch: Patch) {
        let q = quantize_patch(&patch);
        self.encoded_len = tinysfx_core::encode(&q).map(|b| b.len()).unwrap_or(0);
        self.patch = q.clone();
        self.render_generation += 1;
        self.render_inflight = true;
        let _ = self.render_tx.send(RenderJob {
            generation: self.render_generation,
            patch: q,
            reference: self.reference.as_ref().map(|r| r.samples.clone()),
        });
    }

    fn apply_render(&mut self, generation: u64, result: Result<SynthRender, String>) {
        if generation != self.render_generation {
            return; // 过期结果
        }
        self.render_inflight = false;
        match result {
            Ok(r) => {
                self.audio
                    .send(audio::AudioCommand::SetSynth(r.samples.clone()));
                self.wave_cache_synth = WaveCache::default();
                self.synth = Some(r);
            }
            Err(e) => self.say(StatusKind::Bad, e),
        }
    }

    // ---- 分析 ----

    pub fn analysis_running(&self) -> bool {
        self.analysis.as_ref().map(|a| a.running).unwrap_or(false)
    }

    pub fn start_analysis(&mut self) {
        if self.load_inflight {
            self.say(StatusKind::Info, "文件加载中，请稍候再分析");
            return;
        }
        let Some(samples) = self.reference.as_ref().map(|r| r.samples.clone()) else {
            self.say(StatusKind::Bad, "请先导入参考 WAV");
            return;
        };
        if self.analysis_running() {
            return;
        }
        self.fit_session += 1;
        let session = self.fit_session;
        let cancel = Arc::new(AtomicBool::new(false));
        let iterations = self.iterations_setting.max(1);
        self.analysis = Some(AnalysisState {
            session,
            cancel: cancel.clone(),
            iterations,
            started: Instant::now(),
            running: true,
            finished: false,
            best: None,
            history: Vec::new(),
            final_elapsed: None,
            error: None,
        });
        self.say(StatusKind::Info, "分析中…可随时试听当前最佳");
        workers::spawn_fit(
            self.events_tx.clone(),
            self.ctx.clone(),
            session,
            samples,
            self.patch.budget,
            iterations,
            cancel,
        );
    }

    pub fn cancel_analysis(&mut self) {
        if let Some(a) = &self.analysis {
            a.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn stop_analysis(&mut self) {
        if self.analysis_running() {
            self.cancel_analysis();
            self.say(StatusKind::Info, "正在停止…保留当前最佳");
        }
    }

    fn apply_fit_progress(&mut self, session: u64, progress: Progress) {
        let Some(a) = &mut self.analysis else { return };
        if a.session != session || !a.running {
            return;
        }
        push_history(&mut a.history, progress.iteration, progress.loss);
        a.best = Some(progress.clone());
        // 节流：渲染线程空闲时才提交当前最佳，避免代数一直过期、
        // 试听永远拿不到新结果；完成时 FitDone 会再提交最终解。
        if !self.render_inflight {
            self.request_render(progress.patch);
        }
    }

    fn apply_fit_done(&mut self, session: u64, result: Result<Progress, String>) {
        let Some(a) = &mut self.analysis else { return };
        if a.session != session {
            return;
        }
        a.running = false;
        a.finished = true;
        a.final_elapsed = Some(a.started.elapsed());
        let cancelled = a.cancel.load(Ordering::Relaxed);
        match result {
            Ok(p) => {
                push_history(&mut a.history, p.iteration, p.loss);
                a.best = Some(p.clone());
                self.request_render(p.patch);
                if cancelled {
                    self.say(StatusKind::Info, "已停止 · 保留历史最佳");
                } else {
                    self.say(
                        StatusKind::Good,
                        format!(
                            "分析完成 · {} 次迭代 · 损失 {}",
                            p.iteration,
                            util::fmt_loss(p.loss)
                        ),
                    );
                }
            }
            Err(e) => {
                if cancelled {
                    self.say(StatusKind::Info, "已停止 · 保留历史最佳");
                } else {
                    a.error = Some(e.clone());
                    self.say(StatusKind::Bad, format!("分析失败：{e}"));
                }
            }
        }
    }

    // ---- 文件对话框 / 导出 ----

    pub fn open_dialog(&mut self) {
        workers::spawn_open_dialog(
            self.events_tx.clone(),
            self.dialog_busy.clone(),
            self.ctx.clone(),
        );
    }

    pub fn export_dialog(&mut self, kind: SaveKind) {
        let stem = self
            .reference
            .as_ref()
            .map(|r| {
                PathBuf::from(&r.name)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| r.name.clone())
            })
            .or_else(|| {
                self.patch_source.as_ref().map(|(name, _, _)| {
                    PathBuf::from(name)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| name.clone())
                })
            })
            .unwrap_or_else(|| "patch".into());
        let ext = match kind {
            SaveKind::Sfx => "sfx",
            SaveKind::Json => "json",
        };
        workers::spawn_save_dialog(
            self.events_tx.clone(),
            self.dialog_busy.clone(),
            kind,
            format!("{stem}.{ext}"),
            self.patch.clone(),
            self.ctx.clone(),
        );
    }

    // ---- 播放控制 ----

    pub fn audio_ready(&self) -> bool {
        matches!(self.audio_status, AudioStatus::Ready { .. })
    }

    pub fn source_available(&self, source: u8) -> bool {
        if source == SRC_ORIG {
            self.reference.is_some()
        } else {
            self.synth.is_some()
        }
    }

    pub fn play(&mut self, source: u8) {
        if !self.audio_ready() || !self.source_available(source) {
            return;
        }
        self.play_source = source;
        self.audio.send(audio::AudioCommand::Play(source));
    }

    pub fn toggle_play(&mut self) {
        if self.playing {
            self.pause();
        } else {
            self.play(self.play_source);
        }
    }

    pub fn pause(&mut self) {
        self.audio.send(audio::AudioCommand::Pause);
    }

    pub fn stop(&mut self) {
        self.audio.send(audio::AudioCommand::Stop);
    }

    pub fn swap_ab(&mut self) {
        let next = if self.play_source == SRC_ORIG {
            SRC_SYNTH
        } else {
            SRC_ORIG
        };
        if self.source_available(next) {
            self.play_source = next;
            self.audio.send(audio::AudioCommand::SetSource(next));
        }
    }

    pub fn toggle_loop(&mut self) {
        self.looping = !self.looping;
        self.audio.send(audio::AudioCommand::SetLoop(self.looping));
    }

    pub fn seek(&mut self, secs: f32) {
        let dur = self.source_duration(self.play_source);
        self.audio
            .send(audio::AudioCommand::Seek(util::clamp_seek(secs, dur)));
    }

    pub fn source_duration(&self, source: u8) -> f32 {
        if source == SRC_ORIG {
            self.reference.as_ref().map(|r| r.duration()).unwrap_or(0.0)
        } else {
            self.patch.samples as f32 / SAMPLE_RATE as f32
        }
    }

    /// 波形时间轴长度（两源较长者）。
    pub fn timeline_duration(&self) -> f32 {
        self.source_duration(SRC_ORIG)
            .max(self.source_duration(SRC_SYNTH))
    }

    // ---- 参数编辑 ----

    pub fn set_budget(&mut self, b: Budget) {
        if self.analysis_running() || self.patch.budget == b {
            return;
        }
        let p = util::change_budget(&self.patch, b);
        self.sel_tone = self.sel_tone.min(p.tones.len().saturating_sub(1));
        self.sel_noise = self.sel_noise.min(p.noises.len().saturating_sub(1));
        self.request_render(p);
    }

    pub fn apply_edit(&mut self, patch: Patch) {
        if self.analysis_running() {
            return;
        }
        self.request_render(patch);
    }

    pub fn randomize_seed(&mut self) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let mut p = self.patch.clone();
        p.seed = p
            .seed
            .wrapping_mul(1664525)
            .wrapping_add(nanos ^ 0x9e37_79b9);
        self.apply_edit(p);
    }

    pub fn duration_secs(&self) -> f32 {
        self.patch.samples as f32 / SAMPLE_RATE as f32
    }

    pub fn set_duration_secs(&mut self, secs: f32) {
        let mut p = self.patch.clone();
        let secs = secs.clamp(util::MIN_SECS, util::MAX_SECS);
        p.samples = (secs * SAMPLE_RATE as f32).round() as u32;
        self.apply_edit(p);
    }

    // ---- 每帧逻辑 ----

    pub fn tick(&mut self, ctx: &egui::Context) {
        // 1. 后台事件
        while let Ok(ev) = self.events_rx.try_recv() {
            match ev {
                UiEvent::LoadDone { generation, result } => self.apply_load(generation, result),
                UiEvent::RenderDone { generation, result } => self.apply_render(generation, result),
                UiEvent::FitProgress { session, progress } => {
                    self.apply_fit_progress(session, progress)
                }
                UiEvent::FitDone { session, result } => self.apply_fit_done(session, result),
                UiEvent::AudioStatus(s) => {
                    if let AudioStatus::Ready { rate, .. } = &s {
                        self.device_rate = *rate;
                    }
                    self.audio_status = s;
                }
                UiEvent::FileChosen(Some(path)) => self.begin_load(path),
                UiEvent::FileChosen(None) => {}
                UiEvent::Saved(Ok(path)) => {
                    self.say(StatusKind::Good, format!("已导出 {}", path.display()))
                }
                UiEvent::Saved(Err(e)) => self.say(StatusKind::Bad, format!("导出失败：{e}")),
                UiEvent::SamplesFound(files) => self.sample_files = files,
            }
        }

        // 2. 播放状态镜像
        if let Some((pos, playing, looping, source, rate)) = self.audio.snapshot() {
            self.playing = playing;
            self.looping = looping;
            self.play_source = source;
            self.device_rate = rate;
            self.pos_secs = if rate > 0 {
                pos as f32 / rate as f32
            } else {
                0.0
            };
        }

        // 3. 拖放文件
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.begin_load(path);
        }

        // 4. 快捷键（文本编辑时不拦截）
        if !ctx.egui_wants_keyboard_input() {
            let keys: Vec<(egui::Key, bool)> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key {
                            key,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } => Some((*key, modifiers.command)),
                        _ => None,
                    })
                    .collect()
            });
            for (key, command) in keys {
                use egui::Key;
                match (key, command) {
                    (Key::Space, _) => self.toggle_play(),
                    (Key::S, true) => self.export_dialog(SaveKind::Sfx),
                    (Key::S, false) => self.stop(),
                    (Key::L, _) => self.toggle_loop(),
                    (Key::A, _) => self.play(SRC_ORIG),
                    (Key::B, _) => self.play(SRC_SYNTH),
                    (Key::O, true) => self.open_dialog(),
                    (Key::Escape, _) => {
                        if self.analysis_running() {
                            self.stop_analysis();
                        } else {
                            self.stop();
                        }
                    }
                    _ => {}
                }
            }
        }

        // 5. 状态过期
        if let Some(s) = &self.status
            && s.kind != StatusKind::Bad
            && s.at.elapsed() > Duration::from_secs(6)
        {
            self.status = None;
        }

        // 6. 重绘：活跃时 ~30 fps；空闲低频兜底（异步事件也会主动唤醒）。
        if self.playing || self.analysis_running() || self.render_inflight || self.load_inflight {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.cancel_analysis();
        self.audio.send(audio::AudioCommand::Shutdown);
        // load/render 线程随通道关闭退出；fit 线程见取消标志后退出。
    }
}

/// 进度历史：迭代号严格递增才记录（进度始终为历史最佳）。
pub fn push_history(history: &mut Vec<(usize, f32)>, iteration: usize, loss: f32) {
    if history.last().is_none_or(|(it, _)| *it < iteration) {
        history.push((iteration, loss));
    }
}

/// 寻找 samples/ 中的测试 WAV（在后台线程调用）。
///
/// - 打包的 macOS .app：仅扫描包内 `Contents/Resources/samples`，
///   不访问外部目录（外部路径可能巨大/缓慢，曾阻塞启动）。
/// - 开发运行：cwd/samples 与 cargo target 相对路径。
fn find_sample_files() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let exe = std::env::current_exe().ok();
    let bundled = exe
        .as_ref()
        .map(|p| p.to_string_lossy().contains(".app/Contents/MacOS"))
        .unwrap_or(false);
    if bundled {
        if let Some(dir) = exe.as_ref().and_then(|p| p.parent()) {
            dirs.push(dir.join("../Resources/samples"));
        }
    } else {
        dirs.push(PathBuf::from("samples"));
        if let Some(dir) = exe.as_ref().and_then(|p| p.parent()) {
            dirs.push(dir.join("samples"));
            dirs.push(dir.join("../samples"));
            dirs.push(dir.join("../../samples"));
        }
    }
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension()
                    .map(|e| e.eq_ignore_ascii_case("wav"))
                    .unwrap_or(false)
            })
            .collect();
        if !files.is_empty() {
            files.sort();
            return files;
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_strictly_increasing() {
        let mut h = Vec::new();
        push_history(&mut h, 0, 1.0);
        push_history(&mut h, 0, 0.9); // 重复迭代忽略
        push_history(&mut h, 5, 0.5);
        push_history(&mut h, 3, 0.4); // 回退忽略
        push_history(&mut h, 9, 0.3);
        assert_eq!(h, vec![(0, 1.0), (5, 0.5), (9, 0.3)]);
    }

    #[test]
    fn history_first_entry_at_zero() {
        let mut h = Vec::new();
        push_history(&mut h, 0, 2.5);
        assert_eq!(h, vec![(0, 2.5)]);
    }

    #[test]
    fn analysis_fraction_bounds() {
        let a = AnalysisState {
            session: 1,
            cancel: Arc::new(AtomicBool::new(false)),
            iterations: 100,
            started: Instant::now(),
            running: true,
            finished: false,
            best: None,
            history: Vec::new(),
            final_elapsed: None,
            error: None,
        };
        assert_eq!(a.fraction(), 0.0);
    }

    #[test]
    fn sample_files_sorted_wav_only() {
        // 依赖仓库 samples/；不存在时返回空也算通过。
        let files = find_sample_files();
        assert!(files.windows(2).all(|w| w[0] <= w[1]));
        assert!(files.iter().all(|p| p.extension().unwrap() == "wav"));
    }
}
