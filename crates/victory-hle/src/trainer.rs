//! The trainer's actions (INS, `victory-gpu`'s `host/trainer.rs`), done by the title's own code on the title's
//! own thread. Ported from ProjectLeonida/mandy (`d3d12/apps/leonida/src/game_actions.rs`, GPL-3.0); the call
//! context of natives and the model keys of vehicles are kylepelham/El1xr's findings (`modmenu/`, GPL-3.0),
//! as mandy credits them.
//!
//! The title has a cheat system of its own, and the functions its cheats call take plain arguments: a ped and a
//! wanted level, an hour, a weather type. `victory_loader::game_actions` finds them by the patterns of their code
//! and turns the title's once-an-update call of its cheat input function into a call of [`frame_hook`]. The menu
//! (the presenting thread) only queues a request (`victory_gpu::trainer::ask`); the hook hands the title's
//! deferred-call queue (the one its own cheats go through) a function of ours, and that function does what was
//! asked where the title would run a cheat. Nothing of the title is called from a thread of ours.
//!
//! Single player only: nothing here touches money, other players or anything online.
//!
//! On by default; `VICTORY_TRAINER=0`: no hook, no menu, the title's code as it was. mandy kept its copy off by
//! default until it was seen to work in the title; this one is not yet either (2026-12-02). If a run crashes in
//! the title's cheat update or deferred queue, `VICTORY_TRAINER=0` is the first thing to try.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use victory_gpu::trainer::{self as menu, Request};
use victory_loader::game_actions::{self as places, Site, Sites};
use victory_loader::natives::{self, Natives};

/// The title's deferred call takes four words: what the function is given, the function, how its argument is
/// copied into the queue and how the copy is dropped (the pattern of `Site::Defer` fills them in that order).
#[repr(C)]
struct Closure {
    data: *mut u32,
    call: unsafe extern "win64" fn(*mut u32),
    copy: unsafe extern "win64" fn(*mut u32, *const u32),
    drop: unsafe extern "win64" fn(*mut u32),
}

/// The title's functions, each at the address its pattern gave.
struct Game {
    base: usize,
    size: usize,
    sites: Sites,
    cheats_update: unsafe extern "win64" fn(),
    defer: unsafe extern "win64" fn(u32, *const Closure),
    natives: Natives,
}

static GAME: OnceLock<Game> = OnceLock::new();
/// A panic in our work: nothing more is done in the title.
static BROKEN: AtomicBool = AtomicBool::new(false);
/// The update god mode was last given to the title at (a ped made anew after a death is not invincible).
static GOD_AT: AtomicU64 = AtomicU64::new(0);
/// The deferred call copies four bytes of this; what they are does not matter.
static TICKET: AtomicU64 = AtomicU64::new(0);

/// How many of the title's updates apart god mode is given again while it is on.
const GOD_EVERY: u64 = 60;
/// How many updates apart the menu's numbers (wanted level, hour) are read again while the menu is open.
const READ_EVERY: u64 = 15;

/// The title's cheat for health and armour.
pub const CHEAT_HEALTH: u32 = 2;

/// Natives by their hash in modpapi/scripthook-vi's native database (CC BY 4.0), as mandy uses them.
const PLAYER_PED_ID: u64 = 0x6471_F11F_F69D_8A77;
const SET_ENTITY_INVINCIBLE: u64 = 0x3BD9_0347_5A3C_78C9;
const SET_ENTITY_COORDS: u64 = 0xF9F5_FD94_F97B_C258;
const CLEAR_PLAYER_WANTED_LEVEL: u64 = 0x6D73_8559_B1B4_6693;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;

/// The most argument slots a native call passes.
const NATIVE_SLOTS: usize = 32;

/// A native's call context as its handler reads it: the argument slots, where the results go, and the argument
/// count; room after it for fields some handlers may use.
#[repr(C)]
struct CallContext {
    args: *mut u64,
    ret: *mut u64,
    count: i32,
    rest: [u32; 23],
}

