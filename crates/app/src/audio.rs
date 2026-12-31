//! cpal 低延迟播放引擎。
//!
//! 结构：一条专用音频线程拥有 cpal 流；UI 通过命令通道控制它。
//! 回调只锁一次互斥量、克隆两个 `Arc` 缓冲指针后整块填充，无分配；
//! 重采样在锁外完成，锁内仅替换对应缓冲指针，不会长时间阻塞回调。
//! 无输出设备时引擎仍然运行（缓冲照常更新），仅播放不可用。
//!
//! [`fill_block`] 是纯函数，播放/循环/A-B 切换/停止逻辑全部在其中，
//! 可脱离音频设备单元测试；命令处理复用同一批 `cmd_*` 函数。

use std::sync::{Arc, Mutex, mpsc};

use tinysfx_core::SAMPLE_RATE;

use crate::util::resample_linear;

/// 播放源：0 = 原声，1 = 合成。
pub const SRC_ORIG: u8 = 0;
pub const SRC_SYNTH: u8 = 1;

/// 已重采样到设备采样率的缓冲（每个源独立 `Arc`，替换无拷贝）。
#[derive(Default, Clone)]
pub struct AudioBuffers {
    pub orig: Option<Arc<Vec<f32>>>,
    pub synth: Option<Arc<Vec<f32>>>,
}

/// 引擎共享状态（回调与命令线程共用一把锁）。
pub struct EngineState {
    pub buffers: AudioBuffers,
    pub rate: u32,
    pub pos: usize,
    pub playing: bool,
    pub looping: bool,
    pub source: u8,
}

impl Default for EngineState {
    fn default() -> Self {
        Self {
            buffers: AudioBuffers::default(),
            rate: SAMPLE_RATE,
            pos: 0,
            playing: false,
            looping: false,
            source: SRC_SYNTH,
        }
    }
}

/// 播放游标（纯逻辑，便于测试）。
#[derive(Clone, Debug)]
pub struct Cursor {
    pub pos: usize,
    pub playing: bool,
    pub looping: bool,
    pub source: u8,
}

/// 输出采样格式转换（回调内零分配直接写入目标格式）。
pub trait OutSample: Copy {
    fn from_f32(v: f32) -> Self;
}

impl OutSample for f32 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        v
    }
}

impl OutSample for i16 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        (v.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
    }
}

impl OutSample for u16 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        ((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16
    }
}

/// 用当前源填充一块输出（交织多声道）。
///
/// - 无对应缓冲：静音，游标不动。
/// - 播到末尾：循环则回绕并继续前进，否则停止。
/// - A/B 切换保持位置；新源更短时按同一规则回绕/停止。
pub fn fill_block<T: OutSample>(
    orig: Option<&[f32]>,
    synth: Option<&[f32]>,
    cur: &mut Cursor,
    out: &mut [T],
    channels: usize,
) {
    let channels = channels.max(1);
    let silence = T::from_f32(0.0);
    let src = if cur.source == SRC_ORIG { orig } else { synth };
    let Some(src) = src.filter(|s| !s.is_empty()) else {
        out.fill(silence);
        return;
    };
    let frames = out.len() / channels;
    for frame in out.chunks_mut(channels).take(frames) {
        let s = if !cur.playing {
            silence
        } else {
            if cur.pos >= src.len() {
                if cur.looping {
                    cur.pos %= src.len();
                } else {
                    cur.playing = false;
                    cur.pos = src.len();
                }
            }
            if cur.playing {
                let s = T::from_f32(src[cur.pos]);
                cur.pos += 1;
                s
            } else {
                silence
            }
        };
        for ch in frame.iter_mut() {
            *ch = s;
        }
    }
}

pub enum AudioCommand {
    /// 24 kHz 原声（引擎内重采样到设备率）。
    SetOriginal(Arc<Vec<f32>>),
    /// 24 kHz 合成。
    SetSynth(Arc<Vec<f32>>),
    Play(u8),
    Pause,
    Stop,
    Seek(f32),
    SetLoop(bool),
    SetSource(u8),
    Shutdown,
}

#[derive(Clone, Debug)]
pub enum AudioStatus {
    Starting,
    Ready {
        name: String,
        rate: u32,
        channels: u16,
    },
    Unavailable(String),
}

/// UI 侧引擎句柄。
pub struct AudioHandle {
    pub tx: mpsc::Sender<AudioCommand>,
    pub shared: Arc<Mutex<EngineState>>,
}

impl AudioHandle {
    pub fn send(&self, cmd: AudioCommand) {
        let _ = self.tx.send(cmd);
    }

