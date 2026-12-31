//! 自绘图表：波形叠加、频谱叠加、损失曲线、可编辑包络/频率曲线。
//!
//! 全部基于 `egui::Painter`，无额外绘图依赖；波形包络按像素列缓存，
//! 仅在数据或宽度变化时重算。曲线编辑支持横向滚动（满档 41 点）。

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};
use tinysfx_core::SAMPLE_RATE;

use crate::theme;

const PAD: f32 = 8.0;

// ---- 波形包络缓存 ----

#[derive(Default)]
pub struct WaveCache {
    key: (usize, usize, u32),
    cols: Vec<(f32, f32)>,
}

impl WaveCache {
    /// 每像素列的 (min, max)。
    pub fn cols(&mut self, samples: &[f32], width_px: u32) -> &[(f32, f32)] {
        let key = (samples.as_ptr() as usize, samples.len(), width_px);
        if self.key != key || self.cols.len() != width_px as usize {
            self.cols = envelope(samples, width_px);
            self.key = key;
        }
        &self.cols
    }
}

fn envelope(samples: &[f32], width_px: u32) -> Vec<(f32, f32)> {
    let w = width_px.max(1) as usize;
    let n = samples.len();
    let mut cols = vec![(f32::MAX, f32::MIN); w];
    if n == 0 {
        return vec![(0.0, 0.0); w];
    }
    for (i, &s) in samples.iter().enumerate() {
        let c = (i * w / n).min(w - 1);
        cols[c].0 = cols[c].0.min(s);
        cols[c].1 = cols[c].1.max(s);
    }
    // 样本数少于列数时，用最近样本填补空列。
    for (c, col) in cols.iter_mut().enumerate() {
        if col.0 > col.1 {
            let s = samples[(c * n / w).min(n - 1)];
            *col = (s, s);
        }
    }
    cols
}

/// 序列在时间轴上应占的宽度比例（自身时长 / timeline，钳制到 0..1）。
fn series_frac(samples_len: usize, timeline: f32) -> f32 {
    if timeline > 0.0 {
        let dur = samples_len as f32 / SAMPLE_RATE as f32;
        (dur / timeline).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

// ---- 波形叠加 ----

pub struct WaveformView<'a> {
    pub orig: Option<&'a [f32]>,
    pub synth: Option<&'a [f32]>,
    /// 时间轴总长（秒）。
    pub timeline: f32,
    /// 播放头（秒）。
    pub playhead: f32,
    pub height: f32,
}

/// 绘制波形；点击/拖动返回 seek 秒数。
pub fn waveform(
    ui: &mut Ui,
    cache_orig: &mut WaveCache,
    cache_synth: &mut WaveCache,
    v: WaveformView<'_>,
) -> Option<f32> {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, v.height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(6), theme::BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink2(Vec2::new(PAD, PAD + 6.0));
    let mid_y = inner.center().y;
    let amp_h = inner.height() * 0.5;

    // 中线
    painter.hline(inner.x_range(), mid_y, Stroke::new(1.0, theme::BORDER));

    // 各序列按自身时长 / timeline 比例占据宽度（长度不同时不拉伸对齐）。
    let draw_series = |samples: &[f32], cache: &mut WaveCache, color: Color32| {
        let frac = series_frac(samples.len(), v.timeline);
        let series_w = (inner.width() * frac).max(1.0) as u32;
        let cols = cache.cols(samples, series_w);
        for (c, &(lo, hi)) in cols.iter().enumerate() {
            let x = inner.left() + c as f32 + 0.5;
            let y0 = mid_y - hi.clamp(-1.0, 1.0) * amp_h;
            let y1 = mid_y - lo.clamp(-1.0, 1.0) * amp_h;
            painter.line_segment(
                [Pos2::new(x, y0), Pos2::new(x, y1.max(y0 + 0.5))],
                Stroke::new(1.0, color),
            );
        }
    };
    if let Some(o) = v.orig {
        draw_series(o, cache_orig, theme::ORIG.gamma_multiply(0.85));
    }
    if let Some(s) = v.synth {
        draw_series(s, cache_synth, theme::SYNTH.gamma_multiply(0.9));
    }

    if v.orig.is_none() && v.synth.is_none() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Import a WAV or patch to begin",
            FontId::proportional(12.0),
            theme::FAINT,
        );
    }

    // 播放头
    if v.timeline > 0.0 {
        let frac = (v.playhead / v.timeline).clamp(0.0, 1.0);
        let x = inner.left() + frac * inner.width();
        painter.line_segment(
            [
                Pos2::new(x, inner.top() - 4.0),
                Pos2::new(x, inner.bottom() + 4.0),
            ],
            Stroke::new(1.25, theme::TEXT),
        );
        painter.circle_filled(Pos2::new(x, inner.top() - 4.0), 2.5, theme::TEXT);
    }

    // 时间刻度
    if v.timeline > 0.0 {
        for (frac, anchor) in [
            (0.0, Align2::LEFT_BOTTOM),
            (0.5, Align2::CENTER_BOTTOM),
            (1.0, Align2::RIGHT_BOTTOM),
        ] {
            painter.text(
                Pos2::new(inner.left() + frac * inner.width(), rect.bottom() - 2.0),
                anchor,
                crate::util::fmt_secs(v.timeline * frac),
                FontId::proportional(9.0),
                theme::FAINT,
            );
        }
    }

    let mut seek = None;
    if (resp.clicked() || resp.dragged())
        && v.timeline > 0.0
        && let Some(pos) = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|p| rect.contains(*p))
    {
        let frac = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
        seek = Some(frac * v.timeline);
    }
    resp.on_hover_text("Click / drag to seek");
    seek
}