/// Argument or result slots, 16-byte aligned: a vector is four packed floats in two slots, which a handler may
/// move with aligned loads and stores.
#[repr(C, align(16))]
struct Slots([u64; NATIVE_SLOTS]);

/// Calls the native handler at `entry` with `args`; its first four result slots.
///
/// # Safety
/// `entry` is a native handler of the title, called on a title thread with the arguments that native takes.
unsafe fn call_native(entry: usize, args: &[u64]) -> [u64; 4] {
    let mut slots = Slots([0; NATIVE_SLOTS]);
    let n = args.len().min(NATIVE_SLOTS);
    slots.0[..n].copy_from_slice(&args[..n]);
    let mut ret = Slots([0; NATIVE_SLOTS]);
    let mut context = CallContext { args: slots.0.as_mut_ptr(), ret: ret.0.as_mut_ptr(), count: n as i32, rest: [0; 23] };
    // SAFETY: the caller's contract: a handler, which takes one call context.
    let handler: unsafe extern "win64" fn(*mut CallContext) = unsafe { std::mem::transmute(entry) };
    // SAFETY: as above; the context and its slots live through the call.
    unsafe { handler(&mut context) };
    [ret.0[0], ret.0[1], ret.0[2], ret.0[3]]
}

/// Jenkins one-at-a-time of the lower-cased name: the title's hash of names (its weather types').
pub fn joaat(name: &str) -> u32 {
    let mut h = 0u32;
    for c in name.to_ascii_lowercase().bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// A model's key in the title: the low 64 bits of MurmurHash3_x64_128 (seed 0) of its lower-cased name.
pub fn model_key(name: &str) -> u64 {
    murmur3_x64_128_low(&name.to_ascii_lowercase().into_bytes())
}

/// The first 64 bits (h1) of MurmurHash3_x64_128 of `data` with seed 0 (Austin Appleby's public-domain
/// algorithm, written from its definition).
fn murmur3_x64_128_low(data: &[u8]) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
        k ^= k >> 33;
        k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^ (k >> 33)
    }
    let mix1 = |k: u64| k.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    let mix2 = |k: u64| k.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    let (mut h1, mut h2) = (0u64, 0u64);
    let blocks = data.chunks_exact(16);
    let tail = blocks.remainder();
    for block in blocks {
        let k1 = u64::from_le_bytes(block[..8].try_into().unwrap_or_default());
        let k2 = u64::from_le_bytes(block[8..].try_into().unwrap_or_default());
        h1 ^= mix1(k1);
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
        h2 ^= mix2(k2);
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let word = |bytes: &[u8]| bytes.iter().rev().fold(0u64, |v, &b| v << 8 | u64::from(b));
    if tail.len() > 8 {
        h2 ^= mix2(word(&tail[8..]));
    }
    if !tail.is_empty() {
        h1 ^= mix1(word(&tail[..tail.len().min(8)]));
    }
    h1 ^= data.len() as u64;
    h2 ^= data.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1.wrapping_add(h2)
}

/// Where a vehicle cheat's handler at `at` calls, if it is one: `sub rsp, 28h; mov rcx, imm64` (the model's key),
/// then `call rel32`.
fn spawn_call_target(code: &[u8], at: usize) -> Option<usize> {
    let code = code.get(..19)?;
    if code[..6] != [0x48, 0x83, 0xEC, 0x28, 0x48, 0xB9] || code[14] != 0xE8 {
        return None;
    }
    let rel = i32::from_le_bytes(code[15..19].try_into().ok()?);
    (at + 19).checked_add_signed(rel as isize)
}

