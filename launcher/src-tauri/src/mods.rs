//! The mods folder, `%LOCALAPPDATA%\tzvi\mods`: TZ-VI.exe loads every `.dll`
//! there at start. A mod switched off here is renamed to `.dll.off`, so it stays
//! in the folder and is not loaded.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Serialize)]
pub struct ModFile {
    name: String,
    file: String,
    on: bool,
    size_kb: u64,
}

fn mods_dir() -> PathBuf {
    crate::local_tzvi().join("mods")
}

/// A bare file name in the mods folder: no folders, no `..`.
fn plain(file: &str) -> Result<PathBuf, String> {
    if file.is_empty() || file.contains(['\\', '/', ':']) || file.contains("..") {
        return Err("bad file name".into());
    }
    Ok(mods_dir().join(file))
}

#[tauri::command]
pub fn mods_list() -> Vec<ModFile> {
    let Ok(entries) = std::fs::read_dir(mods_dir()) else { return Vec::new() };
    let mut out: Vec<ModFile> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let lower = file.to_ascii_lowercase();
            let on = lower.ends_with(".dll");
            if !on && !lower.ends_with(".dll.off") {
                return None;
            }
            let name = file.split('.').next().unwrap_or(&file).to_owned();
            let size_kb = e.metadata().map(|m| m.len() / 1024).unwrap_or(0);
            Some(ModFile { name, file, on, size_kb })
        })
        .collect();
    out.sort_by_key(|m| m.name.to_ascii_lowercase());
    out
}

#[tauri::command]
pub fn mod_toggle(file: String, on: bool) -> Result<Vec<ModFile>, String> {
    let from = plain(&file)?;
    let to = if on {
        plain(file.strip_suffix(".off").ok_or("already on")?)?
    } else {
        if file.to_ascii_lowercase().ends_with(".off") {
            return Err("already off".into());
        }
        plain(&format!("{file}.off"))?
    };
    std::fs::rename(from, to).map_err(|e| e.to_string())?;
    Ok(mods_list())
}

#[tauri::command]
pub fn mod_add() -> Result<Vec<ModFile>, String> {
    let Some(picked) = rfd::FileDialog::new().set_title("Add a mod (.dll)").add_filter("Mod", &["dll"]).pick_file() else {
        return Ok(mods_list());
    };
    let name = picked.file_name().ok_or("no file name")?.to_string_lossy().into_owned();
    std::fs::create_dir_all(mods_dir()).map_err(|e| e.to_string())?;
    std::fs::copy(&picked, plain(&name)?).map_err(|e| e.to_string())?;
    Ok(mods_list())
}

#[tauri::command]
pub fn open_mods() -> Result<(), String> {
    let dir = mods_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    crate::open_path(&dir)
}
