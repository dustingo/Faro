use gpui::{px, svg, SharedString, Styled, Svg};
use crate::theme::Palette;

/// Embedded SVG icon paths for the native GPUI desktop app.
pub fn icon_paths(name: &str) -> Option<&'static str> {
    Some(match name {
        "maximize" => r#"<path d="M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5"/>"#,
        "minus" => r#"<path d="M5 12h14"/>"#,
        "arrowUp" => r#"<path d="M12 20V4M5 11l7-7 7 7"/>"#,
        "inbox" => r#"<path d="M3 13 6 5h12l3 8v6H3z"/><path d="M3 13h5l2 3h4l2-3h5"/>"#,
        "radar" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 12 17.5 6.5"/><circle cx="12" cy="12" r="4.5"/><circle cx="12" cy="12" r="1.2" fill="currentColor" stroke="none"/>"#,
        "barChart" => r#"<path d="M5 20V11"/><path d="M12 20V4"/><path d="M19 20v-7"/><path d="M3 20h18"/>"#,
        "alertTriangle" => r#"<path d="M12 4 2.8 19h18.4L12 4z"/><path d="M12 9.5v4"/><circle cx="12" cy="16" r="0.8" fill="currentColor" stroke="none"/>"#,
        "shield" => r#"<path d="M12 3 4.5 6.2v5.4c0 4.6 3.2 8.7 7.5 9.9 4.3-1.2 7.5-5.3 7.5-9.9V6.2L12 3z"/><path d="M12 8.5v4"/><circle cx="12" cy="15.5" r="0.8" fill="currentColor" stroke="none"/>"#,
        "rss" => r#"<path d="M5 19a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3z" fill="currentColor" stroke="none"/><path d="M4 11a9 9 0 0 1 9 9"/><path d="M4 5a15 15 0 0 1 15 15"/>"#,
        "activity" => r#"<path d="M3 12h4l3-7 4 14 3-7h4"/>"#,
        "import" => r#"<path d="M12 3v12"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M4 17.5v2A1.5 1.5 0 0 0 5.5 21h13a1.5 1.5 0 0 0 1.5-1.5v-2"/>"#,
        "spark" => r#"<path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/>"#,
        "plus" => r#"<path d="M12 5v14"/><path d="M5 12h14"/>"#,
        "play" => r#"<path d="M7 5.5v13l11-6.5-11-6.5z" fill="currentColor" stroke="none"/>"#,
        "square" => r#"<rect x="6.5" y="6.5" width="11" height="11" rx="2" fill="currentColor" stroke="none"/>"#,
        "clock" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>"#,
        "globe" => r#"<circle cx="12" cy="12" r="9"/><path d="M3.5 12h17"/><path d="M12 3a13.5 13.5 0 0 1 0 18"/><path d="M12 3a13.5 13.5 0 0 0 0 18"/>"#,
        "folder" => r#"<path d="M3.5 7.5A1.5 1.5 0 0 1 5 6h4l2 2h8a1.5 1.5 0 0 1 1.5 1.5v8.5A1.5 1.5 0 0 1 19 19.5H5a1.5 1.5 0 0 1-1.5-1.5v-10.5z"/>"#,
        "copy" => r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5"/>"#,
        "sun" => r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.9 4.9 1.4 1.4"/><path d="m17.7 17.7 1.4 1.4"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m4.9 19.1 1.4-1.4"/><path d="m17.7 6.3 1.4-1.4"/>"#,
        "moon" => r#"<path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z"/>"#,
        "check" => r#"<path d="m5.5 12.5 4 4 9-9"/>"#,
        "x" => r#"<path d="M6 6l12 12"/><path d="M18 6 6 18"/>"#,
        "trash" => r#"<path d="M4 7h16"/><path d="M9.5 7V4.5h5V7"/><path d="M6.5 7l1 12.5a1.5 1.5 0 0 0 1.5 1.5h6a1.5 1.5 0 0 0 1.5-1.5L17.5 7"/>"#,
        "external" => r#"<path d="M14 4h6v6"/><path d="M10 14 20 4"/><path d="M19 14v5a1.5 1.5 0 0 1-1.5 1.5h-12A1.5 1.5 0 0 1 4 19.5v-12A1.5 1.5 0 0 1 5.5 6H11"/>"#,
        "chevronDown" => r#"<path d="m6 9 6 6 6-6"/>"#,
        "chevronRight" => r#"<path d="m9 6 6 6-6 6"/>"#,
        "chevronLeft" => r#"<path d="m15 6-6 6 6 6"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>"#,
        "bell" => r#"<path d="M6.5 16.5h11l-1.2-2.2V10a4.3 4.3 0 1 0-8.6 0v4.3l-1.2 2.2z"/><path d="M10 19a2 2 0 0 0 4 0"/>"#,
        "panelRight" => r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M15 4v16"/>"#,
        "fileText" => r#"<path d="M14 3.5H7A1.5 1.5 0 0 0 5.5 5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8L14 3.5z"/><path d="M14 3.5V8h4.5"/><path d="M9 12.5h6"/><path d="M9 16h4"/>"#,
        "sliders" => r#"<path d="M4 7h4"/><path d="M12 7h8"/><circle cx="10" cy="7" r="2"/><path d="M4 17h10"/><path d="M18 17h2"/><circle cx="16" cy="17" r="2"/>"#,
        "history" => r#"<path d="M3.5 12a8.5 8.5 0 1 0 2.5-6"/><path d="M3.5 3.5v4h4"/><path d="M12 7.5V12l3 2"/>"#,
        "plug" => r#"<path d="M9 7V3"/><path d="M15 7V3"/><path d="M7 7h10v4a5 5 0 0 1-10 0V7z"/><path d="M12 16v5"/>"#,
        "refresh" => r#"<path d="M20 11a8 8 0 0 0-14.7-3L4 10"/><path d="M4 5v5h5"/><path d="M4 13a8 8 0 0 0 14.7 3L20 14"/><path d="M20 19v-5h-5"/>"#,
        _ => return None,
    })
}

