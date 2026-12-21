use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
const LAUNCH_AGENT_LABEL: &str = "io.faro.desktop";

pub fn is_supported() -> bool {
    cfg!(target_os = "macos")
}

#[cfg(target_os = "macos")]
fn plist_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LAUNCH_AGENT_LABEL}.plist")),
    )
}

#[cfg(target_os = "macos")]
fn resolve_launch_executable() -> Result<PathBuf, String> {
    if let Ok(exe) = std::env::current_exe() {
        let s = exe.to_string_lossy();
        if s.contains(".app/Contents/MacOS/") {
            return Ok(exe);
        }
    }
    let installed = PathBuf::from("/Applications/Faro.app/Contents/MacOS/Faro");
    if installed.is_file() {
        return Ok(installed);
    }
    std::env::current_exe().map_err(|e| format!("无法定位 Faro 可执行文件: {e}"))
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn build_plist_xml(label: &str, executable: &Path) -> String {
    let escaped_label = xml_escape(label);
    let escaped_exec = xml_escape(&executable.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{escaped_label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{escaped_exec}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <false/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

pub fn is_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        plist_path().is_some_and(|p| p.is_file())
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn set_enabled(enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let path = plist_path().ok_or_else(|| "无法读取 HOME 目录".to_string())?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path)
                    .map_err(|e| format!("移除自启动项失败: {e}"))?;
            }
            return Ok(false);
        }
        let exe = resolve_launch_executable()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建 LaunchAgents 目录失败: {e}"))?;
        }
        let xml = build_plist_xml(LAUNCH_AGENT_LABEL, &exe);
        let tmp = path.with_extension("plist.tmp");
        std::fs::write(&tmp, xml).map_err(|e| format!("写入自启动配置失败: {e}"))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("保存自启动配置失败: {e}"))?;
        Ok(true)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Err("当前系统暂不支持开机自启动设置".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_escapes_special_characters_and_sets_run_at_load() {
        let xml = build_plist_xml(
            "io.faro.desktop",
            Path::new("/Applications/Faro & Co.app/Contents/MacOS/Faro"),
        );
        assert!(xml.contains("<string>io.faro.desktop</string>"));
        assert!(xml.contains("/Applications/Faro &amp; Co.app/Contents/MacOS/Faro"));
        assert!(xml.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(xml.contains("<key>KeepAlive</key>\n  <false/>"));
    }
}
