//! TZ-VI Launcher. The game executable is embedded at build time and written to
//! `%LOCALAPPDATA%\tzvi\bin\<sha256>\` the first time it is missing. Saves are
//! the folder `TZ-VI.exe` already reads as `TZVI_DATA_DIR`.

mod mods;
mod sessions;
mod system;
mod update;

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

const EMBEDDED: &[u8] = include_bytes!(env!("TZVI_EMBEDDED"));
const TITLE_EXE: &str = "game_scarlett_master.exe";

struct Run {
    child: Child,
}

struct AppState {
    run: Mutex<Option<Run>>,
    sha: String,
}

#[derive(Serialize)]
struct Status {
    version: String,
    sha256: String,
    game_dir: String,
    save_dir: String,
    game_ok: bool,
    exe_ready: bool,
    running: bool,
    status: String,
}

#[derive(Serialize)]
struct Paths {
    game_dir: String,
    save_dir: String,
}

fn local_tzvi() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("tzvi")
}

fn config_path() -> PathBuf {
    local_tzvi().join("launcher.json")
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn load_paths() -> Paths {
    let text = std::fs::read_to_string(config_path()).unwrap_or_default();
    let saved: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    let game = saved.get("game_dir").and_then(|v| v.as_str()).unwrap_or("").to_owned();
    let save = saved.get("save_dir").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(default_save);
    Paths { game_dir: game, save_dir: save }
}

fn save_paths(paths: &Paths) -> Result<(), String> {
    let dir = local_tzvi();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let body = serde_json::json!({ "game_dir": paths.game_dir, "save_dir": paths.save_dir });
    std::fs::write(config_path(), serde_json::to_vec_pretty(&body).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// The folder `TZ-VI.exe` uses for saves: `TZVI_DATA_DIR`, then `TZVI_HOME/data`,
/// then `%LOCALAPPDATA%\tzvi\data`.
fn default_save() -> String {
    if let Some(dir) = std::env::var_os("TZVI_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir).display().to_string();
    }
    if let Some(home) = std::env::var_os("TZVI_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home).join("data").display().to_string();
    }
    if let Ok(text) = std::fs::read_to_string(local_tzvi().join("folders.txt")) {
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("TZVI_HOME=") {
                let value = value.trim();
                if !value.is_empty() {
                    return PathBuf::from(value).join("data").display().to_string();
                }
            }
        }
    }
    if let Some(base) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let older = PathBuf::from(base).join("TZ-VI").join("data");
        if older.is_dir() {
            return older.display().to_string();
        }
    }
    local_tzvi().join("data").display().to_string()
}

/// A `TZ-VI.exe` the user put beside the launcher. Otherwise the copy baked in.
fn beside_launcher() -> Option<PathBuf> {
    let current = std::env::current_exe().ok()?;
    let beside = current.parent()?.join("TZ-VI.exe");
    beside.is_file().then_some(beside)
}

fn title_present(dir: &str) -> bool {
    !dir.is_empty() && Path::new(dir).join(TITLE_EXE).is_file()
}

fn exe_path(sha: &str) -> PathBuf {
    local_tzvi().join("bin").join(sha).join("TZ-VI.exe")
}

fn ensure_exe(sha: &str) -> Result<PathBuf, String> {
    if let Some(beside) = beside_launcher() {
        return Ok(beside);
    }
    let dest = exe_path(sha);
    if dest.is_file() {
        return Ok(dest);
    }
    let dir = dest.parent().ok_or("no folder for TZ-VI.exe")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = dir.join("TZ-VI.exe.part");
    std::fs::write(&part, EMBEDDED).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

fn reap(state: &AppState) {
    let mut guard = state.run.lock().unwrap_or_else(|e| e.into_inner());
    let finished = guard.as_mut().and_then(|run| run.child.try_wait().ok().flatten()).is_some();
    if finished {
        guard.take();
    }
}

fn status_of(state: &AppState) -> Status {
    reap(state);
    let paths = load_paths();
    let game_ok = title_present(&paths.game_dir);
    let exe_ready = beside_launcher().is_some() || exe_path(&state.sha).is_file();
    let running = state.run.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    let status = if running {
        "Running".to_owned()
    } else if paths.game_dir.is_empty() {
        "Choose the game folder".to_owned()
    } else if !game_ok {
        format!("That folder has no {TITLE_EXE}")
    } else if !exe_ready {
        "Unpacking TZ-VI.exe".to_owned()
    } else {
        format!("{TITLE_EXE} found")
    };
    Status {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        sha256: state.sha.clone(),
        game_dir: paths.game_dir,
        save_dir: paths.save_dir,
        game_ok,
        exe_ready,
        running,
        status,
    }
}

fn pick_folder(title: &str) -> Option<String> {
    rfd::FileDialog::new().set_title(title).pick_folder().map(|p| p.display().to_string())
}

fn open_path(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    Command::new("explorer").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn kill_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn watch_output(app: AppHandle, stdout: impl std::io::Read + Send + 'static) {
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            if value.get("tzvi").and_then(|v| v.as_str()) != Some("preload") {
                continue;
            }
            let _ = app.emit("preload", value);
        }
        let _ = app.emit("preload-closed", ());
    });
}

