//! Switches `victory scope` turns on and off while the title runs.
//!
//! The scope (`victory scope`, a second window beside the game, for testing)
//! reads the live feed `victory_core::scope` writes, and writes the
//! switches here to `%LOCALAPPDATA%\victory\scope\<pid>.cmd`, one `name=value`
//! a line. A thread of ours reads that file once a second; the switches are
//! atomics, so asking one costs a load. Every switch here is a measurement
//! that is off by default because it costs something (the per-pipeline card
//! time: two queries and a resolve at every change of pipeline), so a run no
//! longer has to be started again to measure one thing for a minute.
//!
//! Nothing here changes what the title sees or draws.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The switches, by the name the scope writes.
pub(crate) enum Flag {
    /// The card's time pipeline by pipeline (`cardmeter::pipelines`).
    Pipelines,
}

static PIPELINES: AtomicBool = AtomicBool::new(false);

fn atomic(flag: Flag) -> &'static AtomicBool {
    match flag {
        Flag::Pipelines => &PIPELINES,
    }
}

/// Whether the scope has turned `flag` on. The reading thread starts at the
/// first question.
pub(crate) fn flag(flag: Flag) -> bool {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(start);
    atomic(flag).load(Ordering::Relaxed)
}

/// The file the scope writes the switches to, if there is a place for it.
fn path() -> Option<std::path::PathBuf> {
    if std::env::var_os("VICTORY_SCOPE").is_some_and(|v| v == "0") {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("victory").join("scope").join(format!("{}.cmd", std::process::id())))
}

fn start() {
    let Some(path) = path() else { return };
    let _ = std::thread::Builder::new().name("victory-scope".into()).spawn(move || {
        let mut last = None;
        loop {
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if modified != last {
                last = modified;
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                apply(&text);
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}

/// Sets the switches from the file's text; a switch not named is off.
fn apply(text: &str) {
    let mut pipelines = false;
    for line in text.lines() {
        let Some((name, value)) = line.split_once('=') else { continue };
        let on = value.trim() == "1";
        if name.trim() == "pipelines" {
            pipelines = on;
        }
    }
    let was = PIPELINES.swap(pipelines, Ordering::Relaxed);
    if was != pipelines {
        tracing::info!("victory scope: the card's time by pipeline is now {}", if pipelines { "measured" } else { "not measured" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_come_from_the_file_and_default_to_off() {
        apply("pipelines=1\n");
        assert!(PIPELINES.load(Ordering::Relaxed));
        apply("something=1\n");
        assert!(!PIPELINES.load(Ordering::Relaxed));
        apply(" pipelines = 1 \r\n");
        assert!(PIPELINES.load(Ordering::Relaxed));
        apply("");
        assert!(!PIPELINES.load(Ordering::Relaxed));
    }
}
