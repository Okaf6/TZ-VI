//! Where the title's own code for the trainer's game actions is (INS, `victory-gpu`'s `host/trainer.rs`), and
//! the hook that runs them once a frame on the title's own thread (`victory-hle`'s `trainer`).
//!
//! The title has a cheat system of its own: a function reads the pad once a frame (a step of its update), and a
//! typed cheat is run through a table of sixteen handlers that take no argument. That function's one call site
//! becomes a call of ours, which calls it and then hands the title's own deferred-call queue (the one its cheats
//! go through) the work the menu asked for. So an action runs where the title runs its own cheats, never on a
//! thread of ours.
//!
//! Every place is named by a short pattern of its bytes (`??`: any byte) that must be in the image's code
//! exactly once, never by an address; what a place gives (a function, a global a displacement points at, a
//! number) is read from the mapped image. Nothing of the title is here but those patterns, and an executable
//! whose code differs simply has no trainer actions (the menu says so).
//!
//! Ported from ProjectLeonida/mandy (`d3d12/crates/leonida-loader/src/game_actions.rs`, GPL-3.0), which found
//! the places in the 1.0.2.1 executable and saw them work in the running title (its runs d179 and d195).
#![cfg_attr(not(windows), allow(dead_code))]

/// What the actions need of the title, each an offset in its image (or a number read from its code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Site {
    /// The `call` (its first byte) of the cheat input function, in the update step that wraps it.
    HookCall,
    /// The cheat input function: reads the pad, once a frame.
    CheatsUpdate,
    /// The title's deferred call: `(queue, closure)`.
    Defer,
    /// Runs cheat `*index`: `(index: *const u32)`, through the table.
    CheatDispatch,
    /// The table of the sixteen cheat handlers.
    CheatTable,
    /// The global that holds the player's ped.
    PlayerPed,
    /// Sets a ped's wanted level: `(ped, level, bool, bool, bool)`.
    WantedSet,
    /// The wanted state of an entity: `(entity id) -> pointer or null`.
    WantedGet,
    /// Number: where the level is in the wanted state.
    WantedLevelAt,
    /// Sets the time of day: `(hour, minute, second)`.
    ClockSet,
    /// The clock's time: hour, minute, second (`i32` each).
    ClockTime,
    /// The byte that stops the clock.
    ClockPaused,
    /// Forces a weather type now: `(type index, flags)`.
    WeatherForce,
    /// Lets the weather run again: `()`.
    WeatherClear,
    /// The weather state; its first `u32` is the number of types.
    Weather,
    /// The weather's previous, next and forced type index.
    WeatherPrev,
    WeatherNext,
    WeatherForced,
    /// The global that points at the weather types ([`WEATHER_TYPE_STRIDE`] bytes each, the name's hash first).
    WeatherTypes,
}

/// How many [`Site`]s there are.
pub const SITES: usize = Site::WeatherTypes as usize + 1;

/// The queue the title's own cheats are deferred to (`mov ecx, 4` in the pattern of [`Site::Defer`]).
pub const CHEAT_QUEUE: u32 = 4;
/// The cheat table's entries.
pub const CHEATS: u32 = 16;
/// Where an entity keeps its id (`mov ebx, [rsi + 9Ch]` in the pattern of [`Site::WantedSet`]).
pub const ENTITY_ID_AT: usize = 0x9c;
/// The size of a weather type (`imul rax, rax, 38h` in the pattern of [`Site::WeatherTypes`]).
pub const WEATHER_TYPE_STRIDE: usize = 0x38;

/// A pattern of bytes, `None` for `??`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern(Vec<Option<u8>>);

impl Pattern {
    /// Hex bytes and `??` between spaces.
    pub fn parse(text: &str) -> Option<Pattern> {
        let bytes: Option<Vec<Option<u8>>> = text
            .split_ascii_whitespace()
            .map(|t| if t == "??" { Some(None) } else { u8::from_str_radix(t, 16).ok().map(Some) })
            .collect();
        bytes.filter(|b| !b.is_empty() && b[0].is_some()).map(Pattern)
    }

