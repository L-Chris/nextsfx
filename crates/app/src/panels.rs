//! 主界面：顶栏、左侧导入/分析/导出、中部图表、右侧参数编辑、底部播放与统计。

use std::sync::Arc;

use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, Ui, Vec2};
use tinysfx_core::Budget;

use crate::audio::{SRC_ORIG, SRC_SYNTH};
use crate::plots::{self, CurveEdit, WaveformView};
use crate::state::{AppState, EditorTab, StatusKind};
use crate::theme::{self, BAD, GOOD, MUTED, ORIG, SYNTH, TEXT};
use crate::util;
use crate::workers::SaveKind;

const NARROW_WIDTH: f32 = 1080.0;

pub fn render(ui: &mut Ui, app: &mut AppState) {
    let wide = ui.ctx().viewport_rect().width() >= NARROW_WIDTH;

    egui::Panel::top("nextsfx-top")
        .frame(panel_frame())
        .show(ui, |ui| top_bar(ui, app, wide));
    egui::Panel::bottom("nextsfx-bottom")
        .frame(panel_frame())
        .show(ui, |ui| bottom_bar(ui, app));
    if wide || app.left_open {
        egui::Panel::left("nextsfx-left")
            .exact_size(252.0)
            .resizable(false)
            .frame(panel_frame())
            .show(ui, |ui| left_panel(ui, app));
    }
    if wide || app.right_open {
        egui::Panel::right("nextsfx-right")
            .exact_size(318.0)
            .resizable(false)
            .frame(panel_frame())
            .show(ui, |ui| right_panel(ui, app));
    }
    egui::CentralPanel::no_frame()
        .frame(Frame::new().fill(theme::BG).inner_margin(Margin::same(10)))
        .show(ui, |ui| center_panel(ui, app));
}

fn panel_frame() -> Frame {
    Frame::new()
        .fill(theme::PANEL)
        .inner_margin(Margin::symmetric(12, 8))
}

// ---- 顶栏 ----

fn top_bar(ui: &mut Ui, app: &mut AppState, wide: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("nextsfx").size(16.0).strong().color(TEXT));
        ui.label(
            RichText::new("TINY SFX INVERSE STUDIO")
                .size(9.0)
                .color(theme::FAINT),
        );
        ui.separator();
        if let Some(r) = &app.reference {
            ui.label(
                RichText::new(format!("A: {}", r.name))
                    .size(12.0)
                    .color(ORIG),
            );
        }
        if let Some((name, _, _)) = &app.patch_source {
            ui.label(
                RichText::new(format!("patch: {name}"))
                    .size(12.0)
                    .color(SYNTH),
            );
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // 音频设备状态
            let (dot, tip) = match &app.audio_status {
                crate::audio::AudioStatus::Ready {
                    name,
                    rate,
                    channels,
                } => (
                    GOOD,
                    format!("{name} · {:.1} kHz · {channels} ch", *rate as f32 / 1000.0),
                ),
                crate::audio::AudioStatus::Starting => (MUTED, "Opening audio device…".into()),
                crate::audio::AudioStatus::Unavailable(e) => (BAD, format!("No audio: {e}")),
            };
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.5, dot);
            resp.on_hover_text(tip);

            if !wide {
                if theme::toggle_button(ui, "Editor", app.right_open, true).clicked() {
                    app.right_open = !app.right_open;
                }
                if theme::toggle_button(ui, "Source", app.left_open, true).clicked() {
                    app.left_open = !app.left_open;
                }
            }

            if let Some(s) = &app.status {
                let color = match s.kind {
                    StatusKind::Info => MUTED,
                    StatusKind::Good => GOOD,
                    StatusKind::Bad => BAD,
                };
                ui.label(RichText::new(s.text.as_str()).size(11.5).color(color));
            }
        });
    });
}

// ---- 左侧 ----

