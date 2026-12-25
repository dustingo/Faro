use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, Context, Result};

use crate::http::{HttpClient, UpdateAsset};

pub const MAX_UPDATE_ASSET_BYTES: u64 = 200 * 1024 * 1024; // 200 MiB hard cap

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEligibility {
    Eligible {
        app_path: PathBuf,
        bundle_id: String,
        team_id: String,
    },
    Ineligible {
        reason_zh: String,
        reason_en: String,
    },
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

/// Walk up from `<App>.app/Contents/MacOS/<binary>` to `<App>.app`.
pub fn find_app_bundle_from_exe(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    let ext = app_dir.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("app") {
        return None;
    }
    Some(app_dir.to_path_buf())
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
    let mut fallback: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let hash_lower = hash.to_ascii_lowercase();
        if let Some(file_token) = parts.next() {
            let clean_name = file_token.trim_start_matches('*');
            let base = Path::new(clean_name)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(clean_name);
            if base.eq_ignore_ascii_case(expected_filename) {
                return Some(hash_lower);
            }
        } else if fallback.is_none() {
            fallback = Some(hash_lower);
        }
    }
    fallback
}

/// Parse `Identifier=...` and `TeamIdentifier=...` from `codesign -dvv` stderr output.
pub fn parse_codesign_identity(stderr: &str) -> (Option<String>, Option<String>) {
    let mut identifier = None;
    let mut team_id = None;
    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("Identifier=") {
            let v = val.trim();
            if !v.is_empty() {
                identifier = Some(v.to_string());
            }
        } else if let Some(val) = trimmed.strip_prefix("TeamIdentifier=") {
            let v = val.trim();
            if !v.is_empty() && !v.eq_ignore_ascii_case("not set") {
                team_id = Some(v.to_string());
            }
        }
    }
    (identifier, team_id)
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Build a POSIX sh script that waits for `pid` to exit, atomically swaps `current_app`
/// with `staged_app` (with automatic rollback on failure), clears quarantine, and relaunches.
pub fn build_apply_script(
    pid: u32,
    current_app: &Path,
    staged_app: &Path,
    backup_app: &Path,
    staging_root: &Path,
) -> String {
    let cur = shell_quote(&current_app.to_string_lossy());
    let staged = shell_quote(&staged_app.to_string_lossy());
    let backup = shell_quote(&backup_app.to_string_lossy());
    let root = shell_quote(&staging_root.to_string_lossy());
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
    let plist = app_path.join("Contents/Info.plist");
    let out = std::process::Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleIdentifier"])
        .arg(&plist)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!id.is_empty()).then_some(id)
}

#[cfg(target_os = "macos")]
fn probe_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".faro-update-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(target_os = "macos")]
fn inspect_codesign_team(app_path: &Path) -> Result<(Option<String>, Option<String>)> {
    let out = std::process::Command::new("/usr/bin/codesign")
        .args(["-dvv"])
        .arg(app_path)
        .output()
        .context("failed to execute codesign")?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(parse_codesign_identity(&combined))
}