    /// The offsets in `bytes` where the pattern is, at most `most` of them.
    pub fn find(&self, bytes: &[u8], most: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let Some(Some(first)) = self.0.first().copied() else { return out };
        let len = self.0.len();
        if bytes.len() < len {
            return out;
        }
        let mut from = 0;
        while out.len() < most {
            let Some(k) = memchr_first(first, &bytes[from..=bytes.len() - len]) else { break };
            let at = from + k;
            if self.0.iter().zip(&bytes[at..at + len]).all(|(p, b)| p.is_none_or(|p| p == *b)) {
                out.push(at);
            }
            from = at + 1;
            if from > bytes.len() - len {
                break;
            }
        }
        out
    }
}

fn memchr_first(byte: u8, hay: &[u8]) -> Option<usize> {
    hay.iter().position(|b| *b == byte)
}

/// What a place gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    /// The address this many bytes into the pattern.
    At(usize),
    /// The address this many bytes before the pattern: the start of its function (a multiple of 16).
    Back(usize),
    /// What a 32-bit displacement at `at` points to, counted from `next`.
    Rel { at: usize, next: usize },
    /// The 32-bit number at this offset in the pattern.
    Number(usize),
}

struct Place {
    what: &'static str,
    pattern: &'static str,
    takes: &'static [(Site, Take)],
}

/// The places (mandy's, with its readings of each in the comments).
const PLACES: &[Place] = &[
    Place {
        what: "the update step that reads the cheat buttons",
        // sub rsp, 28h; call +7; mov al, 1; add rsp, 28h; ret; push rsi; push rdi; push rbx; sub rsp, 30h; mov esi, [
        pattern: "48 83 EC 28 E8 07 00 00 00 B0 01 48 83 C4 28 C3 56 57 53 48 83 EC 30 8B 35",
        takes: &[(Site::HookCall, Take::At(4)), (Site::CheatsUpdate, Take::At(16))],
    },
    Place {
        what: "the deferred call of a typed cheat",
        // mov ecx, 4; ...; the closure's four words; call defer
        pattern: "B9 04 00 00 00 4C 8D 0D ?? ?? ?? ?? C6 05 ?? ?? ?? ?? 01 48 89 02 4C 89 42 08 4C 8D 05 ?? ?? ?? ?? \
                  4C 89 4A 10 C7 00 00 00 00 00 4C 89 42 18 E8 ?? ?? ?? ??",
        takes: &[(Site::Defer, Take::Rel { at: 48, next: 52 })],
    },
    Place {
        what: "the cheat dispatcher",
        // mov eax, [rcx]; lea rcx, [rax - 10h]; cmp rcx, 3; jae; lea rcx, [toggles]; xor byte; ret; lea rcx, [table]; jmp
        pattern: "8B 01 48 8D 48 F0 48 83 F9 03 73 0C 48 8D 0D ?? ?? ?? ?? 80 34 08 01 C3 48 8D 0D ?? ?? ?? ?? 48 FF 24 C1",
        takes: &[(Site::CheatDispatch, Take::At(0)), (Site::CheatTable, Take::Rel { at: 27, next: 31 })],
    },
    Place {
        what: "the function that gives the player's position",
        // sub rsp, 38h; mov rax, [player]; mov rdx, rcx; test rax, rax; je; vmovaps xmm0, [rax + 70h]
        pattern: "48 83 EC 38 48 8B 05 ?? ?? ?? ?? 48 89 CA 48 85 C0 74 1B C5 F8 28 40 70",
        takes: &[(Site::PlayerPed, Take::Rel { at: 7, next: 11 })],
    },
    Place {
        what: "the function that sets a ped's wanted level",
        // 39 bytes in: mov ebx, [rsi + 9Ch]; ...; call (wanted state); test rax, rax; je; mov r12d, [rax + level]
        pattern: "8B 9E 9C 00 00 00 40 8A AC 24 ?? ?? ?? ?? 89 D7 45 89 C7 45 89 CD 89 D9 E8 ?? ?? ?? ?? 48 85 C0 \
                  0F 84 ?? ?? ?? ?? 44 8B A0 ?? ?? 00 00",
        takes: &[
            (Site::WantedSet, Take::Back(39)),
            (Site::WantedGet, Take::Rel { at: 25, next: 29 }),
            (Site::WantedLevelAt, Take::Number(41)),
        ],
    },
    Place {
        what: "the function that sets the time of day",
        pattern: "56 57 53 48 83 EC 50 C5 FC 10 05 ?? ?? ?? ?? 45 89 C1 41 89 D0 89 CA 48 8D 74 24 30 48 8D 0D ?? ?? ?? ?? 48 8D 3D",
        takes: &[(Site::ClockSet, Take::At(0)), (Site::ClockTime, Take::Rel { at: 31, next: 35 })],
    },
    Place {
        what: "the function that gives the length of a game minute",
        pattern: "80 3D ?? ?? ?? ?? 00 8B 05 ?? ?? ?? ?? 75 ?? C5 FA 10 05 ?? ?? ?? ?? C5 F0 57 C9 31 C9 C5 FA 59",
        takes: &[(Site::ClockPaused, Take::Rel { at: 2, next: 7 })],
    },
    Place {
        what: "the function that forces a weather type",
        pattern: "56 57 48 83 EC 28 39 0D ?? ?? ?? ?? 76 ?? 89 D6 89 CF E8 ?? ?? ?? ?? 89 F2 89 F9 C7 05 ?? ?? ?? ?? \
                  00 00 00 00 83 E2 02 D1 EA E8 ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? \
                  89 3D ?? ?? ?? ?? 89 3D ?? ?? ?? ?? 89 3D ?? ?? ?? ??",
        takes: &[
            (Site::WeatherForce, Take::At(0)),
            (Site::Weather, Take::Rel { at: 8, next: 12 }),
            (Site::WeatherPrev, Take::Rel { at: 61, next: 65 }),
            (Site::WeatherNext, Take::Rel { at: 67, next: 71 }),
            (Site::WeatherForced, Take::Rel { at: 73, next: 77 }),
        ],
    },
    Place {
        what: "the function that lets the weather run again",
        pattern: "48 83 EC 28 C5 F0 57 C9 B9 FF FF FF FF 41 B0 01 C7 05 ?? ?? ?? ?? FF FF FF FF E8",
        takes: &[(Site::WeatherClear, Take::At(0))],
    },
    Place {
        what: "a read of the current weather type's name",
        pattern: "48 8B 0D ?? ?? ?? ?? 48 8D 54 24 ?? 66 41 B8 00 80 C5 F8 2E 05 ?? ?? ?? ?? 0F 97 C0 48 81 C6 ?? ?? ?? ?? \
                  8B 84 87 ?? ?? 00 00 48 6B C0 38 8B 04 01",
        takes: &[(Site::WeatherTypes, Take::Rel { at: 3, next: 7 })],
    },
];

