use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, Context, Result};

use crate::http::{HttpClient, UpdateAsset};

pub const MAX_UPDATE_ASSET_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEligibility {
    Eligible { app_path: PathBuf, bundle_id: String, team_id: String },
    Ineligible { reason_zh: String, reason_en: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStage {
    Downloading { received: u64, total: u64 },
    Verifying,
    Extracting,
    Applying,
}

#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub current_app: PathBuf,
    pub staged_app: PathBuf,
    pub staging_root: PathBuf,
    pub version: String,
}

fn ineligible(zh: impl Into<String>, en: impl Into<String>) -> UpdateEligibility {
    UpdateEligibility::Ineligible { reason_zh: zh.into(), reason_en: en.into() }
}

/// Walk up from `<App>.app/Contents/MacOS/<binary>` to `<App>.app`.
pub fn find_app_bundle_from_exe(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" { return None; }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" { return None; }
    let app_dir = contents_dir.parent()?;
    app_dir.extension()?.to_str()?.eq_ignore_ascii_case("app").then(|| app_dir.to_path_buf())
}

/// Reject paths that cannot safely be updated in place (App Translocation, mounted DMG volumes).
pub fn check_bundle_path_safety(app_path: &Path) -> Result<(), (String, String)> {
    let text = app_path.to_string_lossy();
    if text.contains("/AppTranslocation/") {
        return Err((
            "当前运行于 macOS 隔离临时路径，请先将 Faro.app 拖入「应用程序」文件夹后再使用在线更新。".into(),
            "Faro is running from macOS App Translocation. Move Faro.app to /Applications first.".into(),
        ));
    }
    if text.starts_with("/Volumes/") {
        return Err((
            "当前从磁盘映像运行，请先将 Faro.app 拖入「应用程序」文件夹后再使用在线更新。".into(),
            "Faro is running from a mounted volume. Move Faro.app to /Applications first.".into(),
        ));
    }
    Ok(())
}

/// Parse `shasum -a 256` file content (`<64-hex>  <filename>` or bare `<64-hex>`).
pub fn parse_sha256_text(text: &str, expected_filename: &str) -> Option<String> {
    let mut fallback = None;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next().filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())) else { continue };
        let hash_lower = hash.to_ascii_lowercase();
        if let Some(tok) = parts.next() {
            let clean = tok.trim_start_matches('*');
            let base = Path::new(clean).file_name().and_then(|s| s.to_str()).unwrap_or(clean);
            if base.eq_ignore_ascii_case(expected_filename) { return Some(hash_lower); }
        } else if fallback.is_none() {
            fallback = Some(hash_lower);
        }
    }
    fallback
}

/// Parse `Identifier=...` and `TeamIdentifier=...` from `codesign -dvv` stderr output.
pub fn parse_codesign_identity(stderr: &str) -> (Option<String>, Option<String>) {
    let (mut id, mut team) = (None, None);
    for line in stderr.lines().map(str::trim) {
        if let Some(v) = line.strip_prefix("Identifier=").map(str::trim).filter(|v| !v.is_empty()) {
            id = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("TeamIdentifier=").map(str::trim).filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("not set")) {
            team = Some(v.to_string());
        }
    }
    (id, team)
}

fn shell_quote(s: &str) -> String { format!("'{}'", s.replace('\'', "'\\''")) }

