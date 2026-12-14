//! Dateiarten und Export (app.js 359-363, 1239-1243).
use crate::core::http::{download_url, enc, API};
use crate::ui::toast::{toast, ToastKind};

const IMG_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif", "ico"];
const AUDIO_EXT: &[&str] = &["mp3", "ogg", "oga", "wav", "m4a", "flac", "aac", "opus"];
const VIDEO_EXT: &[&str] = &["mp4", "webm", "mov", "m4v", "ogv"];
const TEXT_EXT: &[&str] = &[
    "base", "canvas", "json", "yaml", "yml", "csv", "tsv", "css", "js", "mjs", "ts", "xml",
    "html", "htm", "ini", "toml", "log", "txt",
];

fn has(set: &[&str], ext: &str) -> bool {
    // JS übergibt die Endung aus `extOf` (klein, ohne Punkt); hier
    // defensiv normalisieren, damit auch "PNG" / ".png" treffen.
    let ext = ext.trim_start_matches('.');
    set.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "md" | "text" => "Notiz",
        "ink" => "Handschrift",
        "blob" => "Anhang",
        _ => "Datei",
    }
}
pub fn is_img_ext(ext: &str) -> bool {
    has(IMG_EXT, ext)
}
pub fn is_audio_ext(ext: &str) -> bool {
    has(AUDIO_EXT, ext)
}
pub fn is_video_ext(ext: &str) -> bool {
    has(VIDEO_EXT, ext)
}
pub fn is_text_ext(ext: &str) -> bool {
    has(TEXT_EXT, ext)
}
/// Vault (oder Vault aus einer Sicherung) als Export herunterladen; E2EE -> Hinweis-Toast.
pub async fn export_vault(space: &str, backup_name: Option<&str>) {
    if crate::state::space_e2ee(space) != "off" {
        toast(
            "Dieser Vault ist Ende-zu-Ende-verschlüsselt – ein Export ist nur aus Obsidian möglich.",
            ToastKind::Info,
        );
        return;
    }
    let url = match backup_name {
        Some(b) => format!("{API}backups/{}/spaces/{}/export", enc(b), enc(space)),
        None => format!("{API}spaces/{}/export", enc(space)),
    };
    if download_url(&url, "").await {
        toast("Export wird heruntergeladen", ToastKind::Info);
    }
}