/// What was found: each [`Site`]'s offset in the image (or its number).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sites {
    found: [Option<usize>; SITES],
    /// The places that were not found, or were found more than once.
    pub missing: Vec<String>,
}

impl Sites {
    pub fn get(&self, site: Site) -> Option<usize> {
        self.found[site as usize]
    }

    pub fn count(&self) -> usize {
        self.found.iter().flatten().count()
    }

    pub fn has(&self, sites: &[Site]) -> bool {
        sites.iter().all(|s| self.get(*s).is_some())
    }
}

/// Where the pattern is in `code` (offset in the image), if it is there exactly once.
fn once(pattern: &Pattern, code: &[(usize, &[u8])]) -> Result<(usize, usize), &'static str> {
    let mut found = None;
    for (section, &(start, bytes)) in code.iter().enumerate() {
        for offset in pattern.find(bytes, 2) {
            if found.is_some() {
                return Err("is there more than once");
            }
            found = Some((section, start + offset));
        }
    }
    found.ok_or("is not there")
}

/// The sites of an image whose executable sections are `code` (offset in the image, bytes).
pub fn resolve(code: &[(usize, &[u8])], image_size: usize) -> Sites {
    let mut sites = Sites::default();
    for place in PLACES {
        let Some(pattern) = Pattern::parse(place.pattern) else {
            sites.missing.push(format!("{}: its pattern does not read", place.what));
            continue;
        };
        let (section, at) = match once(&pattern, code) {
            Ok(found) => found,
            Err(why) => {
                sites.missing.push(format!("{}: its code {why} in this executable", place.what));
                continue;
            }
        };
        let (start, bytes) = code[section];
        let here = &bytes[at - start..];
        let u32_at = |offset: usize| -> Option<u32> { Some(u32::from_le_bytes(here.get(offset..offset + 4)?.try_into().ok()?)) };
        let taken: Option<Vec<(Site, usize)>> = place
            .takes
            .iter()
            .map(|&(site, take)| {
                let value = match take {
                    Take::At(offset) => at + offset,
                    Take::Back(offset) => at.checked_sub(offset).filter(|start| start.is_multiple_of(16))?,
                    Take::Rel { at: disp, next } => {
                        let target = (at + next) as i64 + i64::from(u32_at(disp)? as i32);
                        usize::try_from(target).ok().filter(|t| *t > 0 && *t < image_size)?
                    }
                    Take::Number(offset) => u32_at(offset)? as usize,
                };
                Some((site, value))
            })
            .collect();
        match taken {
            Some(taken) => taken.into_iter().for_each(|(site, value)| sites.found[site as usize] = Some(value)),
            None => sites.missing.push(format!("{}: it does not lead where it should", place.what)),
        }
    }
    sites
}