// ---- 频谱叠加 ----

const SPEC_FMIN: f32 = 20.0;
const SPEC_FMAX: f32 = 12000.0;
const SPEC_DB_MIN: f32 = -100.0;

fn freq_to_x(f: f32, inner: Rect) -> f32 {
    let ln =
        (f.clamp(SPEC_FMIN, SPEC_FMAX).ln() - SPEC_FMIN.ln()) / (SPEC_FMAX.ln() - SPEC_FMIN.ln());
    inner.left() + ln * inner.width()
}

fn x_to_freq(x: f32, inner: Rect) -> f32 {
    let t = ((x - inner.left()) / inner.width()).clamp(0.0, 1.0);
    (SPEC_FMIN.ln() + t * (SPEC_FMAX.ln() - SPEC_FMIN.ln())).exp()
}

fn db_to_y(db: f32, inner: Rect) -> f32 {
    let t = (db.clamp(SPEC_DB_MIN, 0.0) - SPEC_DB_MIN) / (0.0 - SPEC_DB_MIN);
    inner.bottom() - t * inner.height()
}

/// 绘制频谱叠加（dBFS，时间平均）。
pub fn spectrum(ui: &mut Ui, orig: Option<&[f32]>, synth: Option<&[f32]>, height: f32) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(6), theme::BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(Vec2::new(PAD + 16.0, PAD + 8.0));

    // 网格：频率（对数轴）
    for (f, label) in [
        (50.0, "50"),
        (100.0, "100"),
        (200.0, "200"),
        (500.0, "500"),
        (1000.0, "1k"),
        (2000.0, "2k"),
        (5000.0, "5k"),
        (10000.0, "10k"),
    ] {
        let x = freq_to_x(f, inner);
        painter.vline(
            x,
            inner.y_range(),
            Stroke::new(1.0, theme::BORDER.gamma_multiply(0.5)),
        );
        painter.text(
            Pos2::new(x, rect.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            label,
            FontId::proportional(9.0),
            theme::FAINT,
        );
    }
    // 网格：dB
    for db in [0.0, -20.0, -40.0, -60.0, -80.0, -100.0] {
        let y = db_to_y(db, inner);
        painter.hline(
            inner.x_range(),
            y,
            Stroke::new(1.0, theme::BORDER.gamma_multiply(0.5)),
        );
        painter.text(
            Pos2::new(rect.left() + 3.0, y),
            Align2::LEFT_CENTER,
            format!("{db:.0}"),
            FontId::proportional(9.0),
            theme::FAINT,
        );
    }

    let bin_hz = SAMPLE_RATE as f32 / 2048.0;
    let draw_spec = |spec: &[f32], color: Color32| {
        let pts: Vec<Pos2> = spec
            .iter()
            .enumerate()
            .skip(1) // DC
            .filter_map(|(k, &db)| {
                let f = k as f32 * bin_hz;
                if f < SPEC_FMIN || f > SPEC_FMAX || !db.is_finite() {
                    return None;
                }
                Some(Pos2::new(freq_to_x(f, inner), db_to_y(db, inner)))
            })
            .collect();
        if pts.len() >= 2 {
            painter.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
        }
    };
    if let Some(o) = orig {
        draw_spec(o, theme::ORIG);
    }
    if let Some(s) = synth {
        draw_spec(s, theme::SYNTH);
    }

    if orig.is_none() && synth.is_none() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Spectrum appears after loading / synthesis",
            FontId::proportional(12.0),
            theme::FAINT,
        );
    }

    // 悬停读数
    if resp.hovered()
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        && inner.contains(pos)
    {
        let f = x_to_freq(pos.x, inner);
        let bin = ((f / bin_hz).round() as usize).clamp(1, 1024);
        painter.vline(pos.x, inner.y_range(), Stroke::new(1.0, theme::FAINT));
        let fmt_db = |s: Option<&[f32]>| {
            s.and_then(|s| s.get(bin))
                .map(|db| format!("{db:.1}"))
                .unwrap_or_else(|| "—".into())
        };
        let label = if f >= 1000.0 {
            format!("{:.2} kHz", f / 1000.0)
        } else {
            format!("{f:.0} Hz")
        };
        let text = format!("{label}   A {} dB   B {} dB", fmt_db(orig), fmt_db(synth));
        let font = FontId::monospace(10.5);
        let galley = painter.layout_no_wrap(text, font, theme::TEXT);
        let box_rect = Rect::from_min_size(
            Pos2::new(rect.right() - galley.size().x - 14.0, rect.top() + 5.0),
            galley.size() + Vec2::new(10.0, 6.0),
        );
        painter.rect_filled(
            box_rect,
            CornerRadius::same(4),
            theme::CARD_HI.gamma_multiply(0.95),
        );
        painter.galley(box_rect.min + Vec2::new(5.0, 3.0), galley, theme::TEXT);
    }
}