#[tauri::command]
fn launcher_status(state: tauri::State<AppState>) -> Status {
    status_of(&state)
}

#[tauri::command]
fn choose_game(state: tauri::State<AppState>) -> Result<Status, String> {
    let Some(dir) = pick_folder("Game folder") else {
        return Ok(status_of(&state));
    };
    let mut paths = load_paths();
    paths.game_dir = dir;
    save_paths(&paths)?;
    Ok(status_of(&state))
}

#[tauri::command]
fn choose_save(state: tauri::State<AppState>) -> Result<Status, String> {
    let Some(dir) = pick_folder("Save folder") else {
        return Ok(status_of(&state));
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut paths = load_paths();
    paths.save_dir = dir;
    save_paths(&paths)?;
    Ok(status_of(&state))
}

#[tauri::command]
fn play(app: AppHandle, state: tauri::State<AppState>, prepare: Option<bool>) -> Result<Status, String> {
    {
        let guard = state.run.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return Err("TZ-VI is already running".into());
        }
    }
    let paths = load_paths();
    if !title_present(&paths.game_dir) {
        return Err(format!("The game folder has no {TITLE_EXE}. Nothing in that folder was read."));
    }
    std::fs::create_dir_all(&paths.save_dir).map_err(|e| e.to_string())?;
    save_paths(&paths)?;
    let program = ensure_exe(&state.sha)?;
    let title = PathBuf::from(&paths.game_dir).join(TITLE_EXE);
    let mut command = Command::new(&program);
    command.arg("play").arg(&title);
    // Shaders are made before the game starts when they are needed: the first start of
    // this TZ-VI.exe, or a cache with no pipelines made yet. TZ-VI.exe decides.
    command.args(["--set", "TZVI_FIRST_START_PRELOAD=1"]);
    // "Prepare shaders now" in the menu: every shader, even if the cache looks full.
    if prepare == Some(true) {
        command.arg("--preload");
    }
    let mut child = command
        .env("TZVI_PROGRESS", "1")
        .env("TZVI_DATA_DIR", &paths.save_dir)
        .env("TZVI_GAME_DIR", &paths.game_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", program.display()))?;
    if let Some(out) = child.stdout.take() {
        watch_output(app, out);
    }
    *state.run.lock().unwrap_or_else(|e| e.into_inner()) = Some(Run { child });
    Ok(status_of(&state))
}

fn signal(state: &AppState, word: &str) -> Result<(), String> {
    let mut guard = state.run.lock().unwrap_or_else(|e| e.into_inner());
    let run = guard.as_mut().ok_or("TZ-VI is not running")?;
    let stdin = run.child.stdin.as_mut().ok_or("no way to talk to TZ-VI")?;
    writeln!(stdin, "{word}").map_err(|e| e.to_string())?;
    stdin.flush().map_err(|e| e.to_string())
}

#[tauri::command]
fn play_now(state: tauri::State<AppState>) -> Result<(), String> {
    signal(&state, "play")
}

#[tauri::command]
fn quit_preload(app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    signal(&state, "quit")?;
    stop_run(&app, &state);
    Ok(())
}

fn stop_run(app: &AppHandle, state: &AppState) {
    if let Some(mut run) = state.run.lock().unwrap_or_else(|e| e.into_inner()).take() {
        kill_tree(run.child.id());
        let _ = run.child.wait();
    }
    let _ = app.emit("stopped", ());
}

#[tauri::command]
fn stop(app: AppHandle, state: tauri::State<AppState>) -> Status {
    stop_run(&app, &state);
    status_of(&state)
}

#[tauri::command]
fn open_game_dir() -> Result<(), String> {
    let paths = load_paths();
    if paths.game_dir.is_empty() {
        return Err("No game folder chosen".into());
    }
    open_path(Path::new(&paths.game_dir))
}

#[tauri::command]
fn open_logs() -> Result<(), String> {
    open_path(&local_tzvi().join("logs"))
}

#[tauri::command]
fn open_settings() -> Result<(), String> {
    let file = local_tzvi().join("tzvi-settings.txt");
    if !file.is_file() {
        std::fs::create_dir_all(local_tzvi()).map_err(|e| e.to_string())?;
        let _ = File::create(&file);
    }
    open_path(&file)
}

fn newest_log() -> Option<PathBuf> {
    let dir = local_tzvi().join("logs");
    let entries = std::fs::read_dir(&dir).ok()?;
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("tzvi-play-") || !name.ends_with(".log") {
            continue;
        }
        let Ok(modified) = entry.metadata().and_then(|m| m.modified()) else { continue };
        if newest.as_ref().is_none_or(|(t, _)| modified >= *t) {
            newest = Some((modified, entry.path()));
        }
    }
    newest.map(|(_, path)| path)
}