/// Build a POSIX sh script that waits for `pid` to exit, atomically swaps `current_app`
/// with `staged_app` (with automatic rollback on failure), clears quarantine, and relaunches.
pub fn build_apply_script(pid: u32, current_app: &Path, staged_app: &Path, backup_app: &Path, staging_root: &Path) -> String {
    let (cur, staged, backup, root) = (
        shell_quote(&current_app.to_string_lossy()),
        shell_quote(&staged_app.to_string_lossy()),
        shell_quote(&backup_app.to_string_lossy()),
        shell_quote(&staging_root.to_string_lossy()),
    );
    format!(
r#"#!/bin/sh
set -u
PID={pid}
CURRENT_APP={cur}
STAGED_APP={staged}
BACKUP_APP={backup}
STAGING_ROOT={root}
echo "[faro-update] waiting for pid $PID to exit..."
i=0
while kill -0 "$PID" 2>/dev/null; do
  i=$((i + 1))
  if [ "$i" -ge 30 ]; then
    echo "[faro-update] timed out waiting for pid $PID; aborting without modifying app"
    exit 1
  fi
  sleep 0.5
done
if [ ! -d "$STAGED_APP" ]; then
  echo "[faro-update] staged app missing: $STAGED_APP"
  exit 1
fi
rm -rf "$BACKUP_APP"
if ! mv "$CURRENT_APP" "$BACKUP_APP"; then
  echo "[faro-update] failed to move current app aside"
  exit 1
fi
if mv "$STAGED_APP" "$CURRENT_APP"; then
  /usr/bin/xattr -dr com.apple.quarantine "$CURRENT_APP" 2>/dev/null || true
  /usr/bin/open -n "$CURRENT_APP"
  sleep 2
  rm -rf "$BACKUP_APP" "$STAGING_ROOT"
  echo "[faro-update] update applied successfully"
  exit 0
else
  echo "[faro-update] failed to move staged app into place; rolling back"
  rm -rf "$CURRENT_APP"
  mv "$BACKUP_APP" "$CURRENT_APP" || true
  /usr/bin/open -n "$CURRENT_APP" || true
  exit 1
fi
"#
    )
}

#[cfg(target_os = "macos")]
fn read_bundle_identifier(app_path: &Path) -> Option<String> {
    let out = std::process::Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleIdentifier"]).arg(app_path.join("Contents/Info.plist")).output().ok()?;
    if !out.status.success() { return None; }
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!id.is_empty()).then_some(id)
}

#[cfg(target_os = "macos")]
fn probe_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".faro-update-probe-{}", std::process::id()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&probe)
        .map(|f| { drop(f); let _ = std::fs::remove_file(&probe); true }).unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn inspect_codesign_team(app_path: &Path) -> Result<(Option<String>, Option<String>)> {
    let out = std::process::Command::new("/usr/bin/codesign").args(["-dvv"]).arg(app_path).output().context("failed to execute codesign")?;
    Ok(parse_codesign_identity(&format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))))
}

/// Check whether the currently running Faro instance supports verified in-place macOS updates.
pub fn inspect_current_app() -> UpdateEligibility {
    #[cfg(not(target_os = "macos"))]
    { ineligible("当前平台暂不支持应用内自动替换，请前往 Release 页下载。", "In-app updates are only supported on macOS.") }
    #[cfg(target_os = "macos")]
    {
        let Ok(exe) = std::env::current_exe() else {
            return ineligible("无法定位当前应用路径，请前往 Release 页下载。", "Cannot resolve current executable path.");
        };
        let Some(app_path) = find_app_bundle_from_exe(&exe.canonicalize().unwrap_or(exe)) else {
            return ineligible("当前为源码或命令行运行模式，请前往 Release 页下载安装包。", "Running outside a macOS .app bundle; download from GitHub Releases.");
        };
        if let Err((zh, en)) = check_bundle_path_safety(&app_path) { return ineligible(zh, en); }
        let Some(parent) = app_path.parent() else {
            return ineligible("应用目录不可写，请前往 Release 页手动更新。", "Application parent directory is unavailable.");
        };
        if !probe_dir_writable(parent) {
            return ineligible(
                format!("当前用户对 {} 无写入权限，请前往 Release 页下载安装包。", parent.display()),
                format!("No write permission to {}; download from GitHub Releases.", parent.display()),
            );
        }
        let Some(bundle_id) = read_bundle_identifier(&app_path) else {
            return ineligible("无法读取当前应用的 Bundle ID，请前往 Release 页更新。", "Unable to read CFBundleIdentifier from Info.plist.");
        };
        let Ok((_, Some(team_id))) = inspect_codesign_team(&app_path) else {
            return ineligible("当前为非公证/本地签名版本，为确保安全请前往 Release 页手动更新。", "Current build is not Developer ID signed; download from GitHub Releases.");
        };
        UpdateEligibility::Eligible { app_path, bundle_id, team_id }
    }
}

