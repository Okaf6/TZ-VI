//! Update check: asks GitHub for the newest TZ-VI release and compares its
//! launcher file with this one (by sha256). Only the release's public page is
//! read; nothing about this PC is sent. Downloading is left to the browser.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use serde::Serialize;
use sha2::{Digest, Sha256};

const RELEASES: &str = "https://api.github.com/repos/Okaf6/TZ-VI/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/Okaf6/TZ-VI/releases";

#[derive(Serialize, Default)]
pub struct Update {
    /// The check reached GitHub.
    checked: bool,
    /// A newer launcher is out.
    available: bool,
    tag: String,
    name: String,
    published: String,
    url: String,
    notes: String,
    error: String,
}

fn own_sha_and_time() -> Option<(String, std::time::SystemTime)> {
    let exe = std::env::current_exe().ok()?;
    let bytes = std::fs::read(&exe).ok()?;
    let time = std::fs::metadata(&exe).and_then(|m| m.modified()).ok()?;
    Some((hex::encode(Sha256::digest(&bytes)), time))
}

/// "2026-12-03T04:58:11Z" as seconds since 1970, close enough to compare.
fn epoch_of(stamp: &str) -> Option<u64> {
    let (date, time) = stamp.trim_end_matches('Z').split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<f64>().ok());
    let (h, min, s) = (t.next()??, t.next()??, t.next()??);
    // Days from 1970 (civil-from-days, Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((days * 86_400) as u64 + (h * 3600.0 + min * 60.0 + s) as u64)
}

fn check() -> Update {
    let mut up = Update { url: RELEASES_PAGE.into(), ..Update::default() };
    let out = Command::new("curl.exe")
        .args(["-s", "-L", "--max-time", "8", "-H", "User-Agent: TZ-VI-Launcher", "-H", "Accept: application/vnd.github+json", RELEASES])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(crate::CREATE_NO_WINDOW)
        .output();
    let Ok(out) = out else {
        up.error = "curl.exe was not found".into();
        return up;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        up.error = "GitHub did not answer".into();
        return up;
    };
    let Some(tag) = v.get("tag_name").and_then(|x| x.as_str()) else {
        up.error = v.get("message").and_then(|x| x.as_str()).unwrap_or("No release found").to_owned();
        return up;
    };
    up.checked = true;
    up.tag = tag.to_owned();
    up.name = v.get("name").and_then(|x| x.as_str()).unwrap_or(tag).to_owned();
    up.published = v.get("published_at").and_then(|x| x.as_str()).unwrap_or("").to_owned();
    up.url = v.get("html_url").and_then(|x| x.as_str()).unwrap_or(RELEASES_PAGE).to_owned();
    up.notes = v.get("body").and_then(|x| x.as_str()).unwrap_or("").chars().take(600).collect();

    // The release's launcher, by its sha256 ("sha256:..." in the asset's digest).
    let digest = v
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|assets| {
            assets.iter().find(|a| {
                let n = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
                n.starts_with("TZ-VI") && n.contains("Launcher") && n.ends_with(".exe") && !n.contains("setup")
            })
        })
        .and_then(|a| a.get("digest"))
        .and_then(|x| x.as_str())
        .map(|d| d.trim_start_matches("sha256:").to_ascii_lowercase());
    let Some(digest) = digest else { return up };
    let Some((own, built)) = own_sha_and_time() else { return up };
    if digest == own {
        return up;
    }
    // A different file: only an update if GitHub's is newer than this one.
    let built = built.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    up.available = epoch_of(&up.published).is_some_and(|p| p > built);
    up
}

#[tauri::command]
pub async fn check_update() -> Update {
    tauri::async_runtime::spawn_blocking(check).await.unwrap_or_default()
}

/// The repository's pages, under its name now and the one before (GitHub
/// redirects the old name).
const OWN_PAGES: &[&str] = &["https://github.com/Okaf6/TZ-VI/", "https://github.com/Okaf6/TZ-VIctory-NVIDIA/"];

/// Opens one of our own GitHub pages in the browser. Other addresses are refused.
#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !OWN_PAGES.iter().any(|own| url.starts_with(own)) {
        return Err("not a TZ-VI page".into());
    }
    Command::new("explorer").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
}