fn left_panel(ui: &mut Ui, app: &mut AppState) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            theme::section(ui, "Source");
            if theme::primary_button(ui, "Import file…", true)
                .on_hover_text("WAV / .sfx / JSON (Ctrl+O)")
                .clicked()
            {
                app.open_dialog();
            }
            theme::hint(ui, "…or drop a file anywhere in the window");
            ui.add_space(4.0);
            if let Some(r) = &app.reference {
                theme::card_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new(r.name.as_str())
                            .size(12.5)
                            .color(ORIG)
                            .strong(),
                    );
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        theme::stat(ui, "length", &util::fmt_secs(r.duration()), TEXT);
                        theme::stat(ui, "size", &util::human_bytes(r.file_bytes), TEXT);
                        theme::stat(ui, "format", "24 kHz mono", MUTED);
                    });
                });
            } else {
                theme::hint(ui, "No reference loaded — synthesis & editing still work.");
            }

            if !app.sample_files.is_empty() {
                ui.add_space(6.0);
                theme::section(ui, "Test samples");
                let current = app.reference.as_ref().map(|r| r.path.clone());
                let files = app.sample_files.clone();
                for path in &files {
                    let stem = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let is_current = current.as_ref() == Some(path);
                    let label = RichText::new(format!("{stem}.wav"))
                        .size(12.0)
                        .color(if is_current { ORIG } else { TEXT });
                    if ui
                        .add_sized(
                            [ui.available_width(), 22.0],
                            egui::Button::new(label).fill(if is_current {
                                theme::CARD_HI
                            } else {
                                Color32::TRANSPARENT
                            }),
                        )
                        .on_hover_text(path.display().to_string())
                        .clicked()
                    {
                        app.begin_load(path.clone());
                    }
                }
            }

            ui.add_space(6.0);
            theme::section(ui, "Analysis");
            let running = app.analysis_running();
            budget_picker(ui, app, running);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Iterations").size(12.0).color(MUTED));
                ui.add_enabled(
                    !running,
                    egui::DragValue::new(&mut app.iterations_setting)
                        .range(10..=5000)
                        .speed(10),
                );
            });
            ui.add_space(4.0);
            let can_analyze = app.reference.is_some() && !running && !app.load_inflight;
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Analyze", can_analyze)
                    .on_hover_text("Fit the reference with the selected budget")
                    .clicked()
                {
                    app.start_analysis();
                }
                if theme::danger_button(ui, "Stop", running)
                    .on_hover_text("Cancel and keep the best so far (Esc)")
                    .clicked()
                {
                    app.stop_analysis();
                }
            });
            if let Some(a) = &app.analysis {
                ui.add_space(4.0);
                let it = a.best.as_ref().map(|p| p.iteration).unwrap_or(0);
                ui.add(
                    egui::ProgressBar::new(a.fraction())
                        .text(format!("iter {it} / {}", a.iterations)),
                );
                ui.horizontal(|ui| {
                    if let Some(b) = &a.best {
                        theme::stat(ui, "best loss", &util::fmt_loss(b.loss), theme::LOSS);
                    }
                    theme::stat(
                        ui,
                        "elapsed",
                        &format!("{:.1} s", a.elapsed().as_secs_f32()),
                        TEXT,
                    );
                    if a.running {
                        ui.spinner();
                    }
                });
                if let Some(e) = &a.error {
                    ui.label(RichText::new(e.as_str()).size(11.0).color(BAD));
                }
            }

            ui.add_space(6.0);
            theme::section(ui, "Export");
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Save .sfx", true)
                    .on_hover_text("Quantized binary patch (Ctrl+S)")
                    .clicked()
                {
                    app.export_dialog(SaveKind::Sfx);
                }
                if theme::primary_button(ui, "Save JSON", true)
                    .on_hover_text("Human-readable patch")
                    .clicked()
                {
                    app.export_dialog(SaveKind::Json);
                }
            });
            theme::hint(
                ui,
                &format!(
                    "patch {} / {} B budget",
                    app.encoded_len,
                    app.patch.budget.bytes()
                ),
            );

            ui.add_space(6.0);
            theme::section(ui, "Shortcuts");
            for line in [
                "Space  play / pause",
                "A / B  play original / synth",
                "L  loop · S  stop · Esc  cancel",
                "Ctrl+O  open · Ctrl+S  export .sfx",
            ] {
                theme::hint(ui, line);
            }
        });
}

