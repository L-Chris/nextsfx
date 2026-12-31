//! 中文回退字体。
//!
//! egui 默认字体不含 CJK，而 `tinysfx-inverse` 的错误消息为中文。
//! 启动时在后台线程加载一个已知系统中文字体，安装为回退字体
//! （排在默认字体之后，仅补齐缺字），不阻塞 UI。
//!
//! epaint 0.36 使用 skrifa，原生支持 TTC 集合（`FontData` 默认 index=0），
//! 因此 .ttc 文件可直接喂给 `FontData::from_owned`。

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

/// 单个字体文件读入上限（常见 CJK 字体 < 40 MB）。
const MAX_FONT_BYTES: u64 = 64 << 20;

/// 后台安装 CJK 回退字体；成功或失败都不影响主界面。
pub fn install_cjk_fallback_async(ctx: egui::Context) {
    std::thread::Builder::new()
        .name("nextsfx-fonts".into())
        .spawn(move || {
            let Some(bytes) = find_cjk_font() else { return };
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "nextsfx_cjk".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("nextsfx_cjk".into());
            }
            ctx.set_fonts(fonts);
            ctx.request_repaint();
        })
        .ok();
}

/// 依次尝试系统常见中文字体，返回第一个可用文件内容。
pub fn find_cjk_font() -> Option<Vec<u8>> {
    for path in candidate_paths() {
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_FONT_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if looks_like_font(&bytes) {
            return Some(bytes);
        }
    }
    None
}

/// 已知系统中文字体路径（TTC 可直接使用）。
fn candidate_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        [
            "msyh.ttc",
            "msyh.ttf",
            "simhei.ttf",
            "simsun.ttc",
            "Deng.ttf",
            "mingliu.ttc",
        ]
        .iter()
        .map(|f| std::path::Path::new(&win).join("Fonts").join(f))
        .collect()
    }
    #[cfg(target_os = "macos")]
    {
        [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/System/Library/Fonts/STHeiti Light.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
    #[cfg(target_os = "linux")]
    {
        [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/wqy-microhei/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/arphic/uming.ttc",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Vec::new()
    }
}

/// 廉价的 sfnt/TTC 魔数检查，跳过明显不是字体的文件。
fn looks_like_font(b: &[u8]) -> bool {
    b.len() >= 4
        && (&b[0..4] == b"ttcf"
            || b[0..4] == [0, 1, 0, 0]
            || &b[0..4] == b"OTTO"
            || &b[0..4] == b"true")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_check() {
        assert!(looks_like_font(b"ttcf\x00\x01\x00\x00"));
        assert!(looks_like_font(&[0, 1, 0, 0, 0, 1]));
        assert!(looks_like_font(b"OTTO\x00\x00"));
        assert!(looks_like_font(b"true\x00\x00"));
        assert!(!looks_like_font(b"RIFFxxxx"));
        assert!(!looks_like_font(b""));
        assert!(!looks_like_font(b"tt"));
    }

    #[test]
    fn candidates_are_absolute() {
        let paths = candidate_paths();
        // 三大桌面平台都应给出候选；其它平台允许为空。
        if cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )) {
            assert!(!paths.is_empty());
            assert!(paths.iter().all(|p| p.is_absolute()));
        }
    }
}