/// `IMAGE_SCN_MEM_EXECUTE`.
pub(crate) const SCN_MEM_EXECUTE: u32 = 0x2000_0000;

/// The executable sections of the image mapped at `base`.
///
/// # Safety
/// `base` is the mapped image `info` describes, and nothing writes its code meanwhile.
pub(crate) unsafe fn code_of(base: usize, info: &victory_pe::ImageInfo) -> Vec<(usize, &'static [u8])> {
    info.sections
        .iter()
        .filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0)
        .filter(|s| u64::from(s.rva) + u64::from(s.virtual_size) <= u64::from(info.size_of_image))
        // SAFETY: a section of the mapped image, readable, which stays mapped for the process.
        .map(|s| (s.rva as usize, unsafe { std::slice::from_raw_parts((base + s.rva as usize) as *const u8, s.virtual_size as usize) }))
        .collect()
}

/// `jmp [rip + 0]` and the address it jumps to: 14 bytes of code that reach anywhere.
fn far_jump(to: usize) -> [u8; 14] {
    let mut code = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    code[6..].copy_from_slice(&(to as u64).to_le_bytes());
    code
}

/// The 32-bit distance of a `call` at `call` (its first byte) to `to`, if it reaches.
fn call_distance(call: usize, to: usize) -> Option<[u8; 4]> {
    i32::try_from(to as i64 - (call as i64 + 5)).ok().map(i32::to_le_bytes)
}