// ---- 损失曲线 ----

pub fn loss_plot(ui: &mut Ui, history: &[(usize, f32)], total_iters: usize, height: f32) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(6), theme::BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    if history.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Run analysis to see the loss curve",
            FontId::proportional(12.0),
            theme::FAINT,
        );
        return;
    }

    let inner = rect.shrink2(Vec2::new(PAD + 24.0, PAD + 6.0));
    let xmax = total_iters
        .max(history.last().map(|(it, _)| *it).unwrap_or(0))
        .max(1) as f32;
    let mut ymin = f32::MAX;
    let mut ymax = f32::MIN;
    for (_, l) in history {
        if l.is_finite() {
            ymin = ymin.min(*l);
            ymax = ymax.max(*l);
        }
    }
    if ymin > ymax {
        ymin = 0.0;
        ymax = 1.0;
    }
    if (ymax - ymin).abs() < 1e-12 {
        let pad = ymax.abs().max(1.0) * 0.1;
        ymin -= pad;
        ymax += pad;
    } else {
        let pad = (ymax - ymin) * 0.08;
        ymin -= pad;
        ymax += pad;
    }

    let x_of = |it: usize| inner.left() + (it as f32 / xmax) * inner.width();
    let y_of = |l: f32| inner.bottom() - ((l - ymin) / (ymax - ymin)) * inner.height();

    // 网格
    for i in 0..=4 {
        let t = i as f32 / 4.0;
        let y = inner.bottom() - t * inner.height();
        let val = ymin + t * (ymax - ymin);
        painter.hline(
            inner.x_range(),
            y,
            Stroke::new(1.0, theme::BORDER.gamma_multiply(0.5)),
        );
        painter.text(
            Pos2::new(rect.left() + 3.0, y),
            Align2::LEFT_CENTER,
            crate::util::fmt_loss(val),
            FontId::proportional(8.5),
            theme::FAINT,
        );
    }
    for (frac, anchor) in [
        (0.0, Align2::LEFT_TOP),
        (0.5, Align2::CENTER_TOP),
        (1.0, Align2::RIGHT_TOP),
    ] {
        painter.text(
            Pos2::new(inner.left() + frac * inner.width(), inner.bottom() + 2.0),
            anchor,
            format!("{}", (xmax * frac) as usize),
            FontId::proportional(9.0),
            theme::FAINT,
        );
    }

    let pts: Vec<Pos2> = history
        .iter()
        .filter(|(_, l)| l.is_finite())
        .map(|&(it, l)| Pos2::new(x_of(it), y_of(l)))
        .collect();
    if pts.len() >= 2 {
        painter.add(egui::Shape::line(
            pts.clone(),
            Stroke::new(1.75, theme::LOSS),
        ));
    }
    if let Some(&last) = pts.last() {
        painter.circle_filled(last, 3.0, theme::LOSS);
    }

    // 悬停读数
    if resp.hovered()
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        && inner.contains(pos)
        && let Some(&(it, l)) = history.iter().min_by(|a, b| {
            let da = (x_of(a.0) - pos.x).abs();
            let db = (x_of(b.0) - pos.x).abs();
            da.total_cmp(&db)
        })
    {
        painter.vline(x_of(it), inner.y_range(), Stroke::new(1.0, theme::FAINT));
        painter.circle_filled(Pos2::new(x_of(it), y_of(l)), 3.5, theme::TEXT);
        let text = format!("iter {it} · loss {}", crate::util::fmt_loss(l));
        let font = FontId::monospace(10.5);
        let galley = painter.layout_no_wrap(text, font, theme::TEXT);
        let box_rect = Rect::from_min_size(
            Pos2::new(rect.right() - galley.size().x - 14.0, rect.top() + 5.0),
            galley.size() + Vec2::new(10.0, 6.0),
        );
        painter.rect_filled(
            box_rect,
            CornerRadius::same(4),
            theme::CARD_HI.gamma_multiply(0.95),
        );
        painter.galley(box_rect.min + Vec2::new(5.0, 3.0), galley, theme::TEXT);
    }
}

