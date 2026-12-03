# The title's hidden Graphics settings tab

Research of 2026-12-03. Nothing is built yet.

## What it is

The title ships a Graphics section in its own Settings menu, hidden on the
console. It has about 76 visible rows (the screenshot the user brought shows
"16 / 76"), among them Decal quality, Deep surface quality, Screen-space sun
shadows, Upscaling sharpness, Fur quality, Grass draw distance, Hair memory
budget, Hair simulation quality, Level of detail distance and Texture
streaming quality. The same setting names appear in a datamine of the console
versions' settings (Texture streaming quality is Medium on Series X and Low on
Series S; Hair simulation quality is High on Series X and Low on Series S):
<https://videocardz.com/newz/gta-vi-console-graphics-settings-revealed-ps5-pro-features-ultra-ray-tracing-bvh-quality>.

## Who did it before, and what they found

All of it is from AwkGrep256's work in the upstream VIctory projects. The pages
now answer HTTP 451 (taken down by a legal notice on 2026-12-01), so only
search-engine summaries of them could be read; no code from them is in any tree
on this PC (`MENU_GRAPHICS` is in neither VIctory-NVIDIA-main, Darner nor TZ-VI).

- Marvisak/VIctory issues #2842 and #2862, "Native Graphics settings on
  Windows": the hidden tab was restored on title build 1.0.2.1. In Series X
  mode, the title's own section-registration call adds it right after Video.
  Opening and browsing it worked. **Confirming a change to a stock row could
  crash the title**, because a change can reach the code that rebuilds render
  targets. The stock menu reads typed settings from the title's schema and saves
  through the `SettingsProfileSettings` save container. Row text: 38 of 38 Video
  IDs were found, 0 of 133 Graphics IDs (the labels' source was not found then).
- Marvisak/VIctory pull request #2863 (draft, 2026-11-25):
  `VICTORY_MENU_GRAPHICS=1` registers the hidden section after Video through the
  title's existing menu code; `VICTORY_MENU_ROW_TRACE=1` records the row IDs;
  `VICTORY_MENU_TRACE=1` logs section registration, controller changes and the
  save path. Byte-pattern checked; a build that does not match is left alone.
  Its warning: the tab is for browsing only.
- trustno1-coder/VIctory-NVIDIA pull request #1382: our own rows (DLSS, frame
  generation, Series X/S picture, DLSS model) in the native Graphics tab, typed
  settings shared with F1 (`ListSetting::of::<T>()`), the stock rows' factory
  kept blocked. Darner keeps only the design note: `docs/native-graphics-proposal.md`.

The user's screenshot shows real labels and values, so someone has since got
the labels to show. Who, and whether changing a row is safe there, is not known.

## What is safe, and the plan

The save files already pass through our code (`tzvi-gpu` `save_share.rs` knows
the `SettingsProfileSettings` container). A crash on confirm would end the run;
whether it can leave a bad settings save behind is not known, so keep a copy of
that container before trying rows.

1. **Show the tab, read only.** Find the title's section-registration call for
   Video at start by a short byte pattern (as `game_actions.rs` finds the
   trainer's sites), and call it once more for Graphics. One switch,
   `TZVI_MENU_GRAPHICS=1`; deleted or 0, the title is untouched. A build whose
   bytes differ logs it and does nothing. Nothing of the title goes into the
   repository: the pattern lives only in code, as short as the trainer's.
2. **Labels.** Trace the text lookup of the Graphics rows' IDs (the 0 of 133)
   and find where their strings come from.
3. **Changing rows.** One row at a time, starting with the ones that only scale
   work (Grass draw distance, Level of detail distance, Fur quality) and then
   the memory ones (Texture streaming quality, Hair memory budget). A row whose
   confirm rebuilds render targets stays read-only until that path is safe.
4. **Measure** each memory row in the same street spot: the ledger line and fps
   at each step against the title's default.

Steps 1 to 3 need the title running under a debugger or our trace switches;
this is reverse-engineering work on the user's own copy, done at run time, as
the trainer's sites were.

## Looked at in the running game (2026-12-03, pid 4236)

- The executable on disk holds none of the row names as plain text ("Hair
  simulation", "Texture streaming" and the like: 0).
- A read-only scan of the running process's memory (about 43 GB of committed,
  readable pages, UTF-8 and UTF-16) found none of "Hair simulation quality",
  "Texture streaming quality", "Grass draw distance" or the help line. As a
  check it also found none of "Subtitles", "Brightness" or "CONTROL SCHEME",
  which the menu shows. So the menu's text is not kept as plain strings in
  memory: it is encoded, or read only while the menu is open. Searching memory
  for text cannot find the tab; the way in is the code that registers the
  menu's sections (step 1 above).
