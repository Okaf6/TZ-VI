//! The trainer menu (INS): an old-school single-player trainer drawn over the picture, on the right.
//!
//! Insert or F4 opens and closes it. Up and Down (or numpad 8 and 2) move, Left and Right (numpad 4 and 6) change a
//! number, Enter (numpad 5) selects, Backspace (numpad 0) goes back and on the first page closes it. While it is
//! shown the title gets no keyboard (`crate::trainer::OPEN`, read by the input module), as with F1.
//!
//! The menu only asks (`crate::trainer::ask`); `tzvi-hle`'s `trainer` does it on the title's own thread at its
//! next update, through the title's own functions and cheats, and says how it went (the line under the rows).
//! When the title's code was not found (another build) the menu still opens and says so.
//!
//! Keys are gathered every 10 ms on a thread of their own, as the F1 menu's: a frame lasts 50 ms and more and a
//! short press would fall between two. The box is painted again only when something in it changed.

use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;

use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_BACK, VK_DOWN, VK_F4, VK_INSERT, VK_LEFT, VK_NUMPAD0, VK_NUMPAD2, VK_NUMPAD4, VK_NUMPAD5,
    VK_NUMPAD6, VK_NUMPAD8, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::{Host, HostList};
use crate::trainer::{self as t, Request};

/// What a key does in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Toggle,
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
}

static KEYS: Mutex<Vec<Key>> = Mutex::new(Vec::new());

/// Rows shown at once at most.
const ROWS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Main,
    Player,
    Vehicles,
    Time,
    Weather,
}