/// Check whether the currently running Faro instance supports verified in-place macOS updates.
pub fn inspect_current_app() -> UpdateEligibility {
    #[cfg(not(target_os = "macos"))]
    {
        UpdateEligibility::Ineligible {
            reason_zh: "当前平台暂不支持应用内自动替换，请前往 Release 页下载。".into(),
            reason_en: "In-app updates are only supported on macOS.".into(),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(exe) = std::env::current_exe() else {
            return UpdateEligibility::Ineligible {
                reason_zh: "无法定位当前应用路径，请前往 Release 页下载。".into(),
                reason_en: "Cannot resolve current executable path.".into(),
            };
        };
        let exe = exe.canonicalize().unwrap_or(exe);
        let Some(app_path) = find_app_bundle_from_exe(&exe) else {
            return UpdateEligibility::Ineligible {
                reason_zh: "当前为源码或命令行运行模式，请前往 Release 页下载安装包。".into(),
                reason_en: "Running outside a macOS .app bundle; download from GitHub Releases.".into(),
            };
        };
        if let Err((reason_zh, reason_en)) = check_bundle_path_safety(&app_path) {
            return UpdateEligibility::Ineligible {
                reason_zh,
                reason_en,
            };
        }
        let Some(parent) = app_path.parent() else {
            return UpdateEligibility::Ineligible {
                reason_zh: "应用目录不可写，请前往 Release 页手动更新。".into(),
                reason_en: "Application parent directory is unavailable.".into(),
            };
        };
        if !probe_dir_writable(parent) {
            return UpdateEligibility::Ineligible {
                reason_zh: format!(
                    "当前用户对 {} 无写入权限，请前往 Release 页下载安装包。",
                    parent.display()
                ),
                reason_en: format!(
                    "No write permission to {}; download from GitHub Releases.",
                    parent.display()
                ),
            };
        }
        let Some(bundle_id) = read_bundle_identifier(&app_path) else {
            return UpdateEligibility::Ineligible {
                reason_zh: "无法读取当前应用的 Bundle ID，请前往 Release 页更新。".into(),
                reason_en: "Unable to read CFBundleIdentifier from Info.plist.".into(),
            };
        };
        let Ok((_, Some(team_id))) = inspect_codesign_team(&app_path) else {
            return UpdateEligibility::Ineligible {
                reason_zh: "当前为非公证/本地签名版本，为确保安全请前往 Release 页手动更新。".into(),
                reason_en: "Current build is not Developer ID signed; download from GitHub Releases.".into(),
            };
        };
        UpdateEligibility::Eligible {
            app_path,
            bundle_id,
            team_id,
        }
    }
}

/// Remove stale update staging directories left behind by interrupted or completed updates.
pub fn cleanup_stale_updates(data_dir: &Path) {
    let updates_dir = data_dir.join("updates");
    let Ok(entries) = std::fs::read_dir(&updates_dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "apply.log" {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let modified = meta.modified().unwrap_or(now);
        let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
        if age < Duration::from_secs(600) {
            continue;
        }
        let path = entry.path();
        if meta.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(target_os = "macos")]
fn verify_staged_bundle(
    staged_app: &Path,
    expected_bundle_id: &str,
    expected_team_id: &str,
) -> Result<()> {
    let staged_bundle_id = read_bundle_identifier(staged_app)
        .ok_or_else(|| anyhow!("更新包缺少有效的 CFBundleIdentifier"))?;
    if staged_bundle_id != expected_bundle_id {
        return Err(anyhow!(
            "更新包 Bundle ID 不匹配（期望 {expected_bundle_id}，实际 {staged_bundle_id}）"
        ));
    }

    let verify = std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(staged_app)
        .output()
        .context("无法运行 codesign 校验")?;
    if !verify.status.success() {
        let msg = String::from_utf8_lossy(&verify.stderr).trim().to_string();
        return Err(anyhow!("更新包代码签名校验失败：{msg}"));
    }

    let (_, staged_team) = inspect_codesign_team(staged_app)?;
    if staged_team.as_deref() != Some(expected_team_id) {
        return Err(anyhow!(
            "更新包签名团队与当前应用不一致（期望 {expected_team_id}，实际 {}）",
            staged_team.as_deref().unwrap_or("未签名")
        ));
    }

    let spctl = std::process::Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "execute"])
        .arg(staged_app)
        .output()
        .context("无法运行 spctl 公证校验")?;
    if !spctl.status.success() {
        let msg = String::from_utf8_lossy(&spctl.stderr).trim().to_string();
        return Err(anyhow!("更新包未通过 macOS Gatekeeper / 公证校验：{msg}"));
    }
    Ok(())
}

/// Download, verify (SHA-256 + codesign + Team ID + Gatekeeper), and stage a macOS `.app` update.
#[cfg(target_os = "macos")]
pub async fn download_and_stage_update<F>(
    client: &HttpClient,
    data_dir: &Path,
    version: &str,
    asset: &UpdateAsset,
    cancel: Arc<AtomicBool>,
    mut on_stage: F,
) -> Result<StagedUpdate>
where
    F: FnMut(UpdateStage),
{
    let (current_app, expected_bundle_id, expected_team_id) = match inspect_current_app() {
        UpdateEligibility::Eligible {
            app_path,
            bundle_id,
            team_id,
        } => (app_path, bundle_id, team_id),
        UpdateEligibility::Ineligible { reason_zh, .. } => {
            return Err(anyhow!("{reason_zh}"));
        }
    };

    // Resolve authoritative SHA-256 before downloading the large archive.
    let mut expected_sha: Option<String> = asset.api_sha256.clone();
    if let Some(sha_url) = &asset.sha256_url {
        let sha_text = client
            .get_text(sha_url, &[])
            .await
            .context("无法下载 SHA-256 校验文件")?;
        let parsed = parse_sha256_text(&sha_text, &asset.name)
            .ok_or_else(|| anyhow!("无法解析 .sha256 校验文件内容"))?;
        if let Some(api_sha) = &expected_sha {
            if api_sha != &parsed {
                return Err(anyhow!("Release API 摘要与 .sha256 文件不一致，已终止更新"));
            }
        }
        expected_sha = Some(parsed);
    }
    let expected_sha = expected_sha
        .ok_or_else(|| anyhow!("该 Release 缺少 SHA-256 校验信息，已拒绝自动安装"))?;

    // INV-UPD-01: Sanitize untrusted release asset name & isolate per-attempt staging dir.
    crate::config::validate_safe_path_segment("更新资产文件名", &asset.name)?;
    static STAGE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = STAGE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let safe_ver: String = version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let staging_root = data_dir
        .join("updates")
        .join(format!("stage-{safe_ver}-{}-{seq}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging_root);
    std::fs::create_dir_all(&staging_root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&staging_root, std::fs::Permissions::from_mode(0o700));
    }

    let zip_path = staging_root.join(&asset.name);
    let fallback_total = asset.size;
    let (_received, actual_sha) = client
        .download_github_asset(
            &asset.download_url,
            &zip_path,
            MAX_UPDATE_ASSET_BYTES,
            Some(&cancel),
            |received, total| {
                let effective_total = if total > 0 { total } else { fallback_total };
                on_stage(UpdateStage::Downloading {
                    received,
                    total: effective_total,
                });
            },
        )
        .await
        .inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&staging_root);
        })?;

    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = std::fs::remove_dir_all(&staging_root);
        return Err(anyhow!("已取消更新"));
    }
    on_stage(UpdateStage::Verifying);
    if actual_sha != expected_sha {
        let _ = std::fs::remove_dir_all(&staging_root);
        return Err(anyhow!("下载文件 SHA-256 校验不匹配，文件可能已损坏"));
    }

    on_stage(UpdateStage::Extracting);
    let extract_dir = staging_root.join("extracted");
    std::fs::create_dir_all(&extract_dir)?;
    let extract_out = std::process::Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&zip_path)
        .arg(&extract_dir)
        .output()
        .context("无法调用 ditto 解压更新包")?;
    if !extract_out.status.success() {
        let msg = String::from_utf8_lossy(&extract_out.stderr).trim().to_string();
        let _ = std::fs::remove_dir_all(&staging_root);
        return Err(anyhow!("解压更新包失败：{msg}"));
    }
    let _ = std::fs::remove_file(&zip_path);
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = std::fs::remove_dir_all(&staging_root);
        return Err(anyhow!("已取消更新"));
    }

    let extracted_app = find_single_app_bundle(&extract_dir).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&staging_root);
    })?;

    on_stage(UpdateStage::Verifying);
    verify_staged_bundle(&extracted_app, &expected_bundle_id, &expected_team_id).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&staging_root);
    })?;

    // Prefer moving staged .app next to current_app so final `mv` is an instant same-FS rename.
    let mut final_staged_app = extracted_app.clone();
    if let Some(parent) = current_app.parent() {
        let same_vol_target =
            parent.join(format!(".Faro-update-staged-{}-{seq}.app", std::process::id()));
        let _ = std::fs::remove_dir_all(&same_vol_target);
        if std::fs::rename(&extracted_app, &same_vol_target).is_ok() {
            final_staged_app = same_vol_target;
        }
    }

    Ok(StagedUpdate {
        current_app,
        staged_app: final_staged_app,
        staging_root,
        version: version.to_string(),
    })
}