fn log_tail_text() -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Some(path) = newest_log() else { return String::new() };
    let Ok(mut file) = File::open(path) else { return String::new() };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return String::new() };
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(1024 * 1024)));
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn number_before<'a>(line: &'a str, marker: &str) -> &'a str {
    let Some(at) = line.rfind(marker) else { return "" };
    let before = line[..at].trim_end();
    before.rsplit(|c: char| c != '.' && !c.is_ascii_digit()).next().unwrap_or("")
}

#[derive(Serialize)]
struct Pace {
    fps: String,
    ms: String,
    draws: String,
}

#[tauri::command]
fn pace() -> Pace {
    let text = log_tail_text();
    let line = text.lines().rev().find(|line| line.contains(" fps,")).unwrap_or("");
    Pace {
        fps: number_before(line, " fps").to_owned(),
        ms: number_before(line, " ms/frame").to_owned(),
        draws: number_before(line, " draws/frame").to_owned(),
    }
}

fn present_line(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') || line.contains("askline") {
        return None;
    }
    let time = line.split_whitespace().next().unwrap_or("");
    let clock = time.rsplit('T').next().unwrap_or(time);
    if line.contains(" fps,") {
        return Some(format!(
            "{clock}   {} fps    {} ms    {} draws",
            number_before(line, " fps"),
            number_before(line, " ms/frame"),
            number_before(line, " draws/frame"),
        ));
    }
    let level = if line.contains(" ERROR ") {
        "error"
    } else if line.contains(" WARN ") {
        "warn"
    } else if line.contains(" INFO ") {
        "info"
    } else {
        return None;
    };
    let msg = line.split_once(": ").map_or(line, |(_, m)| m);
    let msg: String = msg.chars().take(140).collect();
    if msg.len() < 12 {
        return None;
    }
    Some(format!("{clock}  {level}  {msg}"))
}

#[tauri::command]
fn log_tail() -> String {
    let raw = log_tail_text();
    let shown: Vec<String> = raw.lines().filter_map(present_line).collect();
    if raw.is_empty() {
        return String::new();
    }
    if shown.is_empty() {
        return "Log is open. Frame lines show once the game is drawing.".into();
    }
    let start = shown.len().saturating_sub(80);
    shown[start..].join("\n")
}

const MENU_KEYS: &[&str] = &[
    "TZVI_MFG_UNLOCKER",
    "TZVI_TRAINER",
    "TZVI_MENU_CONSOLE",
    "TZVI_MENU_RES",
    "TZVI_MENU_S_RES",
    "TZVI_MENU_DLSS",
    "TZVI_DLSS_PRESET",
    "TZVI_TEXTURE_QUALITY",
    "TZVI_MENU_FRAMEGEN",
    "TZVI_MENU_FG_TYPE",
    "TZVI_MENU_FPS",
    "TZVI_FULLSCREEN",
    "TZVI_MENU_RT",
    "TZVI_VRAM_BUDGET_MB",
];

fn menu_path() -> PathBuf {
    local_tzvi().join("tzvi-settings.txt")
}

#[derive(Serialize)]
struct MenuValue {
    key: String,
    value: String,
}

#[tauri::command]
fn menu_values() -> Vec<MenuValue> {
    let text = std::fs::read_to_string(menu_path()).unwrap_or_default();
    MENU_KEYS
        .iter()
        .map(|key| {
            let prefix = format!("{key}=");
            let value = text
                .lines()
                .find_map(|line| line.trim().strip_prefix(&prefix))
                .unwrap_or("")
                .trim()
                .to_owned();
            MenuValue { key: (*key).to_owned(), value }
        })
        .collect()
}

#[tauri::command]
fn set_menu(key: String, value: String) -> Result<(), String> {
    if !MENU_KEYS.contains(&key.as_str()) {
        return Err("unknown setting".into());
    }
    if value.chars().any(|c| c.is_control() || c == '=') {
        return Err("bad value".into());
    }
    std::fs::create_dir_all(local_tzvi()).map_err(|e| e.to_string())?;
    let path = menu_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let written = format!("{key}={value}");
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut found = false;
    for line in &mut lines {
        let trimmed = line.trim();
        if trimmed == key || trimmed.starts_with(&format!("{key}=")) {
            *line = written.clone();
            found = true;
        }
    }
    if !found {
        lines.push(written);
    }
    let mut out = lines.join("\n");
    out.push('\n');
    std::fs::write(path, out).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let sha = sha256(EMBEDDED);
    tauri::Builder::default()
        .manage(AppState { run: Mutex::new(None), sha })
        .invoke_handler(tauri::generate_handler![
            launcher_status,
            choose_game,
            choose_save,
            play,
            play_now,
            quit_preload,
            stop,
            open_logs,
            open_settings,
            pace,
            log_tail,
            menu_values,
            set_menu,
            sessions::sessions,
            system::system_info,
            update::check_update,
            update::open_url,
            mods::mods_list,
            mods::mod_toggle,
            mods::mod_add,
            mods::open_mods,
            open_game_dir
        ])
        .run(tauri::generate_context!())
        .expect("TZ-VI Launcher");
}