/// Remove stale update staging directories left behind by interrupted or completed updates.
pub fn cleanup_stale_updates(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(data_dir.join("updates")) else { return };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() == "apply.log" { continue; }
        let Ok(meta) = entry.metadata() else { continue };
        if now.duration_since(meta.modified().unwrap_or(now)).unwrap_or(Duration::ZERO) < Duration::from_secs(600) { continue; }
        let path = entry.path();
        let _ = if meta.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
    }
}

#[cfg(target_os = "macos")]
fn verify_staged_bundle(staged_app: &Path, expected_bundle_id: &str, expected_team_id: &str) -> Result<()> {
    let staged_id = read_bundle_identifier(staged_app).ok_or_else(|| anyhow!("更新包缺少有效的 CFBundleIdentifier"))?;
    if staged_id != expected_bundle_id {
        return Err(anyhow!("更新包 Bundle ID 不匹配（期望 {expected_bundle_id}，实际 {staged_id}）"));
    }
    let verify = std::process::Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(staged_app).output().context("无法运行 codesign 校验")?;
    if !verify.status.success() { return Err(anyhow!("更新包代码签名校验失败：{}", String::from_utf8_lossy(&verify.stderr).trim())); }
    let (_, staged_team) = inspect_codesign_team(staged_app)?;
    if staged_team.as_deref() != Some(expected_team_id) {
        return Err(anyhow!("更新包签名团队与当前应用不一致（期望 {expected_team_id}，实际 {}）", staged_team.as_deref().unwrap_or("未签名")));
    }
    let spctl = std::process::Command::new("/usr/sbin/spctl").args(["--assess", "--type", "execute"]).arg(staged_app).output().context("无法运行 spctl 公证校验")?;
    if !spctl.status.success() { return Err(anyhow!("更新包未通过 macOS Gatekeeper / 公证校验：{}", String::from_utf8_lossy(&spctl.stderr).trim())); }
    Ok(())
}