fn budget_picker(ui: &mut Ui, app: &mut AppState, disabled: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let w = (ui.available_width() - 8.0) / 3.0;
        for b in [Budget::B256, Budget::K1, Budget::K4] {
            let selected = app.patch.budget == b;
            let fill = if selected {
                theme::ACCENT
            } else {
                theme::CARD_HI
            };
            let color = if selected { Color32::WHITE } else { TEXT };
            let (mt, mn, pts) = b.limits();
            let resp = ui
                .add_enabled(
                    !disabled,
                    egui::Button::new(
                        RichText::new(format!("{} B", b.bytes()))
                            .size(12.0)
                            .color(color)
                            .strong(),
                    )
                    .fill(fill)
                    .min_size(Vec2::new(w, 24.0)),
                )
                .on_hover_text(format!(
                    "{b:?}: <= {mt} tones, <= {mn} noises, {pts} curve points"
                ));
            if resp.clicked() {
                app.set_budget(b);
            }
        }
    });
}

// ---- 中部图表 ----

fn center_panel(ui: &mut Ui, app: &mut AppState) {
    // 先克隆 Arc，避免与缓存的可变借用冲突。
    let orig_samples: Option<Arc<Vec<f32>>> = app.reference.as_ref().map(|r| r.samples.clone());
    let synth_samples: Option<Arc<Vec<f32>>> = app.synth.as_ref().map(|s| s.samples.clone());
    let orig_spec: Option<Arc<Vec<f32>>> = app.reference.as_ref().map(|r| r.spectrum.clone());
    let synth_spec: Option<Arc<Vec<f32>>> = app.synth.as_ref().map(|s| s.spectrum.clone());
    let timeline = app.timeline_duration();
    let playhead = app.pos_secs;
    let history = app
        .analysis
        .as_ref()
        .map(|a| a.history.clone())
        .unwrap_or_default();
    let total_iters = app
        .analysis
        .as_ref()
        .map(|a| a.iterations)
        .unwrap_or(app.iterations_setting);
    let best_loss = app
        .analysis
        .as_ref()
        .and_then(|a| a.best.as_ref().map(|b| b.loss))
        .or(app.synth.as_ref().and_then(|s| s.loss));

    // ScrollArea 内 available_height 可能为无限：先在外部取实际可用高度，
    // 再扣除 3 张卡片的边框内边距（3×20）、标题行（3×~24）与卡片间距（2×6）。
    let avail = ui.available_height();
    let chart_budget = if avail.is_finite() {
        (avail - 150.0).max(300.0)
    } else {
        480.0
    };
    let wave_h = (chart_budget * 0.36).max(110.0);
    let spec_h = (chart_budget * 0.36).max(110.0);
    let loss_h = (chart_budget * 0.28).max(90.0);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            theme::card_frame().show(ui, |ui| {
                chart_header(ui, "Waveform", |ui| {
                    theme::legend(ui, ORIG, "A original");
                    theme::legend(ui, SYNTH, "B synth");
                });
                let seek = plots::waveform(
                    ui,
                    &mut app.wave_cache_orig,
                    &mut app.wave_cache_synth,
                    WaveformView {
                        orig: orig_samples.as_deref().map(|v| v.as_slice()),
                        synth: synth_samples.as_deref().map(|v| v.as_slice()),
                        timeline,
                        playhead,
                        height: wave_h,
                    },
                );
                if let Some(secs) = seek {
                    app.seek(secs);
                }
            });
            ui.add_space(6.0);

            theme::card_frame().show(ui, |ui| {
                chart_header(ui, "Spectrum · dBFS avg", |ui| {
                    theme::legend(ui, ORIG, "A");
                    theme::legend(ui, SYNTH, "B");
                });
                plots::spectrum(
                    ui,
                    orig_spec.as_deref().map(|v| v.as_slice()),
                    synth_spec.as_deref().map(|v| v.as_slice()),
                    spec_h,
                );
            });
            ui.add_space(6.0);

            theme::card_frame().show(ui, |ui| {
                chart_header(ui, "Fit loss", |ui| {
                    if let Some(l) = best_loss {
                        ui.label(
                            RichText::new(format!("best {}", util::fmt_loss(l)))
                                .monospace()
                                .size(11.5)
                                .color(theme::LOSS),
                        );
                    }
                    theme::legend(ui, theme::LOSS, "history best");
                });
                plots::loss_plot(ui, &history, total_iters, loss_h);
            });
        });
}

fn chart_header(ui: &mut Ui, title: &str, extras: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(12.0).strong().color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.horizontal(|ui| extras(ui));
        });
    });
    ui.add_space(3.0);
}

// ---- 右侧参数编辑 ----