/// One row of a page.
#[derive(Clone, Copy)]
enum Item {
    Open(&'static str, Page),
    /// A switch: its label, how it reads, what it asks when flipped.
    Switch(&'static str, fn() -> bool, fn(bool)),
    /// A number changed with Left and Right: its label, how it reads, its range, what it asks.
    Number(&'static str, fn() -> i32, i32, i32, fn(i32)),
    Action(&'static str, fn()),
    /// One of the title's nine vehicle cheats. The row names the model key read from that cheat's code.
    Vehicle(u32),
}

impl Item {
    fn label(&self) -> &'static str {
        match *self {
            Item::Open(l, _) | Item::Switch(l, ..) | Item::Number(l, ..) | Item::Action(l, _) => l,
            Item::Vehicle(_) => "Spawn vehicle",
        }
    }

    fn hint(&self) -> &'static str {
        match *self {
            Item::Open(_, Page::Main) => "Player, vehicles, time and weather.",
            Item::Open(_, Page::Player) => "Health, wanted level, and a lift straight up.",
            Item::Open(_, Page::Vehicles) => "The game's own vehicle cheats. Each row names the model it spawns.",
            Item::Open(_, Page::Time) => "The hour, and whether the clock keeps moving.",
            Item::Open(_, Page::Weather) => "Forces one weather type until you let it run.",
            Item::Switch("God mode", ..) => "The player does not take damage. Enter toggles it.",
            Item::Switch("Never wanted", ..) => "Wanted level stays at zero. Enter toggles it.",
            Item::Switch("Stop the clock", ..) => "The time of day stops where it is. Enter toggles it.",
            Item::Switch(..) => "Enter toggles this.",
            Item::Action("Heal and armour", _) => "Fills health and armour, the game's own cheat.",
            Item::Action("Up 10 m", _) => "Moves the player 10 metres up.",
            Item::Action("Up 200 m (skydive)", _) => "Moves the player 200 metres up.",
            Item::Action("Noon", _) => "Sets the time to 12:00, the minute kept.",
            Item::Action("Midnight", _) => "Sets the time to 00:00, the minute kept.",
            Item::Action("One hour on", _) => "Adds one hour.",
            Item::Action("One hour back", _) => "Takes one hour off.",
            Item::Action("Let the weather run", _) => "Stops forcing a weather type.",
            Item::Action(name, _) if name.bytes().all(|b| b.is_ascii_uppercase()) => "Forces this weather until you let it run.",
            Item::Action(name, _) => name,
            Item::Number("Wanted level", ..) => "Left and right set the stars, from 0 to 5.",
            Item::Number("Hour", ..) => "Left and right set the hour. Enter applies it.",
            Item::Number(..) => "Left and right change it.",
            Item::Vehicle(_) => "Enter spawns this model beside you. A row with no model is not a spawn.",
        }
    }
}

fn vehicle_name(index: u32) -> String {
    let key = t::vehicle_key(index as usize);
    if key == 0 {
        format!("Spawn vehicle {}", index + 1)
    } else {
        format!("Spawn {key:X}")
    }
}

/// The title's cheat for health and armour (mandy's reading of the cheat table).
const CHEAT_HEALTH: u32 = 2;

/// Weather names the title's table actually has. Run 064325 (2026-12-02): EXTRASUNNY, CLEAR, FOGGY,
/// SMOG and WINDY came back "no weather"; CLOUDS, OVERCAST, RAIN and THUNDER were applied.
const WEATHER: [&str; 4] = ["CLOUDS", "OVERCAST", "RAIN", "THUNDER"];

fn god(on: bool) {
    t::GOD.store(on, Ordering::Relaxed);
    t::ask(Request::God(on));
}

fn never_wanted(on: bool) {
    t::NEVER_WANTED.store(on, Ordering::Relaxed);
    if on {
        t::ask(Request::Wanted(0));
    }
    t::say(if on { "Never wanted: on" } else { "Never wanted: off" });
}

fn wanted() -> i32 {
    t::WANTED.load(Ordering::Relaxed).max(0)
}

fn hour() -> i32 {
    t::HOUR.load(Ordering::Relaxed).max(0)
}

fn spawn_vehicle(index: u32) {
    let key = t::vehicle_key(index as usize);
    if key == 0 {
        t::say(format!("Vehicle {} is not a spawn in this game", index + 1));
        return;
    }
    t::say(format!("Spawning {key:X} beside you"));
    t::ask(Request::Vehicle(key));
}

/// The rows of a page. Vehicle rows with no model key are left out once any cheat did have one:
/// run 064325 ran cheats 7 to 15 and only the last put a vehicle anywhere.
fn rows(page: Page) -> Vec<Item> {
    let all = items(page);
    if page != Page::Vehicles {
        return all.to_vec();
    }
    let live: Vec<Item> = all
        .iter()
        .copied()
        .filter(|item| matches!(*item, Item::Vehicle(index) if t::vehicle_key(index as usize) != 0))
        .collect();
    if live.is_empty() { all.to_vec() } else { live }
}

macro_rules! weather {
    ($n:literal) => {
        Item::Action(WEATHER[$n], || t::ask(Request::Weather(WEATHER[$n])))
    };
}

fn items(page: Page) -> &'static [Item] {
    match page {
        Page::Main => &[
            Item::Open("Player", Page::Player),
            Item::Open("Vehicles", Page::Vehicles),
            Item::Open("Time", Page::Time),
            Item::Open("Weather", Page::Weather),
        ],
        Page::Player => &[
            Item::Switch("God mode", || t::GOD.load(Ordering::Relaxed), god),
            Item::Action("Heal and armour", || t::ask(Request::Cheat(CHEAT_HEALTH))),
            Item::Switch("Never wanted", || t::NEVER_WANTED.load(Ordering::Relaxed), never_wanted),
            Item::Number("Wanted level", wanted, 0, 5, |n| t::ask(Request::Wanted(n))),
            Item::Action("Up 10 m", || t::ask(Request::Lift(10.0))),
            Item::Action("Up 200 m (skydive)", || t::ask(Request::Lift(200.0))),
        ],
        Page::Vehicles => &[
            Item::Vehicle(0),
            Item::Vehicle(1),
            Item::Vehicle(2),
            Item::Vehicle(3),
            Item::Vehicle(4),
            Item::Vehicle(5),
            Item::Vehicle(6),
            Item::Vehicle(7),
            Item::Vehicle(8),
        ],
        Page::Time => &[
            Item::Number("Hour", hour, 0, 23, |h| t::ask(Request::Hour(h))),
            Item::Action("One hour on", || t::ask(Request::Hours(1))),
            Item::Action("One hour back", || t::ask(Request::Hours(-1))),
            Item::Action("Noon", || t::ask(Request::Hour(12))),
            Item::Action("Midnight", || t::ask(Request::Hour(0))),
            Item::Switch("Stop the clock", || t::CLOCK_PAUSED.load(Ordering::Relaxed), |on| t::ask(Request::ClockPaused(on))),
        ],
        Page::Weather => &[
            weather!(0),
            weather!(1),
            weather!(2),
            weather!(3),
            Item::Action("Let the weather run", || t::ask(Request::WeatherFree)),
        ],
    }
}

fn caption(page: Page) -> &'static str {
    match page {
        Page::Main => "MAIN MENU",
        Page::Player => "PLAYER",
        Page::Vehicles => "VEHICLES",
        Page::Time => "TIME",
        Page::Weather => "WEATHER",
    }
}