// ---- 曲线编辑器 ----

pub struct CurveEdit<'a> {
    pub values: &'a mut Vec<f32>,
    pub range: (f32, f32),
    pub log_y: bool,
    pub color: Color32,
    pub height: f32,
    /// 整段时长（秒），用于提示节点时间。
    pub duration: f32,
    pub unit: &'static str,
}

/// 固定时间节点的曲线编辑：纵向拖动改值；点数多时横向滚动。
/// 返回是否发生修改。
pub fn curve_editor(ui: &mut Ui, id_salt: &str, e: CurveEdit<'_>) -> bool {
    let n = e.values.len();
    if n < 2 {
        theme::hint(ui, "curve needs >= 2 points");
        return false;
    }
    let min_spacing = 16.0;
    let inner_w = ui.available_width().max(n as f32 * min_spacing + 2.0 * PAD);
    let height = e.height;
    let mut changed = false;

    egui::ScrollArea::horizontal()
        .id_salt(id_salt)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(inner_w, height), Sense::click_and_drag());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::same(6), theme::BG);
            painter.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, theme::BORDER),
                egui::StrokeKind::Inside,
            );
            let inner = rect.shrink2(Vec2::new(PAD, PAD));
            let (lo, hi) = e.range;

            let y_of = |v: f32| -> f32 {
                let t = if e.log_y {
                    let v = v.max(lo).max(1e-6);
                    (v.ln() - lo.ln()) / (hi.ln() - lo.ln())
                } else {
                    (v - lo) / (hi - lo)
                };
                inner.bottom() - t.clamp(0.0, 1.0) * inner.height()
            };
            let x_of = |i: usize| -> f32 {
                let u = i as f32 / (n - 1) as f32;
                inner.left() + u * u * inner.width()
            };

            // 横向网格（4 条）与 y 轴标注
            for i in 0..=4 {
                let t = i as f32 / 4.0;
                let y = inner.bottom() - t * inner.height();
                painter.hline(
                    inner.x_range(),
                    y,
                    Stroke::new(1.0, theme::BORDER.gamma_multiply(0.5)),
                );
                let val = if e.log_y {
                    (lo.ln() + t * (hi.ln() - lo.ln())).exp()
                } else {
                    lo + t * (hi - lo)
                };
                let label = if hi > 100.0 {
                    format!("{val:.0}")
                } else {
                    format!("{val:.2}")
                };
                painter.text(
                    Pos2::new(rect.left() + 2.0, y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(8.0),
                    theme::FAINT,
                );
            }

            // 折线 + 节点
            let pts: Vec<Pos2> = (0..n)
                .map(|i| Pos2::new(x_of(i), y_of(e.values[i])))
                .collect();
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new(1.5, e.color.gamma_multiply(0.9)),
            ));

            // 交互：就近节点，纵向设值
            let mut active: Option<usize> = None;
            if (resp.clicked() || resp.dragged())
                && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && rect.contains(pos)
            {
                let nearest = (0..n)
                    .min_by(|&a, &b| {
                        let da = (x_of(a) - pos.x).abs();
                        let db = (x_of(b) - pos.x).abs();
                        da.total_cmp(&db)
                    })
                    .unwrap();
                let t = ((inner.bottom() - pos.y) / inner.height()).clamp(0.0, 1.0);
                let v = if e.log_y {
                    (lo.ln() + t * (hi.ln() - lo.ln())).exp()
                } else {
                    lo + t * (hi - lo)
                };
                let v = v.clamp(lo, hi);
                if (e.values[nearest] - v).abs() > f32::EPSILON {
                    e.values[nearest] = v;
                    changed = true;
                }
                active = Some(nearest);
            }

            let hover_pos = ui.input(|i| i.pointer.interact_pos());
            for (i, p) in pts.iter().enumerate() {
                let is_active = active == Some(i);
                let is_hover =
                    !is_active && hover_pos.map(|h| h.distance(*p) < 8.0).unwrap_or(false);
                let r = if is_active || is_hover { 4.0 } else { 2.75 };
                painter.circle_filled(*p, r, e.color);
                if is_active || is_hover {
                    painter.circle_stroke(*p, r + 2.0, Stroke::new(1.0, theme::TEXT));
                    let t = (i as f32 / (n - 1) as f32).powi(2) * e.duration;
                    let text = format!("#{}  t={:.3}s  {:.2}{}", i, t, e.values[i], e.unit);
                    let font = FontId::monospace(10.0);
                    let galley = painter.layout_no_wrap(text, font, theme::TEXT);
                    let box_rect = Rect::from_min_size(
                        Pos2::new(
                            (p.x + 8.0).min(rect.right() - galley.size().x - 12.0),
                            (p.y - 22.0).max(rect.top() + 2.0),
                        ),
                        galley.size() + Vec2::new(8.0, 4.0),
                    );
                    painter.rect_filled(
                        box_rect,
                        CornerRadius::same(4),
                        theme::CARD_HI.gamma_multiply(0.95),
                    );
                    painter.galley(box_rect.min + Vec2::new(4.0, 2.0), galley, theme::TEXT);
                }
            }
            resp.on_hover_text("Drag vertically to edit the nearest point");
        });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_covers_range() {
        let samples: Vec<f32> = (0..1000).map(|i| (i as f32 / 500.0 - 1.0).sin()).collect();
        let cols = envelope(&samples, 100);
        assert_eq!(cols.len(), 100);
        let global_min = samples.iter().cloned().fold(f32::MAX, f32::min);
        let global_max = samples.iter().cloned().fold(f32::MIN, f32::max);
        let env_min = cols.iter().map(|c| c.0).fold(f32::MAX, f32::min);
        let env_max = cols.iter().map(|c| c.1).fold(f32::MIN, f32::max);
        assert!((env_min - global_min).abs() < 1e-6);
        assert!((env_max - global_max).abs() < 1e-6);
        assert!(cols.iter().all(|&(lo, hi)| lo <= hi));
    }

    #[test]
    fn envelope_sparse_and_empty() {
        let cols = envelope(&[0.5], 10);
        assert_eq!(cols.len(), 10);
        assert!(cols.iter().all(|&(lo, hi)| lo == 0.5 && hi == 0.5));
        let cols = envelope(&[], 10);
        assert!(cols.iter().all(|&(lo, hi)| lo == 0.0 && hi == 0.0));
    }

    #[test]
    fn envelope_cache_reuses_and_invalidates() {
        let mut cache = WaveCache::default();
        let a = vec![0.1f32; 100];
        let ptr = {
            let cols = cache.cols(&a, 50);
            assert_eq!(cols.len(), 50);
            cols.as_ptr()
        };
        // 相同数据相同宽度：复用
        let again = cache.cols(&a, 50).as_ptr();
        assert_eq!(ptr, again);
        // 宽度变化：重算
        let wider = cache.cols(&a, 80);
        assert_eq!(wider.len(), 80);
        // 数据变化：重算
        let b = vec![0.9f32; 100];
        let cols = cache.cols(&b, 80);
        assert!(cols.iter().all(|&(lo, hi)| lo == 0.9 && hi == 0.9));
    }

    #[test]
    fn series_frac_proportional_to_timeline() {
        // 1 s 序列在 2 s 时间轴上占一半；等长占满；超长钳制；无时间轴占满。
        let one_sec = SAMPLE_RATE as usize;
        assert!((series_frac(one_sec, 2.0) - 0.5).abs() < 1e-6);
        assert!((series_frac(one_sec, 1.0) - 1.0).abs() < 1e-6);
        assert_eq!(series_frac(one_sec * 3, 1.0), 1.0);
        assert_eq!(series_frac(one_sec, 0.0), 1.0);
        assert_eq!(series_frac(0, 2.0), 0.0);
    }

    #[test]
    fn freq_axis_mapping_roundtrip() {
        let inner = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(400.0, 100.0));
        for f in [20.0f32, 100.0, 440.0, 1000.0, 5000.0, 12000.0] {
            let x = freq_to_x(f, inner);
            let back = x_to_freq(x, inner);
            assert!((back - f).abs() / f < 0.01, "{f} -> {back}");
        }
        assert!(freq_to_x(20.0, inner) < freq_to_x(12000.0, inner));
    }
}
