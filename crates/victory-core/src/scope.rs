//! The live feed for `victory scope` (testing only).
//!
//! Every line the log has (info and above) also lands here, kept by what it
//! is: the newest line of each kind, and the indented lines of a table under
//! the line that heads it. Once a second a thread writes all of it to
//! `%LOCALAPPDATA%\victory\scope\<pid>.txt` (written beside, then renamed,
//! so a reader never sees half a file). `victory scope` shows that file
//! live, and writes `<pid>.cmd` back to turn measurements on
//! (`victory_gpu::scope`).
//!
//! Why: the release log says nearly everything a test needs, but as some
//! eighty lines every five seconds in a file of 20,000 lines read after the
//! game was closed. The scope shows the newest of each beside the game.
//!
//! On whenever the log goes to a file (`victory play`), unless
//! `VICTORY_SCOPE=0`. The cost: a second formatting of each line (a few a
//! second) and one small file written a second.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

/// Lines kept under one heading at most.
const TABLE_LINES: usize = 64;
/// Characters of a line's text that name its kind at most.
const KEY_CHARS: usize = 72;

struct Kind {
    /// The heading line, then the table's lines under it.
    lines: Vec<String>,
    at: Instant,
}

#[derive(Default)]
struct Store {
    kinds: BTreeMap<String, Kind>,
    /// The kind each target's last heading was, for the lines under it.
    last: BTreeMap<String, String>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

/// Where the feed goes, if anywhere.
pub fn dir() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("victory").join("scope"))
}

/// What names a line's kind: its target and its text up to the first digit.
fn key(target: &str, text: &str) -> String {
    let words: String = text.chars().take_while(|c| !c.is_ascii_digit()).take(KEY_CHARS).collect();
    format!("{target}: {}", words.trim_end())
}

/// One formatted line (`target: text`, no time, no level) into the store.
pub(crate) fn note(line: &str) {
    let line = line.trim_end_matches(['\r', '\n']);
    let Some((target, text)) = line.split_once(": ") else { return };
    let mut store = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = store.as_mut() else { return };
    let now = Instant::now();
    if text.starts_with("  ") {
        // A table's line, under its target's last heading.
        if let Some(k) = store.last.get(target)
            && let Some(kind) = store.kinds.get_mut(k)
            && kind.lines.len() <= TABLE_LINES
        {
            kind.lines.push(text.to_owned());
        }
        return;
    }
    let k = key(target, text);
    store.last.insert(target.to_owned(), k.clone());
    store.kinds.insert(k, Kind { lines: vec![text.to_owned()], at: now });
}

/// The feed as text: a heading, then each kind by target, newest line and
/// its age.
fn render(store: &Store, started: Instant) -> String {
    let now = Instant::now();
    let mut out = format!(
        "victory scope feed\npid {}\nup {} s\nkinds {}\n\n",
        std::process::id(),
        now.duration_since(started).as_secs(),
        store.kinds.len()
    );
    for (k, kind) in &store.kinds {
        let target = k.split_once(": ").map_or("", |(t, _)| t);
        out.push_str(&format!("@ {} s ago | {target}\n", now.duration_since(kind.at).as_secs()));
        for line in &kind.lines {
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

/// Starts the feed: the store, and the thread that writes it each second.
/// False when it is off or has nowhere to go.
pub(crate) fn start() -> bool {
    if std::env::var_os("VICTORY_SCOPE").is_some_and(|v| v == "0") {
        return false;
    }
    let Some(dir) = dir() else { return false };
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    *STORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Store::default());
    let pid = std::process::id();
    let started = Instant::now();
    std::thread::Builder::new()
        .name("victory-scope-feed".into())
        .spawn(move || {
            let (path, part) = (dir.join(format!("{pid}.txt")), dir.join(format!("{pid}.txt.part")));
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let text = {
                    let store = STORE.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(store) = store.as_ref() else { return };
                    render(store, started)
                };
                if std::fs::write(&part, text).is_ok() {
                    let _ = std::fs::rename(&part, &path);
                }
            }
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_its_target_and_words_before_the_numbers() {
        assert_eq!(key("victory_gpu::host", "texture detiling per frame: on the PC 0.01 ms"), "victory_gpu::host: texture detiling per frame: on the PC");
        assert_eq!(key("t", "12 things"), "t: ");
    }

    #[test]
    fn tables_stay_under_their_heading_and_a_new_heading_replaces_the_old() {
        *STORE.lock().unwrap() = Some(Store::default());
        note("victory_gpu::cardmeter: card time by pipeline, 65.2 ms\n");
        note("victory_gpu::cardmeter:   pipeline 2.02 ms: [compute a]");
        note("victory_gpu::cardmeter:   pipeline 1.00 ms: [compute b]");
        note("victory_gpu::host: something else 3");
        note("victory_gpu::cardmeter: card time by pipeline, 60.0 ms");
        note("victory_gpu::cardmeter:   pipeline 3.00 ms: [compute c]");
        let store = STORE.lock().unwrap();
        let store = store.as_ref().unwrap();
        assert_eq!(store.kinds.len(), 2);
        let kind = &store.kinds["victory_gpu::cardmeter: card time by pipeline,"];
        assert_eq!(kind.lines, ["card time by pipeline, 60.0 ms", "  pipeline 3.00 ms: [compute c]"]);
        let text = render(store, Instant::now());
        assert!(text.contains("| victory_gpu::host\nsomething else 3\n"));
    }
}
