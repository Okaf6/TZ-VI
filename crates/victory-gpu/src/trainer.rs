//! What the trainer menu (INS, `host/trainer.rs`) and the title's thread share: the menu asks, the hook of
//! `victory-hle`'s `trainer` does it on the title's own thread at its next update and says how it went.
//!
//! The menu never calls the title; the title's thread never waits for the menu (it only tries the lock).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};

/// The trainer menu is shown: the title gets no keyboard meanwhile (read by the input module).
pub static OPEN: AtomicBool = AtomicBool::new(false);
/// The title's code for the actions was found and its update hooked.
pub static HOOKED: AtomicBool = AtomicBool::new(false);
/// The title's update has run since the hook was made (the world may still load).
pub static UPDATES: AtomicU32 = AtomicU32::new(0);
/// Kept up by the title's thread while on.
pub static GOD: AtomicBool = AtomicBool::new(false);
pub static NEVER_WANTED: AtomicBool = AtomicBool::new(false);
/// The wanted level last read on the title's thread (-1: not yet).
pub static WANTED: AtomicI32 = AtomicI32::new(-1);
/// The hour last read (-1: not yet).
pub static HOUR: AtomicI32 = AtomicI32::new(-1);
pub static CLOCK_PAUSED: AtomicBool = AtomicBool::new(false);
/// The model key each of the title's nine vehicle cheats passes to its spawn, read from that cheat's code.
static VEHICLE_KEYS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

/// Records the model key of vehicle cheat `index` (0 to 8).
pub fn set_vehicle_key(index: usize, key: u64) {
    if let Some(slot) = VEHICLE_KEYS.get(index) {
        slot.store(key, Ordering::Relaxed);
    }
}

/// The model key of vehicle cheat `index`, or 0 when it has not been read.
pub fn vehicle_key(index: usize) -> u64 {
    VEHICLE_KEYS.get(index).map(|slot| slot.load(Ordering::Relaxed)).unwrap_or(0)
}

/// What the menu asks of the title's thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// One of the title's own cheats, by its number in its table (2: health and armour; 7 to 15: vehicles).
    Cheat(u32),
    /// The player's wanted level; 0 clears it.
    Wanted(i32),
    /// The hour of the day, the minute kept.
    Hour(i32),
    /// So many hours on or back.
    Hours(i32),
    ClockPaused(bool),
    /// A weather type by its name (looked up in the title's table).
    Weather(&'static str),
    WeatherFree,
    /// A vehicle by its model name, made by the spawn the title's vehicle cheats call.
    Spawn(&'static str),
    /// A vehicle by the model key one of the title's cheats passes, put beside the player.
    /// The cheat itself leaves the vehicle where that cheat last put one (in the air, run 064325).
    Vehicle(u64),
    /// The player invincible or not (kept up while on).
    God(bool),
    /// The player so many metres above or below where it is.
    Lift(f32),
    /// The player's place into the log.
    Info,
}

static QUEUE: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());
static STATUS: Mutex<String> = Mutex::new(String::new());

/// Asks the title's thread for `request`.
pub fn ask(request: Request) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_back(request);
}

/// What was asked, for the title's thread; never waits for the menu.
pub fn take() -> Vec<Request> {
    QUEUE.try_lock().map(|mut q| q.drain(..).collect()).unwrap_or_default()
}

/// Whether something waits, for the title's thread; never waits for the menu.
pub fn waiting() -> bool {
    QUEUE.try_lock().is_ok_and(|q| !q.is_empty())
}

/// The last thing done or refused, said under the menu.
pub fn say(line: impl Into<String>) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = line.into();
}

pub fn status() -> String {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Whether the trainer is on in this run (`VICTORY_TRAINER=0`: no hook, no menu).
pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_TRAINER").is_none_or(|v| v != "0"))
}

/// Whether the menu has the keyboard.
pub fn open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_is_taken_once_in_order() {
        ask(Request::Wanted(0));
        ask(Request::Hours(1));
        assert!(waiting());
        assert_eq!(take(), vec![Request::Wanted(0), Request::Hours(1)]);
        assert!(take().is_empty());
        say("done");
        assert_eq!(status(), "done");
    }
}