/// Reads and writes of the title's memory that fail instead of faulting.
mod mem {
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn ReadProcessMemory(process: isize, address: usize, buffer: *mut u8, size: usize, read: *mut usize) -> i32;
        fn WriteProcessMemory(process: isize, address: usize, buffer: *const u8, size: usize, written: *mut usize)
        -> i32;
    }

    pub fn read(address: usize, out: &mut [u8]) -> bool {
        let mut got = 0usize;
        // SAFETY: a read of the own process into a buffer of `out.len()` bytes.
        let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), address, out.as_mut_ptr(), out.len(), &mut got) };
        ok != 0 && got == out.len()
    }

    pub fn read_u32(address: usize) -> Option<u32> {
        let mut b = [0u8; 4];
        read(address, &mut b).then(|| u32::from_le_bytes(b))
    }

    pub fn read_u64(address: usize) -> Option<u64> {
        let mut b = [0u8; 8];
        read(address, &mut b).then(|| u64::from_le_bytes(b))
    }

    pub fn read_vec(address: usize, len: usize) -> Option<Vec<u8>> {
        let mut data = vec![0u8; len];
        read(address, &mut data).then_some(data)
    }

    pub fn write(address: usize, data: &[u8]) -> bool {
        let mut put = 0usize;
        // SAFETY: a write into the own process from a buffer of `data.len()` bytes.
        let ok = unsafe { WriteProcessMemory(GetCurrentProcess(), address, data.as_ptr(), data.len(), &mut put) };
        ok != 0 && put == data.len()
    }
}

fn valid_time(hour: i32, minute: i32, second: i32) -> bool {
    (0..24).contains(&hour) && (0..60).contains(&minute) && (0..60).contains(&second)
}

impl Game {
    fn at(&self, site: Site) -> Option<usize> {
        self.sites.get(site).map(|rva| self.base + rva)
    }

    fn inside(&self, address: usize) -> bool {
        (self.base..self.base + self.size).contains(&address)
    }

    /// The player's ped, when there is one.
    fn ped(&self) -> Option<usize> {
        let ped = mem::read_u64(self.at(Site::PlayerPed)?)? as usize;
        (ped > 0x10000).then_some(ped)
    }

    /// Hour, minute, second.
    fn clock(&self) -> Option<(i32, i32, i32)> {
        let b = mem::read_vec(self.at(Site::ClockTime)?, 12)?;
        let n = |i: usize| i32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
        valid_time(n(0), n(1), n(2)).then(|| (n(0), n(1), n(2)))
    }

    /// The hashes of the title's weather types' names, when its table is loaded.
    fn weather_types(&self) -> Option<Vec<u32>> {
        let count = mem::read_u32(self.at(Site::Weather)?)? as usize;
        let types = mem::read_u64(self.at(Site::WeatherTypes)?)? as usize;
        if count == 0 || count > 256 || types < 0x10000 {
            return None;
        }
        (0..count).map(|i| mem::read_u32(types + i * places::WEATHER_TYPE_STRIDE)).collect()
    }