    /// 非阻塞读取播放状态（回调持锁时跳过，下帧再读）。
    pub fn snapshot(&self) -> Option<(usize, bool, bool, u8, u32)> {
        self.shared
            .try_lock()
            .ok()
            .map(|st| (st.pos, st.playing, st.looping, st.source, st.rate))
    }
}

/// 启动音频线程。`events` 用于回报设备状态。
pub fn spawn_audio_thread(
    events: mpsc::Sender<crate::state::UiEvent>,
    ctx: eframe::egui::Context,
) -> AudioHandle {
    let (tx, rx) = mpsc::channel::<AudioCommand>();
    let shared = Arc::new(Mutex::new(EngineState::default()));
    let shared_cb = shared.clone();
    let handle = AudioHandle {
        tx,
        shared: shared.clone(),
    };
    std::thread::Builder::new()
        .name("nextsfx-audio".into())
        .spawn(move || audio_thread_main(rx, shared_cb, events, ctx))
        .expect("spawn audio thread");
    handle
}

// ---- 命令处理（生产与测试共用） ----

pub(crate) fn cmd_play(st: &mut EngineState, source: u8) {
    st.source = source;
    let len = source_len(&st.buffers, source);
    if len == 0 {
        st.playing = false;
    } else {
        if st.pos >= len {
            st.pos = 0;
        }
        st.playing = true;
    }
}

pub(crate) fn cmd_stop(st: &mut EngineState) {
    st.playing = false;
    st.pos = 0;
}

pub(crate) fn cmd_seek(st: &mut EngineState, secs: f32) {
    let secs = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
    st.pos = (secs * st.rate as f32) as usize;
}

fn audio_thread_main(
    rx: mpsc::Receiver<AudioCommand>,
    shared: Arc<Mutex<EngineState>>,
    events: mpsc::Sender<crate::state::UiEvent>,
    ctx: eframe::egui::Context,
) {
    let mut device_rate = SAMPLE_RATE;
    let mut stream: Option<cpal::Stream> = None;

    match open_stream(&shared) {
        Ok((s, name, rate, channels)) => {
            device_rate = rate;
            if let Ok(mut st) = shared.lock() {
                st.rate = rate;
            }
            stream = Some(s);
            let _ = events.send(crate::state::UiEvent::AudioStatus(AudioStatus::Ready {
                name,
                rate,
                channels,
            }));
            ctx.request_repaint();
        }
        Err(e) => {
            let _ = events.send(crate::state::UiEvent::AudioStatus(
                AudioStatus::Unavailable(e),
            ));
            ctx.request_repaint();
        }
    }

    while let Ok(cmd) = rx.recv() {
        // 重采样等耗时操作在锁外完成，锁内只换指针。
        match cmd {
            AudioCommand::SetOriginal(samples) => {
                let buf = Arc::new(resample_linear(&samples, SAMPLE_RATE, device_rate));
                if let Ok(mut st) = shared.lock() {
                    st.buffers.orig = Some(buf);
                }
            }
            AudioCommand::SetSynth(samples) => {
                let buf = Arc::new(resample_linear(&samples, SAMPLE_RATE, device_rate));
                if let Ok(mut st) = shared.lock() {
                    st.buffers.synth = Some(buf);
                }
            }
            cmd => {
                let mut st = match shared.lock() {
                    Ok(st) => st,
                    Err(_) => break,
                };
                match cmd {
                    AudioCommand::Play(source) => cmd_play(&mut st, source),
                    AudioCommand::Pause => st.playing = false,
                    AudioCommand::Stop => cmd_stop(&mut st),
                    AudioCommand::Seek(secs) => cmd_seek(&mut st, secs),
                    AudioCommand::SetLoop(l) => st.looping = l,
                    AudioCommand::SetSource(source) => st.source = source,
                    AudioCommand::Shutdown => break,
                    AudioCommand::SetOriginal(_) | AudioCommand::SetSynth(_) => unreachable!(),
                }
            }
        }
    }
    drop(stream);
}

fn source_len(bufs: &AudioBuffers, source: u8) -> usize {
    let s = if source == SRC_ORIG {
        bufs.orig.as_deref()
    } else {
        bufs.synth.as_deref()
    };
    s.map(|s| s.len()).unwrap_or(0)
}