pub fn icon_svg(path: &str) -> Option<Vec<u8>> {
    let name = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    let inner = icon_paths(name)?;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{inner}</svg>"#
    );
    Some(svg.into_bytes())
}

fn icon_file_path(name: &str) -> &'static str {
    match name {
        "maximize" => "icons/maximize.svg",
        "minus" => "icons/minus.svg",
        "arrowUp" => "icons/arrowUp.svg",
        "inbox" => "icons/inbox.svg",
        "radar" => "icons/radar.svg",
        "barChart" => "icons/barChart.svg",
        "alertTriangle" => "icons/alertTriangle.svg",
        "shield" => "icons/shield.svg",
        "rss" => "icons/rss.svg",
        "activity" => "icons/activity.svg",
        "import" => "icons/import.svg",
        "spark" => "icons/spark.svg",
        "plus" => "icons/plus.svg",
        "play" => "icons/play.svg",
        "square" => "icons/square.svg",
        "clock" => "icons/clock.svg",
        "globe" => "icons/globe.svg",
        "folder" => "icons/folder.svg",
        "copy" => "icons/copy.svg",
        "sun" => "icons/sun.svg",
        "moon" => "icons/moon.svg",
        "check" => "icons/check.svg",
        "x" => "icons/x.svg",
        "trash" => "icons/trash.svg",
        "external" => "icons/external.svg",
        "chevronDown" => "icons/chevronDown.svg",
        "chevronRight" => "icons/chevronRight.svg",
        "chevronLeft" => "icons/chevronLeft.svg",
        "search" => "icons/search.svg",
        "bell" => "icons/bell.svg",
        "panelRight" => "icons/panelRight.svg",
        "fileText" => "icons/fileText.svg",
        "sliders" => "icons/sliders.svg",
        "history" => "icons/history.svg",
        "plug" => "icons/plug.svg",
        "refresh" => "icons/refresh.svg",
        _ => "icons/spark.svg",
    }
}

pub fn icon(name: &'static str, size: f32, color: gpui::Rgba) -> Svg {
    svg()
        .path(SharedString::from(icon_file_path(name)))
        .size(px(size))
        .text_color(color)
}

pub fn bot_type_icon_name(bot_type: &str) -> &'static str {
    match bot_type {
        "agent_task" => "spark",
        "cli_task" => "activity",
        "custom" => "sliders",
        _ => "spark",
    }
}

pub fn bot_type_label(lang: crate::i18n::UiLanguage, bot_type: &str) -> String {
    match bot_type {
        "cli_task" => crate::i18n::t(lang, "脚本任务"),
        "agent_task" => crate::i18n::t(lang, "AI 任务"),
        "custom" => crate::i18n::t_en(lang, "自定义", "Custom"),
        other => other.to_string(),
    }
}

pub fn color_muted(palette: &Palette) -> gpui::Rgba {
    palette.ink_muted
}