    /// The wanted level of the ped at `ped`.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn wanted_level(&self, ped: usize) -> Option<i32> {
        // SAFETY: the address of the title's function, found by its pattern.
        let get: unsafe extern "win64" fn(u32) -> usize = unsafe { std::mem::transmute(self.at(Site::WantedGet)?) };
        let id = mem::read_u32(ped + places::ENTITY_ID_AT)?;
        // SAFETY: the title's own lookup, called as the title's wanted-level function calls it.
        let state = unsafe { get(id) };
        if state < 0x10000 {
            return None;
        }
        mem::read_u32(state + self.sites.get(Site::WantedLevelAt)?).map(|level| level as i32)
    }

    /// Calls the native with `hash`; its first four result slots.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call, with the arguments that native takes.
    unsafe fn native(&self, hash: u64, args: &[u64]) -> Result<[u64; 4], String> {
        let rva = self.natives.find(hash).ok_or_else(|| format!("native {hash:#018x} not found in this executable"))?;
        // SAFETY: a handler the scan found in the image; the rest is the caller's contract.
        Ok(unsafe { call_native(self.base + rva as usize, args) })
    }

    /// The player's script reference (two slots).
    ///
    /// # Safety
    /// As [`Game::native`].
    unsafe fn me(&self) -> Result<[u64; 2], String> {
        // SAFETY: forwarded; PLAYER_PED_ID takes nothing.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
        if me[0] == 0 {
            return Err("no player yet".into());
        }
        Ok([me[0], me[1]])
    }

    /// The player's place in the world (GET_ENTITY_COORDS).
    ///
    /// # Safety
    /// As [`Game::native`].
    unsafe fn world_position(&self) -> Option<[f32; 3]> {
        // SAFETY: forwarded.
        let me = unsafe { self.me() }.ok()?;
        // SAFETY: as above; GET_ENTITY_COORDS with the reference's two slots and its flag.
        let out = unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 1]) }.ok()?;
        let place = [out[0] as u32, (out[0] >> 32) as u32, out[1] as u32].map(f32::from_bits);
        place.iter().all(|c| c.is_finite() && c.abs() < 1.0e6).then_some(place)
    }

    /// The model key each vehicle cheat passes (`mov rcx, imm64` at the start of its handler).
    fn note_vehicle_models(&self) {
        let Some(table) = self.at(Site::CheatTable) else { return };
        for index in 0..9 {
            let Some(handler) = mem::read_u64(table + (7 + index) * 8).map(|v| v as usize) else { continue };
            let Some(code) = mem::read_vec(handler, 14) else { continue };
            if code[..6] != [0x48, 0x83, 0xEC, 0x28, 0x48, 0xB9] {
                tracing::info!("trainer: vehicle {} is not a spawn", index + 1);
                continue;
            }
            let key = u64::from_le_bytes(code[6..14].try_into().unwrap_or([0; 8]));
            if key != 0 {
                menu::set_vehicle_key(index, key);
                tracing::info!("trainer: vehicle {} model {key:X}", index + 1);
            }
        }
    }

    /// The title keeps an entity's place at this byte (`vmovaps xmm0, [rax + 70h]` in the position
    /// function). A spawn that returns an entity is moved there, beside the player: the cheat
    /// itself left the only vehicle that appeared up in the air (run 064325).
    const ENTITY_PLACE: usize = 0x70;

    /// Writes the player's place, 5 m to the side, over `entity`'s place when that place already
    /// reads as a position. False when `entity` is not one, and nothing is written then.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn put_beside(&self, entity: usize) -> bool {
        if entity < 0x10000 || !entity.is_multiple_of(8) {
            return false;
        }
        let Some(was) = mem::read_vec(entity + Self::ENTITY_PLACE, 12) else { return false };
        let place = |i: usize| f32::from_le_bytes(was[i..i + 4].try_into().unwrap_or([0; 4]));
        let now = [place(0), place(4), place(8)];
        if !now.iter().all(|c| c.is_finite() && c.abs() < 20_000.0) {
            return false;
        }
        // SAFETY: forwarded.
        let Some([x, y, z]) = (unsafe { self.world_position() }) else { return false };
        let next = [x + 5.0, y, z + 1.0];
        let mut bytes = [0u8; 12];
        for (i, c) in next.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&c.to_le_bytes());
        }
        mem::write(entity + Self::ENTITY_PLACE, &bytes)
    }

    /// The function the title's vehicle cheats call with their model's key, read from their code through the
    /// cheat table. Every handler of that form must call the same function inside the image, two or more of them.
    fn spawn_function(&self) -> Result<usize, String> {
        let table = self.at(Site::CheatTable).ok_or("the title's cheat table was not found")?;
        let mut target = None;
        let mut seen = 0;
        for slot in 0..places::CHEATS as usize {
            let Some(handler) = mem::read_u64(table + slot * 8).map(|v| v as usize) else { continue };
            if !self.inside(handler) {
                continue;
            }
            let Some(code) = mem::read_vec(handler, 19) else { continue };
            let Some(to) = spawn_call_target(&code, handler) else { continue };
            if target.is_some_and(|t| t != to) {
                return Err("the vehicle cheats call different functions".into());
            }
            target = Some(to);
            seen += 1;
        }
        match target {
            Some(to) if seen >= 2 && self.inside(to) => Ok(to),
            _ => Err(format!("the title's vehicle spawn was not found ({seen} cheats of its form)")),
        }
    }

    /// Calls the title's vehicle spawn with `key` and, when that returns an entity, moves it
    /// beside the player. The trailing words say whether the move landed.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn spawn_beside(&self, key: u64) -> Result<String, String> {
        self.ped().ok_or("no player yet")?;
        let spawn = self.spawn_function()?;
        // SAFETY: the function the title's vehicle cheats call, taken from their code.
        let call: unsafe extern "win64" fn(u64) -> usize = unsafe { std::mem::transmute(spawn) };
        // SAFETY: what those cheats do on this thread: the spawn with a model's key.
        let made = unsafe { call(key) };
        // SAFETY: forwarded; a return that is not an entity is left where it is.
        let beside = unsafe { self.put_beside(made) };
        Ok(if beside {
            format!(" beside you ({made:#x})")
        } else {
            format!(" where the game put it (return {made:#x})")
        })
    }

    /// Does one request.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn perform(&self, request: &Request, frame: u64) -> Result<String, String> {
        let missing = "not in this executable (the title's code for it was not found)";
        match *request {
            Request::Cheat(number) => {
                if number >= places::CHEATS {
                    return Err(format!("cheat {number}: the table has {} cheats", places::CHEATS));
                }
                let (Some(dispatch), Some(table)) = (self.at(Site::CheatDispatch), self.at(Site::CheatTable)) else {
                    return Err(missing.into());
                };
                let handler = mem::read_u64(table + number as usize * 8).unwrap_or(0) as usize;
                if !self.inside(handler) {
                    return Err(format!("cheat {number}: the table's entry is not code of the title"));
                }
                // SAFETY: the address of the title's dispatcher, found by its pattern.
                let dispatch: unsafe extern "win64" fn(*const u32) = unsafe { std::mem::transmute(dispatch) };
                // SAFETY: what the title does with a typed cheat: the dispatcher with the cheat's number.
                unsafe { dispatch(&number) };
                Ok(format!("cheat {number} run by the title"))
            }
            Request::Wanted(level) => {
                let level = level.clamp(0, 5);
                let ped = self.ped().ok_or("no player yet")?;
                let set = self.at(Site::WantedSet).ok_or(missing)?;
                // SAFETY: forwarded.
                let now = unsafe { self.wanted_level(ped) }.ok_or("the player has no wanted state")?;
                if now != level {
                    // SAFETY: the address of the title's function, found by its pattern.
                    let set: unsafe extern "win64" fn(usize, i32, u32, u32, u32) = unsafe { std::mem::transmute(set) };
                    // The flags the title's own two cheats pass: (0, 1, 1) to raise, (1, 1, 1) to lower.
                    // SAFETY: the title's function with the player's ped, as its cheats call it.
                    unsafe { set(ped, level, u32::from(level < now), 1, 1) };
                }
                // Cleared, the HUD kept its stars in mandy's run d179: the native resets the ped's state too.
                if level == 0 && self.natives.find(CLEAR_PLAYER_WANTED_LEVEL).is_some() {
                    // SAFETY: forwarded; the reference's two slots.
                    if let Ok(me) = unsafe { self.me() } {
                        let _ = unsafe { self.native(CLEAR_PLAYER_WANTED_LEVEL, &me) };
                    }
                }
                // SAFETY: forwarded.
                let after = unsafe { self.wanted_level(ped) }.unwrap_or(-1);
                menu::WANTED.store(after, Ordering::Relaxed);
                Ok(format!("Wanted level {now} -> {after}"))
            }
            Request::Hour(hour) | Request::Hours(hour) => {
                let set = self.at(Site::ClockSet).ok_or(missing)?;
                let (now, minute, second) = self.clock().ok_or("the clock does not read yet")?;
                let hour = if matches!(request, Request::Hours(_)) { now + hour } else { hour }.rem_euclid(24);
                // SAFETY: the address of the title's function, found by its pattern.
                let set: unsafe extern "win64" fn(i32, i32, i32) = unsafe { std::mem::transmute(set) };
                // SAFETY: the title's own setter of the time of day, three numbers in range.
                unsafe { set(hour, minute, second) };
                menu::HOUR.store(hour, Ordering::Relaxed);
                Ok(format!("Time {hour:02}:{minute:02}"))
            }
            Request::ClockPaused(paused) => {
                let at = self.at(Site::ClockPaused).ok_or(missing)?;
                // The title's own setter is this one store.
                if !mem::write(at, &[u8::from(paused)]) {
                    return Err("the clock's switch could not be written".into());
                }
                menu::CLOCK_PAUSED.store(paused, Ordering::Relaxed);
                Ok(if paused { "Clock stopped" } else { "Clock running" }.into())
            }
            Request::Weather(name) => {
                let types = self.weather_types().ok_or("the weather types are not loaded yet")?;
                let index = types.iter().position(|h| *h == joaat(name)).ok_or_else(|| format!("no weather {name}"))?;
                let force = self.at(Site::WeatherForce).ok_or(missing)?;
                // SAFETY: the address of the title's function, found by its pattern.
                let force: unsafe extern "win64" fn(u32, u32) = unsafe { std::mem::transmute(force) };
                // SAFETY: the title's own function, with a type index below its count and no flag.
                unsafe { force(index as u32, 0) };
                Ok(format!("Weather {name}"))
            }
            Request::WeatherFree => {
                let clear = self.at(Site::WeatherClear).ok_or(missing)?;
                // SAFETY: the address of the title's function, found by its pattern.
                let clear: unsafe extern "win64" fn() = unsafe { std::mem::transmute(clear) };
                // SAFETY: the title's own function, which takes nothing.
                unsafe { clear() };
                Ok("Weather runs again".into())
            }
            Request::Spawn(name) => {
                // SAFETY: forwarded.
                unsafe { self.spawn_beside(model_key(name)) }.map(|beside| format!("Spawned {name}{beside}"))
            }
            Request::Vehicle(key) => {
                // SAFETY: forwarded.
                unsafe { self.spawn_beside(key) }.map(|beside| format!("Spawned {key:X}{beside}"))
            }
            Request::God(on) => {
                GOD_AT.store(frame, Ordering::Relaxed);
                // SAFETY: forwarded.
                let me = unsafe { self.me() }?;
                // SAFETY: as above; SET_ENTITY_INVINCIBLE with the reference's two slots and on or off.
                unsafe { self.native(SET_ENTITY_INVINCIBLE, &[me[0], me[1], u64::from(on)]) }?;
                Ok(if on { "God mode on" } else { "God mode off" }.into())
            }
            Request::Lift(by) => {
                // SAFETY: forwarded.
                let [x, y, z] = unsafe { self.world_position() }.ok_or("the player's place does not read")?;
                // SAFETY: forwarded.
                let me = unsafe { self.me() }?;
                let place = [u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32, u64::from((z + by).to_bits())];
                // The three axis flags off and the area cleared, as mandy calls it.
                // SAFETY: as above; SET_ENTITY_COORDS with its nine slots.
                unsafe { self.native(SET_ENTITY_COORDS, &[me[0], me[1], place[0], place[1], 0, 0, 0, 1, 0]) }?;
                Ok(format!("Moved {by:+.0} m"))
            }
            Request::Info => {
                // SAFETY: forwarded.
                let world = unsafe { self.world_position() };
                Ok(format!(
                    "Player {:x?}, at {world:?}, clock {:?}, natives {}",
                    self.ped(),
                    self.clock(),
                    self.natives.len()
                ))
            }
        }
    }

    /// Our work on the title's thread: what was asked, then what is kept up.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn work(&self) {
        let frame = u64::from(menu::UPDATES.load(Ordering::Relaxed));
        for request in menu::take() {
            // SAFETY: forwarded.
            let said = match unsafe { self.perform(&request, frame) } {
                Ok(line) => line,
                Err(why) => format!("{request:?}: {why}"),
            };
            tracing::info!("trainer: update {frame}: {said}");
            menu::say(said);
        }
        if let Some(ped) = self.ped()
            && self.sites.has(&[Site::WantedGet, Site::WantedLevelAt])
        {
            // SAFETY: forwarded.
            let level = unsafe { self.wanted_level(ped) }.unwrap_or(-1);
            menu::WANTED.store(level, Ordering::Relaxed);
            if menu::NEVER_WANTED.load(Ordering::Relaxed) && level > 0 {
                // SAFETY: forwarded.
                let _ = unsafe { self.perform(&Request::Wanted(0), frame) };
            }
        }
        if let Some((hour, _, _)) = self.clock() {
            menu::HOUR.store(hour, Ordering::Relaxed);
        }
        if menu::GOD.load(Ordering::Relaxed) && frame >= GOD_AT.load(Ordering::Relaxed) + GOD_EVERY {
            // SAFETY: forwarded.
            if let Err(why) = unsafe { self.perform(&Request::God(true), frame) } {
                GOD_AT.store(frame, Ordering::Relaxed);
                tracing::info!("trainer: god mode kept up: {why}");
            }
        }
    }
}

