//! Safe `Settings_v0.ini` `[Render.13]` sanitizer for Overwatch 1.74.
//!
//! Overwatch 2 shares `%USERPROFILE%\Documents\Overwatch\Settings\Settings_v0.ini`
//! and writes `FrameRateCap = "600"`. Overwatch 1.74 rejects values above `300`
//! on startup and silently falls back to 30 FPS. Before launching `Overwatch.exe`,
//! this module clamps any `FrameRateCap > 300` down to `300` and optionally
//! applies `--unlimited-fps` / `--max-fps <30..=300>`.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub const MIN_174_FPS: u16 = 30;
pub const MAX_174_FPS: u16 = 300;

/// Resolve `%USERPROFILE%\Documents\Overwatch\Settings\Settings_v0.ini`.
pub fn default_settings_ini_path() -> Option<PathBuf> {
    let profile = env::var_os("USERPROFILE")?;
    if profile.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(profile)
            .join("Documents")
            .join("Overwatch")
            .join("Settings")
            .join("Settings_v0.ini"),
    )
}

/// Inspect `Settings_v0.ini` `[Render.13]` and return updated contents if any
/// setting needs clamping or overriding.
///
/// - Always clamps `FrameRateCap > 300` down to `300`.
/// - When `max_fps_override` is `Some(cap)`, sets `FrameRateCap`,
///   `UseCustomFrameRateLimit = "1"`, `LimitToRefresh = "0"`, and
///   `VerticalSyncEnabled = "0"`.
pub fn sanitize_settings_ini_text(raw: &str, max_fps_override: Option<u16>) -> Option<String> {
    let newline = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let without_bom = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut lines: Vec<String> = without_bom
        .split('\n')
        .map(|line| line.trim_end_matches('\r').to_owned())
        .collect();
    let had_trailing_newline = without_bom.ends_with('\n');
    if had_trailing_newline {
        lines.pop();
    }

    let section_start = lines.iter().position(|line| line.trim() == "[Render.13]")?;
    let section_end = lines[section_start + 1..]
        .iter()
        .position(|line| line.trim().starts_with('['))
        .map_or(lines.len(), |offset| section_start + 1 + offset);

    let mut changed = false;
    let override_cap = max_fps_override.map(|cap| cap.clamp(MIN_174_FPS, MAX_174_FPS));
    let mut saw_cap = false;
    let mut saw_custom = false;
    let mut saw_refresh = false;
    let mut saw_vsync = false;

    for line in &mut lines[section_start + 1..section_end] {
        let Some((key, val)) = parse_ini_kv(line) else {
            continue;
        };
        if key == "FrameRateCap" {
            saw_cap = true;
            if let Some(cap) = override_cap {
                let target = format!("{key} = \"{cap}\"");
                if line.trim() != target {
                    *line = target;
                    changed = true;
                }
            } else if let Ok(parsed) = val.parse::<u32>() {
                if parsed > u32::from(MAX_174_FPS) {
                    *line = format!("{key} = \"{MAX_174_FPS}\"");
                    changed = true;
                }
            }
        } else if let Some(_cap) = override_cap {
            let expected = match key {
                "UseCustomFrameRateLimit" => {
                    saw_custom = true;
                    Some("1")
                }
                "LimitToRefresh" => {
                    saw_refresh = true;
                    Some("0")
                }
                "VerticalSyncEnabled" => {
                    saw_vsync = true;
                    Some("0")
                }
                _ => None,
            };
            if let Some(want) = expected {
                let target = format!("{key} = \"{want}\"");
                if line.trim() != target {
                    *line = target;
                    changed = true;
                }
            }
        }
    }

    if let Some(cap) = override_cap {
        let mut insert_at = section_end;
        while insert_at > section_start + 1 && lines[insert_at - 1].trim().is_empty() {
            insert_at -= 1;
        }
        let mut additions = Vec::new();
        if !saw_cap {
            additions.push(format!("FrameRateCap = \"{cap}\""));
        }
        if !saw_custom {
            additions.push("UseCustomFrameRateLimit = \"1\"".to_owned());
        }
        if !saw_refresh {
            additions.push("LimitToRefresh = \"0\"".to_owned());
        }
        if !saw_vsync {
            additions.push("VerticalSyncEnabled = \"0\"".to_owned());
        }
        if !additions.is_empty() {
            lines.splice(insert_at..insert_at, additions);
            changed = true;
        }
    }

    if !changed {
        return None;
    }

    let mut out = lines.join(newline);
    if had_trailing_newline {
        out.push_str(newline);
    }
    Some(out)
}

fn parse_ini_kv(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
        return None;
    }
    let (left, right) = trimmed.split_once('=')?;
    let key = left.trim();
    let val = right.trim().trim_matches('"');
    Some((key, val))
}

/// Read `path` if it exists, sanitize `[Render.13]`, and write back only when changed.
pub fn prepare_client_settings_ini(path: &Path, max_fps_override: Option<u16>) -> io::Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let bytes = fs::read(path)?;
    let raw = String::from_utf8_lossy(&bytes);
    let Some(updated) = sanitize_settings_ini_text(&raw, max_fps_override) else {
        return Ok(false);
    };
    fs::write(path, updated.as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_ow2_600_fps_cap_to_300_without_touching_valid_or_other_sections() {
        let raw = "\u{feff}[Cinematics.1]\r\nShowIntro = \"0\"\r\n\r\n[Render.13]\r\nFrameRateCap = \"600\"\r\nUseCustomFrameRateLimit = \"1\"\r\n\r\n[Sound.3]\r\nMasterVolume = \"80\"\r\n";
        let updated = sanitize_settings_ini_text(raw, None).expect("should clamp 600 -> 300");
        assert!(updated.contains("FrameRateCap = \"300\""));
        assert!(updated.contains("ShowIntro = \"0\""));
        assert!(updated.contains("MasterVolume = \"80\""));
        assert!(!updated.contains("600"));

        let valid = "[Render.13]\nFrameRateCap = \"144\"\n";
        assert!(sanitize_settings_ini_text(valid, None).is_none());
    }

    #[test]
    fn max_fps_override_updates_and_inserts_render_keys() {
        let raw = "[Render.13]\nFrameRateCap = \"60\"\nVerticalSyncEnabled = \"1\"\n\n[Sound.3]\n";
        let updated =
            sanitize_settings_ini_text(raw, Some(240)).expect("should update Render.13 keys");
        assert!(updated.contains("FrameRateCap = \"240\""));
        assert!(updated.contains("VerticalSyncEnabled = \"0\""));
        assert!(updated.contains("UseCustomFrameRateLimit = \"1\""));
        assert!(updated.contains("LimitToRefresh = \"0\""));
    }

    #[test]
    fn prepare_client_settings_ini_writes_file_only_when_needed() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("Settings_v0.ini");
        assert!(!prepare_client_settings_ini(&ini, None).unwrap());

        fs::write(&ini, "[Render.13]\nFrameRateCap = \"600\"\n").unwrap();
        assert!(prepare_client_settings_ini(&ini, None).unwrap());
        let saved = fs::read_to_string(&ini).unwrap();
        assert_eq!(saved, "[Render.13]\nFrameRateCap = \"300\"\n");
        assert!(!prepare_client_settings_ini(&ini, None).unwrap());
    }
}
