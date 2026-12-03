//! Sessions: one per play log in `%LOCALAPPDATA%\tzvi\logs`. Each is read once
//! (the result is kept in `launcher-sessions.json`, by file name and size) and
//! turned into frame-rate figures, memory peaks and how the run ended.
//! Nothing leaves the PC.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Frame lines with fewer draws than this are menus and loading screens.
const IN_WORLD_DRAWS: f64 = 300.0;
/// How many logs, newest first, are turned into sessions.
const MAX_SESSIONS: usize = 20;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Session {
    file: String,
    size: u64,
    /// "2026-12-03 04:24", from the log file's name.
    started: String,
    /// Seconds from the first to the last line of the log.
    seconds: f64,
    /// Frame readings in the world (one every few seconds).
    readings: usize,
    average: f64,
    median: f64,
    low5: f64,
    low1: f64,
    /// Shares of the readings: 30 and more, 20 to 30, 10 to 20, 5 to 10, under 5.
    bands: [f64; 5],
    /// Highest "the card X of Y MB" of the memory ledger.
    peak_vram_mb: f64,
    vram_budget_mb: f64,
    /// Highest "N MB private" (the game's own RAM).
    peak_ram_mb: f64,
    console: String,
    gpu: String,
    ended: String,
}

fn cache_path() -> std::path::PathBuf {
    crate::local_tzvi().join("launcher-sessions.json")
}

fn number_after(line: &str, marker: &str) -> Option<f64> {
    let at = line.find(marker)? + marker.len();
    let rest = line[at..].trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn number_before(line: &str, marker: &str) -> Option<f64> {
    crate::number_before(line, marker).parse().ok()
}

fn seconds_of(stamp: &str) -> Option<f64> {
    // 2026-12-03T04:24:22.424036Z
    let time = stamp.split('T').nth(1)?.trim_end_matches('Z');
    let mut parts = time.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    let day: f64 = stamp.get(8..10)?.parse().ok()?;
    Some(day * 86400.0 + h * 3600.0 + m * 60.0 + s)
}

fn started_from_name(name: &str) -> String {
    // tzvi-play-20261203-042411-24016.log
    let mut parts = name.trim_start_matches("tzvi-play-").split('-');
    let (Some(d), Some(t)) = (parts.next(), parts.next()) else { return String::new() };
    if d.len() != 8 || t.len() < 4 {
        return String::new();
    }
    format!("{}-{}-{} {}:{}", &d[0..4], &d[4..6], &d[6..8], &t[0..2], &t[2..4])
}

fn percentile(sorted: &[f64], share: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let at = ((sorted.len() - 1) as f64 * share).round() as usize;
    sorted[at.min(sorted.len() - 1)]
}

fn read_session(path: &Path, size: u64) -> Option<Session> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let file = std::fs::File::open(path).ok()?;
    let mut fps = Vec::new();
    let mut first: Option<f64> = None;
    let mut last: Option<f64> = None;
    let mut session = Session { file: name.clone(), size, started: started_from_name(&name), ..Session::default() };
    let mut closed = false;
    let mut last_line = String::new();
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if line.starts_with('#') {
            if session.console.is_empty() {
                if let Some(at) = line.find("console=") {
                    session.console = line[at + 8..].split_whitespace().next().unwrap_or("").to_owned();
                }
                if let Some(at) = line.find("TZVI_ADAPTER=") {
                    let rest = &line[at + 13..];
                    let end = rest.find(" TZVI_").unwrap_or(rest.len());
                    session.gpu = rest[..end].trim().to_owned();
                }
            }
            continue;
        }
        if let Some(stamp) = line.split_whitespace().next() {
            if let Some(t) = seconds_of(stamp) {
                first.get_or_insert(t);
                last = Some(t);
            }
        }
        if line.contains(" fps,") && line.contains("draws/frame") {
            let draws = number_before(&line, " draws/frame").unwrap_or(0.0);
            if draws >= IN_WORLD_DRAWS {
                if let Some(v) = number_before(&line, " fps") {
                    fps.push(v);
                }
            }
        } else if line.contains("memory ledger: the card") {
            if let (Some(used), Some(of)) = (number_after(&line, "the card"), number_after(&line, " of ")) {
                session.peak_vram_mb = session.peak_vram_mb.max(used);
                session.vram_budget_mb = of;
            }
        }
        if line.contains(" MB private") {
            if let Some(v) = number_before(&line, " MB private") {
                session.peak_ram_mb = session.peak_ram_mb.max(v);
            }
        }
        if line.contains("ending the title") || line.contains("host pipeline library saved") {
            closed = true;
        }
        if !line.trim().is_empty() {
            last_line = line;
        }
    }
    let crashed = last_line.contains(" ERROR ") && !closed;
    session.ended = if closed { "Closed normally" } else if crashed { "Crashed" } else { "Stopped" }.to_owned();
    session.seconds = match (first, last) {
        (Some(a), Some(b)) if b >= a => b - a,
        _ => 0.0,
    };
    session.readings = fps.len();
    if !fps.is_empty() {
        session.average = fps.iter().sum::<f64>() / fps.len() as f64;
        let mut sorted = fps.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        session.median = percentile(&sorted, 0.5);
        session.low5 = percentile(&sorted, 0.05);
        session.low1 = percentile(&sorted, 0.01);
        let n = fps.len() as f64;
        let band = |lo: f64, hi: f64| fps.iter().filter(|&&v| v >= lo && v < hi).count() as f64 / n;
        session.bands = [band(30.0, f64::MAX), band(20.0, 30.0), band(10.0, 20.0), band(5.0, 10.0), band(0.0, 5.0)];
    }
    Some(session)
}

fn sessions_now() -> Vec<Session> {
    let dir = crate::local_tzvi().join("logs");
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut logs: Vec<(String, u64, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with("tzvi-play-") || !name.ends_with(".log") {
                return None;
            }
            let size = e.metadata().ok()?.len();
            Some((name, size, e.path()))
        })
        .collect();
    // The names carry the date and time, so they sort by when they started.
    logs.sort_by(|a, b| b.0.cmp(&a.0));
    logs.truncate(MAX_SESSIONS);

    let cached: Vec<Session> = std::fs::read_to_string(cache_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let mut known: HashMap<(String, u64), Session> = cached.into_iter().map(|s| ((s.file.clone(), s.size), s)).collect();

    let out: Vec<Session> = logs
        .into_iter()
        .filter_map(|(name, size, path)| known.remove(&(name, size)).or_else(|| read_session(&path, size)))
        .collect();
    if let Ok(body) = serde_json::to_vec(&out) {
        let _ = std::fs::write(cache_path(), body);
    }
    out
}

/// Newest first. Logs with no frames in the world are left in (they show as
/// short runs); the page decides what to show.
#[tauri::command]
pub async fn sessions() -> Vec<Session> {
    tauri::async_runtime::spawn_blocking(sessions_now).await.unwrap_or_default()
}