#[cfg(not(target_os = "macos"))]
pub async fn download_and_stage_update<F>(
    _client: &HttpClient,
    _data_dir: &Path,
    _version: &str,
    _asset: &UpdateAsset,
    _cancel: Arc<AtomicBool>,
    _on_stage: F,
) -> Result<StagedUpdate>
where
    F: FnMut(UpdateStage),
{
    Err(anyhow!("当前平台暂不支持应用内自动更新"))
}

#[cfg(target_os = "macos")]
fn find_single_app_bundle(extract_dir: &Path) -> Result<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(extract_dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let path = entry.path();
        if meta.is_dir()
            && !meta.file_type().is_symlink()
            && path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("app"))
        {
            found.push(path);
        }
    }
    if found.len() != 1 {
        return Err(anyhow!(
            "更新包结构异常（预期 1 个 .app，实际 {} 个）",
            found.len()
        ));
    }
    Ok(found.remove(0))
}

/// Spawn a detached POSIX sh helper that waits for the current process to exit,
/// replaces the `.app` bundle with automatic rollback protection, and relaunches Faro.
#[cfg(target_os = "macos")]
pub fn spawn_apply_helper(staged: &StagedUpdate, data_dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let pid = std::process::id();
    let parent = staged
        .current_app
        .parent()
        .ok_or_else(|| anyhow!("无法确定应用父目录"))?;
    let backup_app = parent.join(format!(".Faro.app.backup.{pid}"));

    let updates_dir = data_dir.join("updates");
    std::fs::create_dir_all(&updates_dir)?;
    let script_path = updates_dir.join(format!("apply-{pid}.sh"));
    let log_path = updates_dir.join("apply.log");

    let script = build_apply_script(
        pid,
        &staged.current_app,
        &staged.staged_app,
        &backup_app,
        &staged.staging_root,
    );
    std::fs::write(&script_path, script)?;
    std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700))?;

    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)?;
    let log_err = log_file.try_clone()?;

    let mut cmd = Command::new("/bin/sh");
    cmd.arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err));
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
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
        assert_eq!(
            find_app_bundle_from_exe(Path::new("/Applications/Faro.app/Contents/MacOS/Faro")),
            Some(PathBuf::from("/Applications/Faro.app"))
        );
        assert_eq!(
            find_app_bundle_from_exe(Path::new("/Users/dev/faro/target/release/faro_gpui")),
            None
        );
    }

    #[test]
    fn check_bundle_path_safety_rejects_translocation_and_volumes() {
        assert!(check_bundle_path_safety(Path::new("/Applications/Faro.app")).is_ok());
        assert!(
            check_bundle_path_safety(Path::new(
                "/private/var/folders/ab/cd/T/AppTranslocation/1234/d/Faro.app"
            ))
            .is_err()
        );
        assert!(check_bundle_path_safety(Path::new("/Volumes/Faro/Faro.app")).is_err());
    }

    #[test]
    fn parse_sha256_text_matches_filename_and_bare_digest() {
        let digest = "0123456789abcdef".repeat(4);
        let content = format!(
            "{}  other.dmg\n{}  Faro-0.3.1-arm64.app.zip\n",
            "f".repeat(64),
            digest
        );
        assert_eq!(
            parse_sha256_text(&content, "Faro-0.3.1-arm64.app.zip"),
            Some(digest.clone())
        );
        assert_eq!(
            parse_sha256_text(&format!("{}\n", digest.to_uppercase()), "anything.zip"),
            Some(digest)
        );
        assert_eq!(parse_sha256_text("not-a-hash  file.zip", "file.zip"), None);
    }

    #[test]
    fn parse_codesign_identity_extracts_team_and_ignores_adhoc() {
        let signed = "Executable=/Applications/Faro.app/Contents/MacOS/Faro\nIdentifier=io.faro.desktop\nTeamIdentifier=ABCDE12345\n";
        assert_eq!(
            parse_codesign_identity(signed),
            (Some("io.faro.desktop".into()), Some("ABCDE12345".into()))
        );

        let adhoc = "Identifier=io.faro.desktop\nTeamIdentifier=not set\nSignature=adhoc\n";
        assert_eq!(
            parse_codesign_identity(adhoc),
            (Some("io.faro.desktop".into()), None)
        );
    }

    #[test]
    fn build_apply_script_quotes_paths_and_contains_rollback() {
        let script = build_apply_script(
            4242,
            Path::new("/Applications/Faro's App.app"),
            Path::new("/Applications/.Faro-staged.app"),
            Path::new("/Applications/.Faro.app.backup.4242"),
            Path::new("/tmp/stage"),
        );
        assert!(script.contains("PID=4242"));
        assert!(script.contains("'/Applications/Faro'\\''s App.app'"));
        assert!(script.contains("rolling back"));
        assert!(script.contains("/usr/bin/open -n"));
    }
}