/// Download, verify (SHA-256 + codesign + Team ID + Gatekeeper), and stage a macOS `.app` update.
#[cfg(target_os = "macos")]
pub async fn download_and_stage_update<F: FnMut(UpdateStage)>(
    client: &HttpClient, data_dir: &Path, version: &str, asset: &UpdateAsset,
    cancel: Arc<AtomicBool>, mut on_stage: F,
) -> Result<StagedUpdate> {
    let (current_app, expected_bundle_id, expected_team_id) = match inspect_current_app() {
        UpdateEligibility::Eligible { app_path, bundle_id, team_id } => (app_path, bundle_id, team_id),
        UpdateEligibility::Ineligible { reason_zh, .. } => return Err(anyhow!("{reason_zh}")),
    };
    let mut expected_sha = asset.api_sha256.clone();
    if let Some(sha_url) = &asset.sha256_url {
        let sha_text = client.get_text(sha_url, &[]).await.context("无法下载 SHA-256 校验文件")?;
        let parsed = parse_sha256_text(&sha_text, &asset.name).ok_or_else(|| anyhow!("无法解析 .sha256 校验文件内容"))?;
        if expected_sha.as_ref().is_some_and(|a| a != &parsed) {
            return Err(anyhow!("Release API 摘要与 .sha256 文件不一致，已终止更新"));
        }
        expected_sha = Some(parsed);
    }
    let expected_sha = expected_sha.ok_or_else(|| anyhow!("该 Release 缺少 SHA-256 校验信息，已拒绝自动安装"))?;

    // INV-UPD-01: Sanitize untrusted release asset name & isolate per-attempt staging dir.
    crate::config::validate_safe_path_segment("更新资产文件名", &asset.name)?;
    static STAGE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = STAGE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let safe_ver: String = version.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    let staging_root = data_dir.join("updates").join(format!("stage-{safe_ver}-{}-{seq}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging_root);
    std::fs::create_dir_all(&staging_root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&staging_root, std::fs::Permissions::from_mode(0o700));
    }

    let cleanup = || { let _ = std::fs::remove_dir_all(&staging_root); };
    let zip_path = staging_root.join(&asset.name);
    let fallback_total = asset.size;
    let (_, actual_sha) = client.download_github_asset(
        &asset.download_url, &zip_path, MAX_UPDATE_ASSET_BYTES, Some(&cancel),
        |received, total| on_stage(UpdateStage::Downloading { received, total: if total > 0 { total } else { fallback_total } }),
    ).await.inspect_err(|_| cleanup())?;

    if cancel.load(std::sync::atomic::Ordering::Relaxed) { cleanup(); return Err(anyhow!("已取消更新")); }
    on_stage(UpdateStage::Verifying);
    if actual_sha != expected_sha { cleanup(); return Err(anyhow!("下载文件 SHA-256 校验不匹配，文件可能已损坏")); }

    on_stage(UpdateStage::Extracting);
    let extract_dir = staging_root.join("extracted");
    std::fs::create_dir_all(&extract_dir)?;
    let extract_out = std::process::Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(&zip_path).arg(&extract_dir).output().context("无法调用 ditto 解压更新包")?;
    if !extract_out.status.success() {
        cleanup();
        return Err(anyhow!("解压更新包失败：{}", String::from_utf8_lossy(&extract_out.stderr).trim()));
    }
    let _ = std::fs::remove_file(&zip_path);
    if cancel.load(std::sync::atomic::Ordering::Relaxed) { cleanup(); return Err(anyhow!("已取消更新")); }

    let extracted_app = find_single_app_bundle(&extract_dir).inspect_err(|_| cleanup())?;
    on_stage(UpdateStage::Verifying);
    verify_staged_bundle(&extracted_app, &expected_bundle_id, &expected_team_id).inspect_err(|_| cleanup())?;

    let mut final_staged_app = extracted_app.clone();
    if let Some(parent) = current_app.parent() {
        let same_vol = parent.join(format!(".Faro-update-staged-{}-{seq}.app", std::process::id()));
        let _ = std::fs::remove_dir_all(&same_vol);
        if std::fs::rename(&extracted_app, &same_vol).is_ok() { final_staged_app = same_vol; }
    }
    Ok(StagedUpdate { current_app, staged_app: final_staged_app, staging_root, version: version.to_string() })
}

#[cfg(not(target_os = "macos"))]
pub async fn download_and_stage_update<F: FnMut(UpdateStage)>(
    _client: &HttpClient, _data_dir: &Path, _version: &str, _asset: &UpdateAsset,
    _cancel: Arc<AtomicBool>, _on_stage: F,
) -> Result<StagedUpdate> { Err(anyhow!("当前平台暂不支持应用内自动更新")) }

#[cfg(target_os = "macos")]
fn find_single_app_bundle(extract_dir: &Path) -> Result<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(extract_dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let path = entry.path();
        if meta.is_dir() && !meta.file_type().is_symlink() && path.extension().and_then(|s| s.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("app")) {
            found.push(path);
        }
    }
    if found.len() != 1 { return Err(anyhow!("更新包结构异常（预期 1 个 .app，实际 {} 个）", found.len())); }
    Ok(found.remove(0))
}