/// Whether the title's thread has something of ours to do at this update.
fn work_waits(frame: u64) -> bool {
    menu::waiting()
        || (frame.is_multiple_of(READ_EVERY) && (menu::open() || menu::NEVER_WANTED.load(Ordering::Relaxed)))
        || (menu::GOD.load(Ordering::Relaxed) && frame >= GOD_AT.load(Ordering::Relaxed) + GOD_EVERY)
}

/// The title's update step calls this in place of its cheat input function.
extern "win64" fn frame_hook() {
    let Some(game) = GAME.get() else { return };
    // SAFETY: the title's own function, called where the title called it, with what it takes: nothing.
    unsafe { (game.cheats_update)() };
    let frame = u64::from(menu::UPDATES.fetch_add(1, Ordering::Relaxed)) + 1;
    if BROKEN.load(Ordering::Relaxed) || !work_waits(frame) {
        return;
    }
    let closure = Closure { data: TICKET.as_ptr().cast(), call: deferred, copy: copy_ticket, drop: drop_ticket };
    // SAFETY: the title's deferred call, as its cheat input function calls it for a typed cheat: the cheats'
    // queue and a closure of four words, which it copies before it returns.
    unsafe { (game.defer)(places::CHEAT_QUEUE, &closure) };
}

/// What the title's queue calls: at once, or at the queue's next point of rest.
unsafe extern "win64" fn deferred(_ticket: *mut u32) {
    let Some(game) = GAME.get() else { return };
    // SAFETY: this is the deferred call, on the title's thread.
    if catch_unwind(AssertUnwindSafe(|| unsafe { game.work() })).is_err() {
        BROKEN.store(true, Ordering::Relaxed);
        menu::say("The trainer stopped: its work in the game failed once (see the log).");
        tracing::warn!("trainer: our work in the title panicked; nothing more is done there");
    }
}

