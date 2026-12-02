//! `victory scope`: a second window beside a running game, for testing.
//!
//! The game writes its newest log lines of every kind once a second to
//! `%LOCALAPPDATA%\victory\scope\<pid>.txt` (`victory_core::scope`); this
//! shows that file live, a view at a time, and writes `<pid>.cmd` to turn
//! measurements on and off without starting the game again
//! (`victory_gpu::scope`). Nothing here touches the game's process: it only
//! reads and writes those two files.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};

/// The kinds the memory view shows, by words in their heading.
const MEMORY: &[&str] = &[
    "title memory on the card twice",
    "the texture queue's room",
    "windows to the card late",
    "render targets on the card",
    "no card copy for a title buffer",
    "texture blocks",
    "the card's time per frame by kind of list",
];

/// The kinds the time view shows.
const TIME: &[&str] = &[
    "the card's time per frame by kind of list",
    "card time by pipeline",
    "card time of the title's lists",
    "preparing per frame",
    "victory scope:",
];

/// The newest feed written in the last five seconds, or the one of `pid`.
fn feed(dir: &Path, pid: Option<u32>) -> Result<PathBuf> {
    if let Some(pid) = pid {
        return Ok(dir.join(format!("{pid}.txt")));
    }
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        let numbered = path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.parse::<u32>().is_ok());
        if !numbered || path.extension().is_none_or(|e| e != "txt") {
            continue;
        }
        let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else { continue };
        if newest.as_ref().is_none_or(|(t, _)| modified > *t) {
            newest = Some((modified, path));
        }
    }
    match newest {
        Some((t, path)) if t.elapsed().unwrap_or_default() < Duration::from_secs(5) => Ok(path),
        _ => bail!("no game is writing a feed in {} (start TZ-victory.exe first)", dir.display()),
    }
}

/// The blocks of a feed (a heading line `@ … | target`, then its lines).
fn blocks(text: &str) -> (String, Vec<String>) {
    let mut parts = text.split("\n\n");
    let head = parts.next().unwrap_or_default().to_owned();
    (head, parts.filter(|b| !b.trim().is_empty()).map(str::to_owned).collect())
}

/// The blocks a view keeps: those whose first line of text holds one of
/// `words` (case aside), or all of them when `words` is empty.
fn keep<'a>(blocks: &'a [String], words: &[String]) -> Vec<&'a String> {
    blocks
        .iter()
        .filter(|b| {
            let heading = b.lines().nth(1).unwrap_or_default().to_ascii_lowercase();
            words.is_empty() || words.iter().any(|w| heading.contains(&w.to_ascii_lowercase()))
        })
        .collect()
}

/// Sets `name=value` in the game's switches, keeping the others.
fn set(dir: &Path, pid: u32, what: &str) -> Result<()> {
    let Some((name, value)) = what.split_once('=') else {
        bail!("--set wants name=value, e.g. pipelines=1");
    };
    let path = dir.join(format!("{pid}.cmd"));
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> =
        old.lines().filter(|l| l.split_once('=').is_none_or(|(n, _)| n.trim() != name.trim())).map(str::to_owned).collect();
    lines.push(format!("{}={}", name.trim(), value.trim()));
    std::fs::write(&path, lines.join("\n") + "\n").with_context(|| format!("writing {}", path.display()))?;
    println!("Set {}={} for the game (pid {pid}).", name.trim(), value.trim());
    Ok(())
}

pub(crate) fn run(view: &str, find: Vec<String>, pid: Option<u32>, set_to: Option<String>, save: bool, once: bool) -> Result<()> {
    let dir = victory_core::scope::dir().context("no LOCALAPPDATA")?;
    let path = feed(&dir, pid)?;
    let pid = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok()).context("the feed's name")?;
    if let Some(what) = set_to {
        return set(&dir, pid, &what);
    }
    if save {
        let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
        let to = dir.join(format!("saved-{pid}-{stamp}.txt"));
        std::fs::copy(&path, &to).with_context(|| format!("copying to {}", to.display()))?;
        println!("Saved {}", to.display());
        return Ok(());
    }
    let words: Vec<String> = if !find.is_empty() {
        find
    } else {
        match view {
            "memory" => MEMORY.iter().map(|s| s.to_string()).collect(),
            "time" => TIME.iter().map(|s| s.to_string()).collect(),
            "all" => Vec::new(),
            other => bail!("no view {other}: memory, time or all"),
        }
    };
    loop {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let (head, all) = blocks(&text);
        let mut out = String::new();
        if !once {
            // Clear the window and go to its top.
            out.push_str("\x1b[2J\x1b[H");
        }
        out.push_str(&head.replace('\n', "  "));
        out.push_str(&format!("  | view {view}; Ctrl+C to stop\n\n"));
        for block in keep(&all, &words) {
            out.push_str(block);
            out.push_str("\n\n");
        }
        print!("{out}");
        if once {
            return Ok(());
        }
        let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a > Duration::from_secs(10)) {
            println!("The game stopped writing its feed.");
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_keeps_the_blocks_whose_heading_has_its_words() {
        let text = "victory scope feed\npid 1\n\n@ 0 s ago | a\ntexture queue's room 5\n  x\n\n@ 1 s ago | b\nsomething else\n";
        let (head, all) = blocks(text);
        assert!(head.starts_with("victory scope feed"));
        assert_eq!(all.len(), 2);
        let kept = keep(&all, &["Texture Queue".to_string()]);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].contains("  x"));
        assert_eq!(keep(&all, &[]).len(), 2);
    }
}
