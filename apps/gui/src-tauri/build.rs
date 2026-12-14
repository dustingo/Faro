use std::path::Path;

fn main() {
    // Tauri embeds the window/tray icon at compile time via `generate_context!()`,
    // but `tauri_build::build()` only declares a dependency on `tauri.conf.json`
    // and friends — not on the icon files themselves. Editing an icon therefore
    // does not invalidate the build, and `cargo run` happily launches a binary
    // that still carries the previous bytes. That is exactly how a stale 16-bit
    // `32x32.png` kept panicking after it had already been fixed on disk.
    //
    // Watch every file the icon set can contain so a change forces a rebuild.
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-changed=icons");
    if let Ok(entries) = std::fs::read_dir("icons") {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }

    // Belt and braces: fail loudly rather than let a malformed icon reach the
    // build, where it would surface as a runtime panic instead of a build error.
    if let Err(err) = check_icons() {
        panic!("icon validation failed: {err}");
    }

    tauri_build::build()
}

/// Reject icon files Tauri cannot decode into an 8-bit RGBA buffer.
///
/// Tauri's `generate_context!()` reads each PNG and expects `width * height * 4`
/// bytes. A 16-bit-per-channel PNG (which is what Q16 ImageMagick emits by
/// default) yields exactly half that, and the app aborts at startup with
/// "invalid icon: The specified dimensions (WxH) don't match the number of
/// pixels supplied by the `rgba` argument".
fn check_icons() -> Result<(), String> {
    let dir = Path::new("icons");
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;

    let mut checked = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let info =
            png_header(&data).ok_or_else(|| format!("{}: not a valid PNG", path.display()))?;

        if info.bit_depth != 8 || info.color_type != 6 {
            return Err(format!(
                "{}: {}x{} bit_depth={} color_type={} — must be 8-bit RGBA (color_type 6). \
                 Regenerate with: convert app-icon.svg -resize WxH -depth 8 PNG32:out.png",
                path.display(),
                info.width,
                info.height,
                info.bit_depth,
                info.color_type
            ));
        }
        checked += 1;
    }

    if checked == 0 {
        return Err(
            "no PNG icons found in icons/ — the app would launch without a window icon".into(),
        );
    }
    Ok(())
}

struct PngInfo {
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
}

/// Parse the IHDR chunk that every PNG starts with.
fn png_header(data: &[u8]) -> Option<PngInfo> {
    if data.len() < 26 || &data[..8] != b"\x89PNG\r\n\x1a\n" || &data[12..16] != b"IHDR" {
        return None;
    }
    let be32 = |i: usize| {
        u32::from(data[i]) << 24
            | u32::from(data[i + 1]) << 16
            | u32::from(data[i + 2]) << 8
            | u32::from(data[i + 3])
    };
    Some(PngInfo {
        width: be32(16),
        height: be32(20),
        bit_depth: data[24],
        color_type: data[25],
    })
}