/// Spawn a detached POSIX sh helper that waits for exit, swaps `.app` with rollback, and relaunches.
#[cfg(target_os = "macos")]
pub fn spawn_apply_helper(staged: &StagedUpdate, data_dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let pid = std::process::id();
    let parent = staged.current_app.parent().ok_or_else(|| anyhow!("无法确定应用父目录"))?;
    let backup_app = parent.join(format!(".Faro.app.backup.{pid}"));
    let updates_dir = data_dir.join("updates");
    std::fs::create_dir_all(&updates_dir)?;
    let script_path = updates_dir.join(format!("apply-{pid}.sh"));
    std::fs::write(&script_path, build_apply_script(pid, &staged.current_app, &staged.staged_app, &backup_app, &staged.staging_root))?;
    std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700))?;
    let log_file = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(updates_dir.join("apply.log"))?;
    let log_err = log_file.try_clone()?;
    let mut cmd = Command::new("/bin/sh");
    cmd.arg(&script_path).stdin(Stdio::null()).stdout(Stdio::from(log_file)).stderr(Stdio::from(log_err));
    unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }); }
    cmd.spawn().context("无法启动更新替换进程")?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn spawn_apply_helper(_staged: &StagedUpdate, _data_dir: &Path) -> Result<()> {
    Err(anyhow!("当前平台暂不支持应用内自动更新"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_app_bundle_extracts_bundle_root_and_rejects_dev_bins() {
        assert_eq!(find_app_bundle_from_exe(Path::new("/Applications/Faro.app/Contents/MacOS/Faro")), Some(PathBuf::from("/Applications/Faro.app")));
        assert_eq!(find_app_bundle_from_exe(Path::new("/Users/dev/faro/target/release/faro_gpui")), None);
    }

    #[test]
    fn check_bundle_path_safety_rejects_translocation_and_volumes() {
        assert!(check_bundle_path_safety(Path::new("/Applications/Faro.app")).is_ok());
        assert!(check_bundle_path_safety(Path::new("/private/var/folders/ab/cd/T/AppTranslocation/1234/d/Faro.app")).is_err());
        assert!(check_bundle_path_safety(Path::new("/Volumes/Faro/Faro.app")).is_err());
    }

    #[test]
    fn parse_sha256_text_matches_filename_and_bare_digest() {
        let digest = "0123456789abcdef".repeat(4);
        let content = format!("{}  other.dmg\n{}  Faro-0.3.1-arm64.app.zip\n", "f".repeat(64), digest);
        assert_eq!(parse_sha256_text(&content, "Faro-0.3.1-arm64.app.zip"), Some(digest.clone()));
        assert_eq!(parse_sha256_text(&format!("{}\n", digest.to_uppercase()), "anything.zip"), Some(digest));
        assert_eq!(parse_sha256_text("not-a-hash  file.zip", "file.zip"), None);
    }

    #[test]
    fn parse_codesign_identity_extracts_team_and_ignores_adhoc() {
        let signed = "Executable=/Applications/Faro.app/Contents/MacOS/Faro\nIdentifier=io.faro.desktop\nTeamIdentifier=ABCDE12345\n";
        assert_eq!(parse_codesign_identity(signed), (Some("io.faro.desktop".into()), Some("ABCDE12345".into())));
        let adhoc = "Identifier=io.faro.desktop\nTeamIdentifier=not set\nSignature=adhoc\n";
        assert_eq!(parse_codesign_identity(adhoc), (Some("io.faro.desktop".into()), None));
    }

    #[test]
    fn build_apply_script_quotes_paths_and_contains_rollback() {
        let script = build_apply_script(
            4242, Path::new("/Applications/Faro's App.app"), Path::new("/Applications/.Faro-staged.app"),
            Path::new("/Applications/.Faro.app.backup.4242"), Path::new("/tmp/stage"),
        );
        assert!(script.contains("PID=4242"));
        assert!(script.contains("'/Applications/Faro'\\''s App.app'"));
        assert!(script.contains("rolling back"));
        assert!(script.contains("/usr/bin/open -n"));
    }
}