/// Copies the closure's argument into the title's queue.
unsafe extern "win64" fn copy_ticket(to: *mut u32, from: *const u32) {
    if !to.is_null() && !from.is_null() {
        // SAFETY: the queue's storage for one entry and our ticket: four bytes each.
        unsafe { to.write_unaligned(from.read_unaligned()) };
    }
}

unsafe extern "win64" fn drop_ticket(_ticket: *mut u32) {}

/// Finds the title's code in the image just mapped and hooks its cheat update, unless `VICTORY_TRAINER=0`.
/// Nothing is changed in the title otherwise.
///
/// # Safety
/// `base` is the title's executable `info` describes, mapped, and none of its code runs yet.
pub unsafe fn install(base: usize, info: &victory_pe::ImageInfo) {
    if !menu::on() {
        println!("trainer        off (VICTORY_TRAINER=0)");
        return;
    }
    // SAFETY: forwarded from this function's contract; the hook is a function of this program.
    let (sites, hooked) = unsafe { places::install(base, info, frame_hook as extern "win64" fn() as usize) };
    for line in &sites.missing {
        tracing::info!("trainer: not found: {line}");
    }
    if let Err(why) = hooked {
        println!("trainer        off: {why}");
        return;
    }
    let (Some(update), Some(defer)) = (sites.get(Site::CheatsUpdate), sites.get(Site::Defer)) else {
        return;
    };
    let found = sites.count();
    let game = Game {
        base,
        size: info.size_of_image as usize,
        // SAFETY: the addresses of the title's functions, found by their patterns.
        cheats_update: unsafe { std::mem::transmute::<usize, unsafe extern "win64" fn()>(base + update) },
        // SAFETY: as above.
        defer: unsafe { std::mem::transmute::<usize, unsafe extern "win64" fn(u32, *const Closure)>(base + defer) },
        sites,
        // SAFETY: this function's contract: the mapped image, none of its code running yet.
        natives: unsafe { natives::find(base, info) },
    };
    println!(
        "trainer        on (INS in game): {found} of {} places and {} natives found",
        places::SITES,
        game.natives.len()
    );
    game.note_vehicle_models();
    if GAME.set(game).is_ok() {
        menu::HOOKED.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "win64" fn adder(context: *mut CallContext) {
        // SAFETY: `call_native`'s context and slots, alive through the call.
        unsafe {
            let c = &*context;
            let args = std::slice::from_raw_parts(c.args, c.count as usize);
            *c.ret = args.iter().sum();
            *c.ret.add(1) = c.count as u64;
            *c.ret.add(2) = (c.args as usize % 16 + c.ret as usize % 16) as u64;
        }
    }

    #[test]
    fn a_native_call_hands_its_handler_the_slots_and_the_count() {
        // SAFETY: a handler of this test's, which takes one call context.
        let out = unsafe { call_native(adder as unsafe extern "win64" fn(*mut CallContext) as usize, &[1, 2, 3]) };
        assert_eq!(out, [6, 3, 0, 0]);
    }

    #[test]
    fn model_keys_are_murmur3_x64_128_of_the_lower_cased_name() {
        assert_eq!(murmur3_x64_128_low(b""), 0);
        assert_eq!(murmur3_x64_128_low(b"hello"), 0xcbd8_a7b3_41bd_9b02);
        assert_eq!(murmur3_x64_128_low(b"The quick brown fox jumps over the lazy dog"), 0xe34b_bc7b_bc07_1b6c);
        assert_eq!(murmur3_x64_128_low(b"0123456789abcdefXYZ"), 0x99d3_7502_6c4a_901d);
        assert_eq!(model_key("SANCHEZ"), model_key("sanchez"));
    }

    #[test]
    fn a_vehicle_cheat_gives_the_spawn_it_calls() {
        let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0x48, 0xB9, 1, 2, 3, 4, 5, 6, 7, 8, 0xE8];
        code.extend_from_slice(&0x40i32.to_le_bytes());
        assert_eq!(spawn_call_target(&code, 0x1000), Some(0x1000 + 19 + 0x40));
        let mut jump = code.clone();
        jump[14] = 0xE9;
        assert_eq!(spawn_call_target(&jump, 0x1000), None);
        assert_eq!(spawn_call_target(&code[..18], 0x1000), None);
    }

    #[test]
    fn weather_names_hash_as_the_title_hashes_them() {
        assert_eq!(joaat("CLEAR"), joaat("clear"));
        assert_ne!(joaat("RAIN"), joaat("CLEAR"));
    }
}
