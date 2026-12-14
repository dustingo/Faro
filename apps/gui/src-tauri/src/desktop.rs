use tauri::{menu::MenuItem, AppHandle, State};

pub struct TrayStatus {
    pub summary: MenuItem<tauri::Wry>,
    pub recent: Vec<MenuItem<tauri::Wry>>,
}

#[tauri::command]
pub async fn update_tray(
    state: State<'_, TrayStatus>,
    running: usize,
    unread: usize,
    errors: usize,
    recent: Vec<String>,
) -> Result<(), String> {
    state
        .summary
        .set_text(format!(
            "运行中 {running}    未读 {unread}    异常 {errors}"
        ))
        .map_err(|e| e.to_string())?;
    for (i, item) in state.recent.iter().enumerate() {
        let text = recent.get(i);
        item.set_enabled(text.is_some())
            .map_err(|e| e.to_string())?;
        item.set_text(
            text.map(|s| s.replace('&', "&&"))
                .unwrap_or_else(|| "—".into()),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn create(app: &AppHandle) -> tauri::Result<TrayStatus> {
    let summary = MenuItem::with_id(app, "inbox", "打开收件箱", true, None::<&str>)?;
    let mut recent = Vec::new();
    for i in 0..3 {
        recent.push(MenuItem::with_id(
            app,
            format!("recent-{i}"),
            "—",
            false,
            None::<&str>,
        )?);
    }
    Ok(TrayStatus { summary, recent })
}

// Keep titles out of shell commands and never put report contents on a lock screen.
#[tauri::command]
pub async fn desktop_notice(message: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 1 of argv) with title \"Faro\"",
            "-e",
            "end run",
            "--",
            &message,
        ])
        .output();
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("notify-send")
        .args(["--", "Faro", &message])
        .output();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return match result {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err("系统通知发送失败，请检查通知权限".into()),
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    Err("此系统请使用桌面通知权限".into())
}