/// Finds the sites in the image mapped at `base` and makes the title's call of its cheat input function a call
/// of `hook` (a function without arguments in the title's calling convention, which calls
/// [`Site::CheatsUpdate`] itself). `Err` says why nothing was changed.
///
/// # Safety
/// `base` is the mapped image `info` describes, no title code runs yet, and `hook` stays valid for the process.
#[cfg(windows)]
pub unsafe fn install(base: usize, info: &victory_pe::ImageInfo, hook: usize) -> (Sites, Result<(), String>) {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: forwarded from this function's contract.
    let code = unsafe { code_of(base, info) };
    let sites = resolve(&code, info.size_of_image as usize);
    let (Some(call), Some(_), Some(_)) = (sites.get(Site::HookCall), sites.get(Site::CheatsUpdate), sites.get(Site::Defer)) else {
        return (sites, Err("the title's cheat update or its deferred call was not found".into()));
    };
    let Some(stub) = crate::console_insn::near(base + call) else {
        return (sites, Err("no free memory near the title's code for the hook".into()));
    };
    let Some(distance) = call_distance(base + call, stub) else {
        return (sites, Err("the hook's code is out of reach of the call".into()));
    };
    // SAFETY: `stub` is fresh writable memory of ours.
    unsafe { std::ptr::copy_nonoverlapping(far_jump(hook).as_ptr(), stub as *mut u8, 14) };
    let at = base + call + 1;
    // SAFETY: the pattern was found there; four bytes of the title's code.
    let there = unsafe { std::slice::from_raw_parts(at as *const u8, 4) };
    if there != [0x07, 0, 0, 0] {
        return (sites, Err("the call is not the one expected".into()));
    }
    let mut old = 0;
    // SAFETY: the place is in the image's code and no title code runs yet.
    if unsafe { VirtualProtect(at as *const _, 4, PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return (sites, Err("Windows would not make the call writable".into()));
    }
    // SAFETY: made writable above; the title has not started.
    unsafe {
        std::ptr::copy_nonoverlapping(distance.as_ptr(), at as *mut u8, 4);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 4);
        FlushInstructionCache(GetCurrentProcess(), stub as *const _, 14);
    }
    (sites, Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes_of(pattern: &str) -> Vec<u8> {
        pattern.split_ascii_whitespace().map(|t| u8::from_str_radix(t, 16).unwrap_or(0)).collect()
    }

    fn place_at(i: usize) -> usize {
        let back = PLACES[i].takes.iter().find_map(|t| match t.1 {
            Take::Back(offset) => Some(offset),
            _ => None,
        });
        i * 0x400 + 0x40 + back.unwrap_or(0)
    }

    fn image() -> Vec<u8> {
        let mut code = vec![0xCCu8; 0x1000 + PLACES.len() * 0x400];
        for (i, place) in PLACES.iter().enumerate() {
            let bytes = bytes_of(place.pattern);
            code[place_at(i)..][..bytes.len()].copy_from_slice(&bytes);
        }
        code
    }

    #[test]
    fn a_pattern_finds_its_bytes_with_any_byte_where_it_says_so() {
        let p = Pattern::parse("48 ?? 05").unwrap();
        assert_eq!(p.find(&[1, 0x48, 9, 5, 0x48, 7, 5, 0x48], 4), vec![1, 4]);
        assert_eq!(p.find(&[0x48, 9], 4), Vec::<usize>::new());
        assert!(Pattern::parse("?? 01").is_none());
        assert!(Pattern::parse("zz").is_none());
    }

    #[test]
    fn every_place_reads_and_every_site_is_taken_once() {
        let mut seen = Vec::new();
        for place in PLACES {
            let tokens: Vec<&str> = place.pattern.split_ascii_whitespace().collect();
            assert!(Pattern::parse(place.pattern).is_some(), "{}", place.what);
            for &(site, take) in place.takes {
                assert!(!seen.contains(&site), "{site:?} twice");
                seen.push(site);
                if let Take::Rel { at, .. } = take {
                    assert!(tokens[at..at + 4].iter().all(|t| *t == "??"), "{site:?}");
                }
            }
        }
        assert_eq!(seen.len(), SITES);
    }

    #[test]
    fn sites_are_found_wherever_they_lie() {
        let code = image();
        let sites = resolve(&[(0x1000, &code[..])], 0x10_0000);
        assert!(sites.missing.is_empty(), "{:?}", sites.missing);
        assert_eq!(sites.count(), SITES);
        let hook = PLACES.iter().position(|p| p.takes.iter().any(|t| t.0 == Site::HookCall)).unwrap();
        assert_eq!(sites.get(Site::HookCall), Some(0x1000 + place_at(hook) + 4));
        assert_eq!(sites.get(Site::WantedSet).unwrap() % 16, 0);
    }

    #[test]
    fn a_place_twice_or_missing_is_said_and_left_out() {
        let mut code = image();
        code[place_at(0)] ^= 0xFF;
        let sites = resolve(&[(0x1000, &code[..]), (0x10_0000, &image()[..])], 0x20_0000);
        // Every place but the first is in both copies now: there twice.
        assert!(sites.get(Site::Defer).is_none());
        assert!(sites.missing.iter().any(|m| m.contains("more than once")));
    }

    /// With `VICTORY_GAME_DIR` set to the folder of the game: every site is found in its executable, once.
    #[test]
    fn the_retail_executable_has_every_site() {
        let Some(dir) = std::env::var_os("VICTORY_GAME_DIR") else {
            eprintln!("SKIP: VICTORY_GAME_DIR is not set");
            return;
        };
        let Ok(data) = std::fs::read(std::path::Path::new(&dir).join("game_scarlett_master.exe")) else {
            eprintln!("SKIP: no game_scarlett_master.exe there");
            return;
        };
        let info = victory_pe::ImageInfo::parse(&data).expect("a PE image");
        let code: Vec<(usize, &[u8])> = info
            .sections
            .iter()
            .filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0)
            .map(|s| (s.rva as usize, &data[s.file_offset as usize..][..s.file_size.min(s.virtual_size) as usize]))
            .collect();
        let sites = resolve(&code, info.size_of_image as usize);
        assert!(sites.missing.is_empty(), "{:?}", sites.missing);
        eprintln!("{} sites found", sites.count());
    }

    #[test]
    fn a_far_jump_holds_its_target() {
        let j = far_jump(0x1122_3344_5566_7788);
        assert_eq!(&j[..6], &[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(u64::from_le_bytes(j[6..].try_into().unwrap()), 0x1122_3344_5566_7788);
        assert_eq!(call_distance(0x1000, 0x1005), Some([0; 4]));
    }
}