fn focused() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// The keys, gathered every 10 ms while one of our windows is in front. While the F1 menu is shown it has the
/// keyboard: only INS is read then.
fn watch_keys() {
    static WATCH: std::sync::Once = std::sync::Once::new();
    WATCH.call_once(|| {
        let _ = std::thread::Builder::new().name("victory-trainer-keys".into()).spawn(|| {
            const WATCHED: [(u16, Key); 14] = [
                (VK_INSERT, Key::Toggle),
                (VK_F4, Key::Toggle),
                (VK_UP, Key::Up),
                (VK_NUMPAD8, Key::Up),
                (VK_DOWN, Key::Down),
                (VK_NUMPAD2, Key::Down),
                (VK_LEFT, Key::Left),
                (VK_NUMPAD4, Key::Left),
                (VK_RIGHT, Key::Right),
                (VK_NUMPAD6, Key::Right),
                (VK_RETURN, Key::Select),
                (VK_NUMPAD5, Key::Select),
                (VK_BACK, Key::Back),
                (VK_NUMPAD0, Key::Back),
            ];
            let mut was = [true; WATCHED.len()];
            // Up and Down repeat while held: after 400 ms, every 120 ms.
            let mut held = [0u32; WATCHED.len()];
            loop {
                std::thread::sleep(Duration::from_millis(10));
                let ours = focused();
                let settings = crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed);
                for (i, &(vk, key)) in WATCHED.iter().enumerate() {
                    // SAFETY: a plain query.
                    let down = ours && unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
                    let wanted = key == Key::Toggle || (t::open() && !settings);
                    let repeats = matches!(key, Key::Up | Key::Down | Key::Left | Key::Right);
                    held[i] = if down { held[i] + 1 } else { 0 };
                    let again = repeats && held[i] > 40 && (held[i] - 40) % 12 == 0;
                    if down && (!was[i] || again) && wanted {
                        KEYS.lock().unwrap_or_else(|e| e.into_inner()).push(key);
                    }
                    was[i] = down;
                }
            }
        });
    });
}

pub(super) struct Trainer {
    page: Page,
    /// The row selected on each page it was on (Back returns to the row it left).
    path: Vec<(Page, usize)>,
    at: usize,
    /// What the box shows, as text; painted again when it changes.
    shown: String,
    layer: Option<(super::ui::Layer, u32)>,
    failed: bool,
}

impl Trainer {
    pub(super) fn new() -> Trainer {
        Trainer { page: Page::Main, path: Vec::new(), at: 0, shown: String::new(), layer: None, failed: false }
    }

    /// A frame was presented: the keys since the last.
    pub(super) fn frame(&mut self) {
        if !t::on() {
            return;
        }
        watch_keys();
        let keys = std::mem::take(&mut *KEYS.lock().unwrap_or_else(|e| e.into_inner()));
        for key in keys {
            self.key(key);
        }
    }