fn open_stream(
    shared: &Arc<Mutex<EngineState>>,
) -> Result<(cpal::Stream, String, u32, u16), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no output device".to_string())?;
    let name = device.name().unwrap_or_else(|_| "output".into());
    let supported = device
        .default_output_config()
        .map_err(|e| format!("default config: {e}"))?;
    let rate = supported.sample_rate().0;
    let channels = supported.channels();
    let format = supported.sample_format();
    let base_config: cpal::StreamConfig = supported.config();

    let err_fn = |e| eprintln!("nextsfx audio stream error: {e}");
    let ch = channels as usize;

    // 低延迟：先尝试 256 帧固定缓冲，失败退回默认。
    for buffer_size in [cpal::BufferSize::Fixed(256), cpal::BufferSize::Default] {
        let mut config = base_config.clone();
        config.buffer_size = buffer_size;
        let result = match format {
            cpal::SampleFormat::F32 => {
                let shared_cb = shared.clone();
                device.build_output_stream::<f32, _, _>(
                    &config,
                    move |data: &mut [f32], _| callback(&shared_cb, data, ch),
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let shared_cb = shared.clone();
                device.build_output_stream::<i16, _, _>(
                    &config,
                    move |data: &mut [i16], _| callback(&shared_cb, data, ch),
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let shared_cb = shared.clone();
                device.build_output_stream::<u16, _, _>(
                    &config,
                    move |data: &mut [u16], _| callback(&shared_cb, data, ch),
                    err_fn,
                    None,
                )
            }
            other => {
                let _ = other;
                Err(cpal::BuildStreamError::StreamConfigNotSupported)
            }
        };
        match result {
            Ok(stream) => {
                stream.play().map_err(|e| format!("play: {e}"))?;
                return Ok((stream, name, rate, channels));
            }
            Err(e) => {
                if matches!(buffer_size, cpal::BufferSize::Default) {
                    return Err(format!("build stream ({format:?}): {e}"));
                }
            }
        }
    }
    Err("could not build output stream".into())
}

fn callback<T: OutSample>(shared: &Arc<Mutex<EngineState>>, data: &mut [T], channels: usize) {
    match shared.lock() {
        Ok(mut st) => {
            let orig = st.buffers.orig.clone();
            let synth = st.buffers.synth.clone();
            let mut cur = Cursor {
                pos: st.pos,
                playing: st.playing,
                looping: st.looping,
                source: st.source,
            };
            fill_block(
                orig.as_deref().map(|v| v.as_slice()),
                synth.as_deref().map(|v| v.as_slice()),
                &mut cur,
                data,
                channels,
            );
            st.pos = cur.pos;
            st.playing = cur.playing;
        }
        Err(_) => data.fill(T::from_f32(0.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bufs(orig: Option<Vec<f32>>, synth: Option<Vec<f32>>) -> AudioBuffers {
        AudioBuffers {
            orig: orig.map(Arc::new),
            synth: synth.map(Arc::new),
        }
    }

    fn cursor(source: u8) -> Cursor {
        Cursor {
            pos: 0,
            playing: true,
            looping: false,
            source,
        }
    }

    fn fill(b: &AudioBuffers, cur: &mut Cursor, out: &mut [f32], channels: usize) {
        fill_block(
            b.orig.as_deref().map(|v| v.as_slice()),
            b.synth.as_deref().map(|v| v.as_slice()),
            cur,
            out,
            channels,
        );
    }

    #[test]
    fn silence_without_source() {
        let b = bufs(None, None);
        let mut cur = cursor(SRC_SYNTH);
        let mut out = [9.0f32; 8];
        fill(&b, &mut cur, &mut out, 2);
        assert!(out.iter().all(|&s| s == 0.0));
        assert_eq!(cur.pos, 0);
        assert!(cur.playing, "无缓冲不应改变播放意图");
    }

    #[test]
    fn plays_and_stops_at_end() {
        let b = bufs(None, Some(vec![0.1, 0.2, 0.3]));
        let mut cur = cursor(SRC_SYNTH);
        let mut out = [0.0f32; 8];
        fill(&b, &mut cur, &mut out, 1);
        assert_eq!(&out[..3], &[0.1, 0.2, 0.3]);
        assert!(out[3..].iter().all(|&s| s == 0.0));
        assert!(!cur.playing);
        assert_eq!(cur.pos, 3);
    }

    #[test]
    fn loop_wraps_without_duplication() {
        let b = bufs(None, Some(vec![0.1, 0.2, 0.3]));
        let mut cur = cursor(SRC_SYNTH);
        cur.looping = true;
        let mut out = [0.0f32; 7];
        fill(&b, &mut cur, &mut out, 1);
        assert_eq!(&out, &[0.1, 0.2, 0.3, 0.1, 0.2, 0.3, 0.1]);
        assert!(cur.playing);
        assert_eq!(cur.pos, 1);
        // 再走一块，确认回绕点不重复
        let mut out2 = [0.0f32; 3];
        fill(&b, &mut cur, &mut out2, 1);
        assert_eq!(&out2, &[0.2, 0.3, 0.1]);
    }

    #[test]
    fn pause_holds_position() {
        let b = bufs(None, Some(vec![0.5; 100]));
        let mut cur = cursor(SRC_SYNTH);
        let mut out = [0.0f32; 4];
        fill(&b, &mut cur, &mut out, 1);
        assert_eq!(cur.pos, 4);
        cur.playing = false;
        let mut out2 = [9.0f32; 4];
        fill(&b, &mut cur, &mut out2, 1);
        assert!(out2.iter().all(|&s| s == 0.0));
        assert_eq!(cur.pos, 4);
    }

    #[test]
    fn ab_switch_keeps_position() {
        let b = bufs(Some(vec![0.1; 100]), Some(vec![0.9; 100]));
        let mut cur = cursor(SRC_ORIG);
        let mut out = [0.0f32; 10];
        fill(&b, &mut cur, &mut out, 1);
        assert!(out.iter().all(|&s| s == 0.1));
        cur.source = SRC_SYNTH; // 无缝切换
        let mut out2 = [0.0f32; 10];
        fill(&b, &mut cur, &mut out2, 1);
        assert!(out2.iter().all(|&s| s == 0.9));
        assert_eq!(cur.pos, 20, "位置跨源保持");
    }

    #[test]
    fn ab_switch_to_shorter_source_stops() {
        let b = bufs(Some(vec![0.1; 100]), Some(vec![0.9; 5]));
        let mut cur = cursor(SRC_ORIG);
        cur.pos = 50;
        cur.source = SRC_SYNTH;
        let mut out = [0.0f32; 4];
        fill(&b, &mut cur, &mut out, 1);
        assert!(out.iter().all(|&s| s == 0.0));
        assert!(!cur.playing);
        // 循环时回绕
        cur.playing = true;
        cur.looping = true;
        let mut out2 = [0.0f32; 4];
        fill(&b, &mut cur, &mut out2, 1);
        assert!(out2.iter().all(|&s| s == 0.9));
    }

    #[test]
    fn multichannel_duplication() {
        let b = bufs(None, Some(vec![0.2, 0.4]));
        let mut cur = cursor(SRC_SYNTH);
        let mut out = [0.0f32; 6];
        fill(&b, &mut cur, &mut out, 3);
        assert_eq!(&out, &[0.2, 0.2, 0.2, 0.4, 0.4, 0.4]);
    }

    #[test]
    fn i16_u16_conversion() {
        let b = bufs(None, Some(vec![-1.0, 0.0, 1.0]));
        let mut cur = cursor(SRC_SYNTH);
        let mut out = [0i16; 3];
        fill_block(
            None,
            b.synth.as_deref().map(|v| v.as_slice()),
            &mut cur,
            &mut out,
            1,
        );
        assert_eq!(out, [-i16::MAX, 0, i16::MAX]);
        let mut cur = cursor(SRC_SYNTH);
        let mut outu = [0u16; 3];
        fill_block(
            None,
            b.synth.as_deref().map(|v| v.as_slice()),
            &mut cur,
            &mut outu,
            1,
        );
        assert_eq!(outu[0], 0);
        assert_eq!(outu[2], u16::MAX);
        assert!((outu[1] as i32 - 32768).abs() <= 1);
    }

    #[test]
    fn play_command_resets_at_end() {
        let mut st = EngineState {
            buffers: bufs(None, Some(vec![0.1; 10])),
            pos: 10,
            ..EngineState::default()
        };
        cmd_play(&mut st, SRC_SYNTH);
        assert!(st.playing);
        assert_eq!(st.pos, 0);
        // 无缓冲时不播放
        st.buffers = bufs(None, None);
        cmd_play(&mut st, SRC_SYNTH);
        assert!(!st.playing);
        // 播放中途切换源保持位置
        st.buffers = bufs(Some(vec![0.1; 10]), Some(vec![0.2; 10]));
        cmd_play(&mut st, SRC_ORIG);
        st.pos = 5;
        st.source = SRC_SYNTH;
        assert_eq!(st.pos, 5);
        cmd_stop(&mut st);
        assert_eq!(st.pos, 0);
        assert!(!st.playing);
        st.rate = 48000;
        cmd_seek(&mut st, 0.5);
        assert_eq!(st.pos, 24000);
        cmd_seek(&mut st, -3.0);
        assert_eq!(st.pos, 0);
    }
}