fn right_panel(ui: &mut Ui, app: &mut AppState) {
    let disabled = app.analysis_running();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if disabled {
                ui.label(
                    RichText::new("Analysis running — stop to edit. Auditioning the current best.")
                        .size(11.0)
                        .color(SYNTH),
                );
                ui.add_space(4.0);
            }
            ui.add_enabled_ui(!disabled, |ui| {
                global_section(ui, app);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let tones_n = app.patch.tones.len();
                    let noises_n = app.patch.noises.len();
                    if ui
                        .selectable_label(
                            app.editor_tab == EditorTab::Tones,
                            format!("Tones ({tones_n})"),
                        )
                        .clicked()
                    {
                        app.editor_tab = EditorTab::Tones;
                    }
                    if ui
                        .selectable_label(
                            app.editor_tab == EditorTab::Noises,
                            format!("Noises ({noises_n})"),
                        )
                        .clicked()
                    {
                        app.editor_tab = EditorTab::Noises;
                    }
                });
                ui.add_space(4.0);
                match app.editor_tab {
                    EditorTab::Tones => tones_section(ui, app),
                    EditorTab::Noises => noises_section(ui, app),
                }
            });
        });
}

fn global_section(ui: &mut Ui, app: &mut AppState) {
    theme::section(ui, "Global");
    ui.horizontal(|ui| {
        ui.label(RichText::new("Seed").size(12.0).color(MUTED));
        let mut seed = app.patch.seed;
        if ui
            .add(egui::DragValue::new(&mut seed).speed(1))
            .on_hover_text("Noise seed (deterministic)")
            .changed()
        {
            let mut p = app.patch.clone();
            p.seed = seed;
            app.apply_edit(p);
        }
        if ui.small_button("Random").clicked() {
            app.randomize_seed();
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Duration").size(12.0).color(MUTED));
        let mut secs = app.duration_secs();
        if ui
            .add(
                egui::DragValue::new(&mut secs)
                    .range(util::MIN_SECS..=util::MAX_SECS)
                    .speed(0.01)
                    .fixed_decimals(2)
                    .suffix(" s"),
            )
            .changed()
        {
            app.set_duration_secs(secs);
        }
    });
    let (mt, mn, pts) = app.patch.budget.limits();
    theme::hint(
        ui,
        &format!(
            "{:?} budget · <= {mt} tones · <= {mn} noises · {pts} pts/curve",
            app.patch.budget
        ),
    );
}

fn tones_section(ui: &mut Ui, app: &mut AppState) {
    let max = app.patch.budget.limits().0;
    let n = app.patch.tones.len();
    app.sel_tone = app.sel_tone.min(n.saturating_sub(1));

    ui.horizontal(|ui| {
        if ui
            .add_enabled(n < max, egui::Button::new("Add tone"))
            .clicked()
        {
            let mut p = app.patch.clone();
            p.tones.push(util::new_tone(p.budget));
            app.sel_tone = p.tones.len() - 1;
            app.apply_edit(p);
        }
        if ui.add_enabled(n > 0, egui::Button::new("Remove")).clicked() && n > 0 {
            let mut p = app.patch.clone();
            p.tones.remove(app.sel_tone.min(p.tones.len() - 1));
            app.apply_edit(p);
        }
    });
    ui.add_space(2.0);
    for i in 0..n {
        let mean = app.patch.tones[i].freq.iter().sum::<f32>()
            / app.patch.tones[i].freq.len().max(1) as f32;
        if ui
            .selectable_label(app.sel_tone == i, format!("Tone {} · {mean:.0} Hz", i + 1))
            .clicked()
        {
            app.sel_tone = i;
        }
    }
    if n == 0 {
        theme::hint(ui, "No tones — add one to shape the pitch.");
        return;
    }
    ui.add_space(4.0);
    let sel = app.sel_tone;
    let duration = app.duration_secs();
    let mut p = app.patch.clone();

    ui.label(
        RichText::new("Frequency curve · Hz (log)")
            .size(11.5)
            .color(MUTED),
    );
    if plots::curve_editor(
        ui,
        &format!("tone-freq-{sel}"),
        CurveEdit {
            values: &mut p.tones[sel].freq,
            range: (util::FREQ_MIN, util::FREQ_MAX),
            log_y: true,
            color: theme::ACCENT_HI,
            height: 96.0,
            duration,
            unit: " Hz",
        },
    ) {
        app.apply_edit(p.clone());
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Amp envelope · 0..1").size(11.5).color(MUTED));
    if plots::curve_editor(
        ui,
        &format!("tone-amp-{sel}"),
        CurveEdit {
            values: &mut p.tones[sel].amp,
            range: (0.0, 1.0),
            log_y: false,
            color: SYNTH,
            height: 72.0,
            duration,
            unit: "",
        },
    ) {
        app.apply_edit(p.clone());
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Decay").size(12.0).color(MUTED));
        if ui
            .add(
                egui::DragValue::new(&mut p.tones[sel].decay)
                    .range(0.0..=util::DECAY_MAX)
                    .speed(0.5)
                    .fixed_decimals(1)
                    .suffix(" /s"),
            )
            .on_hover_text("Extra exp(-decay*t) envelope")
            .changed()
        {
            app.apply_edit(p.clone());
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Phase").size(12.0).color(MUTED));
        if ui
            .add(
                egui::DragValue::new(&mut p.tones[sel].phase)
                    .range(0.0..=std::f32::consts::TAU)
                    .speed(0.02)
                    .fixed_decimals(2)
                    .suffix(" rad"),
            )
            .changed()
        {
            app.apply_edit(p.clone());
        }
    });
}

fn noises_section(ui: &mut Ui, app: &mut AppState) {
    let max = app.patch.budget.limits().1;
    let n = app.patch.noises.len();
    app.sel_noise = app.sel_noise.min(n.saturating_sub(1));

    ui.horizontal(|ui| {
        if ui
            .add_enabled(n < max, egui::Button::new("Add noise"))
            .clicked()
        {
            let mut p = app.patch.clone();
            p.noises.push(util::new_noise(p.budget));
            app.sel_noise = p.noises.len() - 1;
            app.apply_edit(p);
        }
        if ui.add_enabled(n > 0, egui::Button::new("Remove")).clicked() && n > 0 {
            let mut p = app.patch.clone();
            p.noises.remove(app.sel_noise.min(p.noises.len() - 1));
            app.apply_edit(p);
        }
    });
    ui.add_space(2.0);
    for i in 0..n {
        let label = if app.patch.noises[i].center == 0.0 {
            format!("Noise {} · white", i + 1)
        } else {
            format!("Noise {} · {:.0} Hz", i + 1, app.patch.noises[i].center)
        };
        if ui.selectable_label(app.sel_noise == i, label).clicked() {
            app.sel_noise = i;
        }
    }
    if n == 0 {
        theme::hint(ui, "No noise layers — add one for breath / impact.");
        return;
    }
    ui.add_space(4.0);
    let sel = app.sel_noise;
    let duration = app.duration_secs();
    let mut p = app.patch.clone();

    let mut white = p.noises[sel].center == 0.0;
    if ui.checkbox(&mut white, "White noise").changed() {
        p.noises[sel].center = if white { 0.0 } else { 1000.0 };
        app.apply_edit(p.clone());
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Center").size(12.0).color(MUTED));
        if ui
            .add_enabled(
                !white,
                egui::DragValue::new(&mut p.noises[sel].center)
                    .range(util::FREQ_MIN..=util::FREQ_MAX)
                    .speed(10)
                    .fixed_decimals(0)
                    .suffix(" Hz"),
            )
            .changed()
        {
            app.apply_edit(p.clone());
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Bandwidth").size(12.0).color(MUTED));
        if ui
            .add_enabled(
                !white,
                egui::DragValue::new(&mut p.noises[sel].bandwidth)
                    .range(util::BW_MIN..=util::BW_MAX)
                    .speed(10)
                    .fixed_decimals(0)
                    .suffix(" Hz"),
            )
            .changed()
        {
            app.apply_edit(p.clone());
        }
    });
    ui.add_space(4.0);
    ui.label(RichText::new("Amp envelope · 0..1").size(11.5).color(MUTED));
    if plots::curve_editor(
        ui,
        &format!("noise-amp-{sel}"),
        CurveEdit {
            values: &mut p.noises[sel].amp,
            range: (0.0, 1.0),
            log_y: false,
            color: SYNTH,
            height: 72.0,
            duration,
            unit: "",
        },
    ) {
        app.apply_edit(p.clone());
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Decay").size(12.0).color(MUTED));
        if ui
            .add(
                egui::DragValue::new(&mut p.noises[sel].decay)
                    .range(0.0..=util::DECAY_MAX)
                    .speed(0.5)
                    .fixed_decimals(1)
                    .suffix(" /s"),
            )
            .changed()
        {
            app.apply_edit(p.clone());
        }
    });
}

// ---- 底部播放与统计 ----

fn bottom_bar(ui: &mut Ui, app: &mut AppState) {
    let ready = app.audio_ready();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let a_on = app.play_source == SRC_ORIG && app.playing;
        let b_on = app.play_source == SRC_SYNTH && app.playing;
        if theme::toggle_button(ui, "Play A", a_on, ready && app.source_available(SRC_ORIG))
            .on_hover_text("Play original (A)")
            .clicked()
        {
            app.play(SRC_ORIG);
        }
        if theme::toggle_button(ui, "Play B", b_on, ready && app.source_available(SRC_SYNTH))
            .on_hover_text("Play synth (B)")
            .clicked()
        {
            app.play(SRC_SYNTH);
        }
        if theme::toggle_button(
            ui,
            "A/B",
            false,
            ready && app.source_available(SRC_ORIG) && app.source_available(SRC_SYNTH),
        )
        .on_hover_text("Seamless source swap, keeps position")
        .clicked()
        {
            app.swap_ab();
        }
        if theme::toggle_button(
            ui,
            if app.playing { "Pause" } else { "Play" },
            app.playing,
            ready,
        )
        .on_hover_text("Space")
        .clicked()
        {
            app.toggle_play();
        }
        if theme::danger_button(ui, "Stop", ready)
            .on_hover_text("Stop and rewind (S)")
            .clicked()
        {
            app.stop();
        }
        if theme::toggle_button(ui, "Loop", app.looping, ready)
            .on_hover_text("Loop playback (L)")
            .clicked()
        {
            app.toggle_loop();
        }
        ui.separator();
        let dur = app.source_duration(app.play_source);
        ui.label(
            RichText::new(format!("{:.2} / {:.2} s", app.pos_secs.min(dur), dur))
                .monospace()
                .size(12.0)
                .color(TEXT),
        );
        ui.label(
            RichText::new(if app.play_source == SRC_ORIG {
                "A"
            } else {
                "B"
            })
            .size(11.0)
            .strong()
            .color(if app.play_source == SRC_ORIG {
                ORIG
            } else {
                SYNTH
            }),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match &app.audio_status {
                crate::audio::AudioStatus::Ready { name, rate, .. } => {
                    ui.label(
                        RichText::new(format!("{name} · {:.1} kHz", *rate as f32 / 1000.0))
                            .size(10.5)
                            .color(theme::FAINT),
                    );
                }
                crate::audio::AudioStatus::Starting => {
                    ui.label(RichText::new("audio…").size(10.5).color(theme::FAINT));
                }
                crate::audio::AudioStatus::Unavailable(_) => {
                    ui.label(
                        RichText::new("no audio device — editing/export still work")
                            .size(10.5)
                            .color(BAD),
                    );
                }
            }
        });
    });
    ui.add_space(5.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        theme::stat(ui, "duration", &util::fmt_secs(app.duration_secs()), TEXT);
        theme::stat(
            ui,
            "wav size",
            &app.reference
                .as_ref()
                .map(|r| util::human_bytes(r.file_bytes))
                .unwrap_or_else(|| "—".into()),
            TEXT,
        );
        theme::stat(ui, "sfx size", &format!("{} B", app.encoded_len), SYNTH);
        let ratio = app
            .reference
            .as_ref()
            .and_then(|r| util::compression_ratio(r.file_bytes, app.encoded_len));
        theme::stat(
            ui,
            "compression",
            &ratio
                .map(|x| format!("{x:.1}x"))
                .unwrap_or_else(|| "—".into()),
            GOOD,
        );
        theme::stat(
            ui,
            "loss",
            &app.synth
                .as_ref()
                .and_then(|s| s.loss)
                .map(util::fmt_loss)
                .unwrap_or_else(|| "—".into()),
            theme::LOSS,
        );
        theme::stat(
            ui,
            "synth time",
            &app.synth
                .as_ref()
                .map(|s| format!("{:.2} ms", s.synth_ms))
                .unwrap_or_else(|| "—".into()),
            TEXT,
        );
        if let Some(a) = &app.analysis {
            theme::stat(
                ui,
                "analysis",
                &format!("{:.1} s", a.elapsed().as_secs_f32()),
                TEXT,
            );
        }
    });
}