    fn key(&mut self, key: Key) {
        let open = t::open();
        if key == Key::Toggle {
            t::OPEN.store(!open, Ordering::Relaxed);
            return;
        }
        if !open {
            return;
        }
        let items = rows(self.page);
        let n = items.len();
        if self.at >= n {
            self.at = 0;
        }
        match key {
            Key::Up => self.at = (self.at + n - 1) % n,
            Key::Down => self.at = (self.at + 1) % n,
            Key::Back => match self.path.pop() {
                Some((page, at)) => (self.page, self.at) = (page, at),
                None => t::OPEN.store(false, Ordering::Relaxed),
            },
            Key::Left | Key::Right | Key::Select => {
                let by = if key == Key::Left { -1 } else { 1 };
                match items[self.at] {
                    Item::Open(_, page) if key == Key::Select => {
                        self.path.push((self.page, self.at));
                        (self.page, self.at) = (page, 0);
                    }
                    Item::Switch(_, get, set) if key == Key::Select => set(!get()),
                    Item::Number(_, get, low, high, set) => {
                        let to = if key == Key::Select { get() } else { (get() + by).clamp(low, high) };
                        set(to);
                    }
                    Item::Action(_, run) if key == Key::Select => run(),
                    Item::Vehicle(index) if key == Key::Select => spawn_vehicle(index),
                    _ => {}
                }
                if key == Key::Select && !t::HOOKED.load(Ordering::Relaxed) {
                    t::say("The game's code for this was not found in this executable.");
                }
            }
            Key::Toggle => {}
        }
    }

    /// What the box shows now, as text: painted again when this changes.
    fn state(&self) -> String {
        let mut s = format!("{:?} {} {}\n", self.page, self.at, t::status());
        for item in rows(self.page) {
            match item {
                Item::Switch(_, get, _) => s.push(if get() { '1' } else { '0' }),
                Item::Number(_, get, ..) => s.push_str(&get().to_string()),
                Item::Vehicle(index) => s.push_str(&t::vehicle_key(index as usize).to_string()),
                _ => {}
            }
            s.push(',');
        }
        s
    }

    /// Records the copy of the box onto `back`, on the right.
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
    ) {
        if !t::open() || self.failed {
            return;
        }
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let mut changed = false;
        if self.layer.as_ref().is_none_or(|(_, made_for)| *made_for != height) {
            // As the other boxes: the card may still read the old one.
            std::mem::forget(self.layer.take());
            let (w, h) = size(height);
            self.layer = super::ui::Layer::new(host, w, h).map(|l| (l, height));
            self.failed = self.layer.is_none();
            changed = true;
        }
        let state = self.state();
        if state != self.shown {
            self.shown = state;
            changed = true;
        }
        let canvas = changed.then(|| self.paint(height));
        let Some((layer, _)) = &mut self.layer else { return };
        if let Some(canvas) = canvas {
            layer.write(&canvas);
        }
        let (w, h) = (layer.w, layer.h);
        let u = unit(height);
        let margin = (16.0 * u) as i32;
        let at = ((width as i32 - w as i32 - margin).max(0), margin);
        layer.draw(host, &list.list, back, at, (w, h), (width, height), format);
    }

    fn paint(&self, height: u32) -> super::ui::Canvas {
        use super::ui::{Canvas, Face, Font, Rgba, palette::*};
        let u = unit(height);
        let (w, h) = size(height);
        let mut c = Canvas::new(w, h);
        let wf = w as f32;
        let px = |v: f32| (v * u).round() as u32;
        let (banner, bold, body, small) =
            (Font::get(Face::Bold, px(17.0)), Font::get(Face::Bold, px(7.6)), Font::get(Face::Sans, px(7.6)), Font::get(Face::Sans, px(6.4)));
        let blue = Rgba::hex(0x7C3AED);
        let deep = Rgba::hex(0x2E1065);
        // The banner.
        let banner_h = 44.0 * u;
        c.round_rect_with(0.0, 0.0, wf, banner_h, 0.0, |t| blue.mix(deep, t));
        let title = "TZ-VI";
        c.text(banner, (wf - banner.width(title)) / 2.0, (banner_h - banner.height as f32) / 2.0 - 3.0 * u, title, TEXT);
        let sub = "TRAINER";
        c.text(small, (wf - small.width(sub)) / 2.0, banner_h - 12.0 * u, sub, TEXT.alpha(0.8));
        // The caption bar.
        let items = rows(self.page);
        let bar_y = banner_h;
        let bar_h = 14.0 * u;
        c.round_rect(0.0, bar_y, wf, bar_h, 0.0, Rgba::hex(0x000000).alpha(0.92));
        let pad = 6.0 * u;
        let mid = |font: &Font, top: f32, tall: f32| top + (tall - font.height as f32) / 2.0;
        c.text(bold, pad, mid(bold, bar_y, bar_h), caption(self.page), ACCENT);
        let count = format!("{} / {}", self.at + 1, items.len());
        c.text_right(body, wf - pad, mid(body, bar_y, bar_h), &count, TEXT);
        // The rows.
        let row_h = 15.0 * u;
        let first = self.at.saturating_sub(ROWS - 1);
        let mut y = bar_y + bar_h;
        for (i, item) in items.iter().enumerate().skip(first).take(ROWS) {
            let selected = i == self.at;
            let (fill, ink) = if selected { (Rgba::hex(0xF2F2F2).alpha(0.96), Rgba::hex(0x101010)) } else { (Rgba::hex(0x000000).alpha(0.70), TEXT) };
            c.round_rect(0.0, y, wf, row_h, 0.0, fill);
            let label = match *item {
                Item::Vehicle(index) => vehicle_name(index),
                _ => item.label().to_owned(),
            };
            c.text(body, pad, mid(body, y, row_h), &label, ink);
            let right = wf - pad;
            match *item {
                Item::Open(..) => {
                    c.text_right(bold, right, mid(bold, y, row_h), ">", ink);
                }
                Item::Switch(_, get, _) => {
                    let s = 8.0 * u;
                    let (bx, by) = (right - s, y + (row_h - s) / 2.0);
                    c.round_outline(bx, by, s, s, 1.5 * u, 1.0 * u, ink);
                    if get() {
                        c.round_rect(bx + 2.0 * u, by + 2.0 * u, s - 4.0 * u, s - 4.0 * u, 1.0 * u, GOOD);
                    }
                }
                Item::Number(_, get, ..) => {
                    let v = if selected { format!("< {} >", get()) } else { get().to_string() };
                    c.text_right(body, right, mid(body, y, row_h), &v, ink);
                }
                Item::Action(..) | Item::Vehicle(_) => {}
            }
            y += row_h;
        }
        // The bottom bar: what was done last, or what the menu cannot do.
        let foot_h = 26.0 * u;
        c.round_rect(0.0, y, wf, foot_h, 0.0, Rgba::hex(0x000000).alpha(0.85));
        let status = t::status();
        let (line, tone) = if !t::HOOKED.load(Ordering::Relaxed) {
            ("Not hooked: this executable's code was not found.".to_owned(), FAIR)
        } else if t::UPDATES.load(Ordering::Relaxed) == 0 {
            ("Waiting for the game to load.".to_owned(), FAIR)
        } else if status.is_empty() {
            ("Ready.".to_owned(), DIM)
        } else {
            (status, TEXT)
        };
        let line: String = line.chars().take(42).collect();
        c.text(small, pad, y + 3.0 * u, &line, tone);
        let hint: String = items.get(self.at).map(|item| item.hint()).unwrap_or("").chars().take(52).collect();
        c.text(small, pad, y + 13.0 * u, &hint, FAINT);
        c
    }
}

/// The scale of a box: 1 at a picture 540 lines tall.
fn unit(height: u32) -> f32 {
    (height as f32 / 540.0).max(1.0)
}

/// The box's size: the banner, the caption, [`ROWS`] rows and the bottom bar.
fn size(height: u32) -> (u32, u32) {
    let u = unit(height);
    ((250.0 * u) as u32, ((44.0 + 14.0 + 15.0 * ROWS as f32 + 26.0) * u).ceil() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_rows_and_back_returns_to_the_row_it_left() {
        for page in [Page::Main, Page::Player, Page::Vehicles, Page::Time, Page::Weather] {
            assert!(!items(page).is_empty() && items(page).len() <= ROWS, "{page:?}");
        }
        let mut m = Trainer::new();
        t::OPEN.store(true, Ordering::Relaxed);
        m.key(Key::Down);
        m.key(Key::Down);
        m.key(Key::Select);
        assert_eq!((m.page, m.at), (Page::Time, 0));
        m.key(Key::Up);
        assert_eq!(m.at, items(Page::Time).len() - 1);
        m.key(Key::Back);
        assert_eq!((m.page, m.at), (Page::Main, 2));
        m.key(Key::Back);
        assert!(!t::open());
    }
}
