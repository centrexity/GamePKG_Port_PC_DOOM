# DOOM native-services port — plan

## Goal

Migrate the DOOM recipe in GamePKG_Ports from the host-owned builtin
engine (`builtin_engine = "doom-e257a095"`, which no longer exists on any
host this VM has) to a dependency-free Rust guest package using only
GamePKG native services — the same architecture as Twisted Metal 2 and
Blast Corps. Same bar: 100% accurate to the doomgeneric behaviour,
100% Rust, native, no emulation, GamePKG compatibility layer only, no
changes to GamePKG, static, backtick stats overlay, Alt+Enter/Alt+F4
are host behaviour, keyboard + controller, SIMD where it pays.

## Behaviour reference (read-only)

- `host-integration/engines/doom/upstream/` — the full Chocolate DOOM /
  doomgeneric C source (~66k lines): the behaviour reference. The guest
  is an original Rust reimplementation from that behaviour. Do not paste
  C in. Do not copy any other DOOM reimplementation.
- `host-integration/engines/doom/adapters/` — host-side adapter notes
  (angle/endian/fixed/map/music/sound/sprite/video patches): read these
  for known behaviour deltas before porting the matching subsystem.
- `host-integration/engines/doom/music/` — OPL/MUS music backends
  (reference for phase 5 music; the guest will mix through host audio).
- WAD for verification: `~/workspace/gamepkg-ports-staging/doom/DOOM.WAD`
  (registered DOOM.WAD, 11,159,840 bytes, MD5
  1cd63c5ddff1bf8ce844237f580e9cf3, 2194 lumps). Never commit it.

## Host contract (GamePKG 0.1.38)

- SDK doc: `~/workspace/blast/vendor/GamePKG/docs/PORT_SERVICES.md`.
- The injected `gamepkg` module for a game_tick package is mirrored by
  `doom/source/src/gamepkg.rs` (dev shim only; the hostcheck strips it
  and injects the real module from the vendor tree).
- `game_tick(input: u32, state: u64) -> u64`; persistent state in
  `gamepkg::GameState<Option<DoomLoop>>`; one `draw_image` per tick
  (320x200 framebuffer -> 640x400 on the 640x480 canvas).
- WAD through the ROM grant: `grants()` kind 3, `file_rom_view` +
  `scoped_file_read` in 1 MiB chunks, `scoped_file_close`
  (`read_rom_from_grant`, Blast pattern). No direct file access.
- Input: `input_events()` (physical key down/up, USB HID codes) +
  `gamepad(0)`; the `input` word is the host's pad-0 word.
- Audio: `audio_submit_stereo` (48 kHz stereo PCM16, max 1600 samples).
- Saves: `save_read` / `save_write` (single 1 MiB blob).
- Overlay: `draw_rect` + `frame_time_us` (real host only; 3x5 font).

## Guest rules (enforced by the host derive scan)

No Cargo dependencies, no build.rs / proc macros / unsafe, no
`#[derive]` (manual impls everywhere), no direct `std::fs` /
`std::net` / process / env, no `std::arch` or CPUID, SIMD only
through GamePKG `simd_f32x4` / `simd_u32x4` helpers, no macros /
aliases / closures / function pointers / dynamic dispatch in the
guest path the scanner covers. All engine state lives in the
`Doom` struct (no `static mut` — it needs unsafe); the only statics
are the `GameState` cell and `const` tables.

## Layout (`doom/source/src/`)

- `lib.rs` — `game_tick`, `DoomLoop` (persistent tick state),
  `read_rom_from_grant`, input pump, `present()`.
- `doom.rs` — `Doom` (the whole engine state), `Doom::new(wad)`,
  `Doom::tick` (one 35 Hz tic), `render_title` (phase 1).
- `gamepkg.rs` — dev shim only.
- `main.rs` — `doom-dev` headless harness: `--wad`, `--frames`,
  `--title`, `--framehash`.
- `wad.rs` — WAD directory + lump lookup + slices.
- `zone.rs` — zone allocator (tags from `z_zone.h`).
- `fixed.rs` — 16.16 fixed point.
- `tables.rs` — `FINESINE` / `FINECOSINE` / `FINETANGENT` /
  `TANTOANGLE` (+ slope tables), data extracted from `tables.c`.
- `random.rs` — `RNDTABLE` + `M_Random` / `P_Random`.
- `video.rs` — 320x200 paletted framebuffer, PLAYPAL, COLORMAP,
  `to_rgba`.
- `v_video.rs` — patch drawing (`V_DrawPatch`, flipped, block).
- `input.rs` — HID -> DOOM keys, pad word + gamepad mapping.
- `overlay.rs` — backtick stats overlay (3x5 font via `draw_rect`).
- `doom/` (engine, phased below) — `d_main`, `g_game`, `p_*`,
  `r_*`, `m_*`, `s_sound`, `st_*`, `hu_*`, `wi_*`, `f_*`, `am_map`,
  `w_*`, `i_*` replaced by host services, `d_iwad`, `d_mode`,
  `p_saveg`, `m_cheat`, `m_config`, `m_controls`.

## Phases

- **Phase 0 — scaffold (this turn).** Manifest migrated
  (`native_services`, `game_tick`, v0.2.0), guest skeleton,
  `gamepkg.rs` shim, `read_rom_from_grant`, `draw_image` present,
  overlay, `doom-dev` harness, host-faithful stub check
  (`doom-hostcheck.py`, 0 errors), `cargo test --release` passing,
  `check_catalog.py` passing, 0 `#[derive]`. Pushed.
- **Phase 1 — title.** WAD + zone + fixed + tables + random +
  video + patch drawing verified against the WAD: `doom-dev --title`
  renders TITLEPIC with the correct palette (framehash recorded).
  Input plumbing verified (keys reach `Doom.keys`).
- **Phase 2 — game core (done, 2026-12-08).** `d_iwad` /
  `d_mode` / `d_main` startup, `g_game` state machine, `m_menu`,
  `hu_stuff`, demo playback (DEMO1/2/3) — boot to title, attract
  demo plays, menu works. `doom-dev --title` still `d42d8d33`.
  Demos deterministic: DEMO1 1710 tics hash `050fe17d`, DEMO2
  2347 tics `6fb3aaad`, DEMO3 3863 tics `6eff80b9` (same hash in
  `--demo` and in the attract loop); attract 5000 tics final
  framehash `8e5cbb4c`, byte-identical twice. Menu demonstrated
  by script: new game E1M1 on Hurt Me, quit confirm, options
  toggles, save-name input. `cargo test --release` 77 passed,
  hostcheck 0 errors, `check_catalog.py` passes, 0 derives,
  no unsafe, no banned std in guest code. Pushed.
  Still open (later phases): renderer (a level draws black in
  phase 2), sound/music, saves (slots all "empty slot"), the
  palette gamma, the intermission/finale/status bar/automap.
  Corrections made in phase 2: `wad.find` uppercases the query
  (vanilla `W_CheckNumForName`); letter keys are lowercase
  (the SDL/doomgeneric event stream carries lowercase, and the
  menu confirm/abort keys are lowercase 'y'/'n'); menu
  shortcuts only move the skull (they do not call the routine
  or set lastOn); Save slots are always selectable, Load slots
  take their status from `M_ReadSaveStrings`; opening the menu
  does not pause (vanilla); `-playdemo` skips `D_StartTitle`
  (a demo deferred before the first tic is otherwise clobbered
  by the attract advance).
- **Phase 3 — play simulation.** DONE 2026-12-08 (commit pending
  at the time of this edit). `p_setup` + `p_map` + `p_maputl` +
  `p_sight` + `p_mobj` + `p_tick` + `p_user` + `p_enemy` +
  `p_inter` + `p_spec` + `p_pspr` + `info` (generated tables) +
  `p_mapdata` (`point_in_subsector`). E1M1 playable from the
  menu: move, shoot, open doors, take damage, kill monsters,
  pick things up, through the ticcmd stream; demo playback
  DEMO1/2/3 drives the real sim deterministically. `p_saveg`
  is Phase 5 — not written in Phase 3. Sound calls omitted
  (Phase 5). `doom.rs` gained `sim_hash()` (FNV-1a over live
  sim state: leveltime, counts, console player's mobj/player
  state, every live mobj's type/pos/health/state) — the
  framebuffer hash alone cannot prove the sim ran, because a
  level still draws black until Phase 4. `doom-dev --play
  SCRIPT` added (segments `KEYS:COUNT`, same keys as the
  ticcmd stream; prints sim state + final framehash) and
  `--demo` also prints `sim_hash` + end sim state.
  Scripted-play evidence (E1M1 Medium, log
  `doom-play-final.log`): script
  `UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,
  UP:60,RIGHT:29,UP:30,USE:2,UP:50,FIRE:60,UP:30,FIRE:60,FIRE:90`
  ends `leveltime=742 pos=(1979,-2562,0) angle=356 health=95
  armor=0 ammo=[34,0,0,0] kills=1/6 items=1/37 secrets=0/3
  monsters_alive=5 sim_hash=70906d29` — move, armor-bonus
  pickup, courtyard door opened (USE), 16 shots, 1 trooper
  killed, 1 hit taken. Pinned by the `scripted_play_e1m1`
  lib test (same script, same idle/settle tics).
  Demo baselines (Phase 3, twice byte-identical): DEMO1 1710
  tics demo_hash `050fe17d` (unchanged from Phase 2 — it
  hashes only demo input bytes) sim_hash `abee76ae`,
  end `leveltime=1083 pos=(-299,-503) health=0 ammo=[39,0,0,0]
  kills=1/131 monsters_alive=130`; DEMO2 2347 tics
  demo_hash `6fb3aaad` sim_hash `aef09545`, end health 86
  armor 39 kills 0/103; DEMO3 3863 tics demo_hash `6eff80b9`
  sim_hash `99b91d43`, end health 100 ammo 25 kills 0/81.
  Final framehashes did NOT move (DEMO1 `caba3ac8`, DEMO2
  `81085536`, DEMO3 `2bcd8178`, attract 5000 tics `8e5cbb4c`,
  title `d42d8d33`): the framebuffer at the end of a demo is
  black in both phases (HUD messages are transient, ~4 s, and
  have expired by the end), so the final-frame hash is the
  black-frame hash; `sim_hash` is what proves the sim ran.
  Demo sync check: the guest's player angle at tics 400/467/
  500/533 of DEMO1 (319/281/282/310 deg) matches an
  independent Python sum of the demo lump's angleturns
  exactly, and the demo player dies at tic 533 and reborns
  on the recorded USE press at ~tic 628 — the deaths are the
  recorded play, not a desync. `demo_playback_is_deterministic`
  now also pins sim_hash `abee76ae` and demo_hash `050fe17d`.
  `cargo test --release` 155 passed (was 77), hostcheck 0
  errors, `check_catalog.py` passes (11 entries), 0 derives,
  no unsafe, no banned std in guest code (test-only
  `std::fs` reads excepted). `cargo build --release` clean,
  zero warnings.
  Integration notes: `p_ticker` runs each thinker once via
  the contract protocol, then `update_specials`, then
  `respawn_specials`, then `leveltime += 1`; `g_ticker` runs
  the reborn loop first (C order), then actions; `do_load_level`
  calls `p_setup::setup_level`; `use_special_line` returns
  bool (true unless rejected) and secret exits set
  `game.secretexit`; `p_move` calls `use_special_line`
  directly; `Level.attackrange` + `MELEERANGE` added;
  `S_PUFF3` switch restored in `spawn_puff`.
  Known gaps carried into Phase 4: button revert timer (no
  `Level` button list — `change_switch_texture(use_again=true)`
  swaps immediately, 35-tic revert needs a `Level` button
  list); `Game::new()` defaults skill to Baby (inert —
  `init_new`/`do_play_demo` always set it); `P_CalcSwing` /
  swingx/swingy omitted; secret sector (special 9) sets a HUD
  message vanilla does not; `BT_WEAPONMASK` lives in p_user
  only. Resolved in Phase 4 (D1): `raiseToTexture` implemented
  from the renderer texture heights; the duplicate
  `point_to_angle2` copies reconciled onto `r_bsp` except
  p_inter, whose cardinal directions differ by one from
  canonical and whose swap moved the sim (kept local, see
  Phase 4). The demo players' deaths (DEMO1 dies twice) are the
  recorded play per the angle/reborn sync check, but a
  vanilla-reference comparison is still open (Phase 4).
- **Phase 4 — renderer.** `r_main` + `r_bsp` + `r_segs` + `r_plane` +
  `r_things` + `r_draw` + `r_data` + `r_sky` + `v_video` full.
  Integration (D1): the five `r_main` entry points implemented
  (`render_player_view`, `setup_frame`, `execute_set_view_size`,
  `init_render`, `init_light_tables`); masked segs wired into
  `draw_sprite` / `draw_masked`; `render_player_view` + one
  `fill_back_screen` on level entry in `display()`; `init_render`
  at startup; sky set at level load (`do_load_level`, episode /
  commercial map, Final Doom per-level override); `raiseToTexture`
  implemented from `r_data::texture_height` (linedef specials 30
  / 96 — only E2M2 and E3M2 in this WAD have one, so the pinned
  sim runs do not exercise it); `point_to_angle2` / `point_to_angle`
  reconciled onto `r_bsp` in p_mobj / p_enemy / p_pspr / p_user —
  p_inter KEPT its local copy (its cardinal directions are off by
  one from canonical and the swap moved the sim: scripted-play end
  x 1979 -> 1977; reverted, hashes restored); `doom-dev --dump`
  writes the final frame as raw 64,000 paletted bytes. E1M1
  renders: spawn frame 53,657/53,760 view pixels nonzero, courtyard
  frame shows walls / floor / ceiling / sky, a sergeant, pickups
  and the pistol sprite (`doom-d1/e1m1-spawn.raw`,
  `e1m1-courtyard.raw`). Sim unchanged: scripted play
  `70906d29`, demos `abee76ae` / `aef09545` / `99b91d43`, title
  `d42d8d33`. Framehashes moved because levels draw now (expected):
  demo finals `9d6d5f01` / `aaefb837` / `8192532e`, attract 5000
  `3f49380d` (was the black-frame `8e5cbb4c`). `cargo test
  --release` 208 passed, hostcheck 0 errors, `check_catalog.py`
  passes (11 entries), 0 derives, no unsafe, build clean, zero
  warnings.
  Pixel comparison (D2, 2026-12-08, evidence in
  `~/workspace/gamepkg-ports-staging/doom-d2/COMPARISON.md`):
  the renderer is pixel-exact on static scenes — title 100%
  (md5 769deeb0…, crc32 42eae44d), E1M1 idle t1/t10/t35/t70
  100% in rows 0..167, E1M5 idle t1 100% in rows 0..167
  (full-frame mismatch on level frames is only rows 168..199,
  the status bar, 10,236 px — backscreen flat until Phase 5
  STBAR). Dumps via new dev-harness flags `--idle N`,
  `--skill N`, `--episode E`, `--map M` (main.rs only; the
  reference idle captures used skill 4 = Hard). All 9 dumps
  byte-identical on a second run. Sim unchanged: scripted
  play `70906d29`, demos `abee76ae` / `aef09545` /
  `99b91d43`, title `d42d8d33`. Framehashes moved because
  levels draw now (expected): demo finals `9d6d5f01` /
  `aaefb837` / `8192532e`, attract 5000 `3f49380d`,
  long-play final `718436e4` — all re-verified twice,
  byte-identical. New per-frame hashes: E1M1 idle t1
  `62a3ac06`, t10 `904c2a18`, t35 `16c2949a`, t70 `3d7d8c1f`;
  E1M5 idle t1 `34073078`, t10 `671c2154`; DEMO1 t100
  `a5a616c2`, t400 `cd28910c`, t500 `30a79b59`, t1000
  `f4a93b27` (t1000 is post-reborn, leveltime 372 — not a
  demotic-1000 frame).
  BUT the demo sim diverges from vanilla, so the demo frames
  do not match: DEMO1 (E1M5) t100 53.41% in rows 0..167,
  t400 4.13%, t500 4.85% (different rooms by t300), growing
  with tic; the Rust demo player dies at tic 533 and the
  level reloads at ~tic 629, while the C frames.log shows
  demotic == gametic with no reset through gametic 1100 —
  the demo deaths are a desync, not the recorded play
  (correcting the Phase 3 note). Root causes, all in the
  sim, not the renderer: (1) player thinker ordering —
  vanilla P_Ticker runs P_PlayerThink (thrust) before the
  mobj thinkers (friction + move), but the Rust ticker runs
  the player's Mobj thinker first (it is added before
  Thinker::Player in spawn_player), so the position update
  uses last tic's momentum and the player lags vanilla by
  one tic's movement — one tic of movement changes 31.6%
  of view pixels at low speed, the same magnitude as the
  tic-1 gap (32.2%); (2) flat/texture animation missing —
  update_specials only scrolls line special 48 and never
  cycles flattranslation/texturetranslation, so animated
  flats never change frame (the whole E1M5 idle t10
  difference is the NUKAGE slime band y 85..129); (3)
  P_CalcSwing wrong — Rust uses 128*leveltime + cosine and
  a wrong swingy derivation, vanilla uses
  FINEANGLES/70*leveltime + sine with swingy from swingx,
  so the weapon sprite is misplaced while moving. Ruled
  out: the melt wipe's RNG (it consumes M_Random only;
  vanilla keeps separate rndindex/prndindex streams),
  the FINESINE table (upstream finesine[0] is genuinely
  25), the view angle (85.78 deg after demo tic 1 matches
  the demo lump; no horizontal shift improves the match),
  a tic offset, and skill filtering (WAD ground truth: E1M1
  has 29 monsters, 6 on Medium, 29 on Hard; DEMO1 is E1M5,
  DEMO2 E2M2, DEMO3 E3M5). These three sim gaps are carried
  forward — fixing them will move the demo framehashes and
  the sim_hashes, and the comparison should be re-run after.
  Phase 4 (renderer) is complete and verified; the remaining
  work is sim remediation, not rendering.
  **Sim remediation — Stage A (2026-12-08, commit `2de5bda`).**
  All three D2 sim gaps fixed, plus the p_inter angle: (1) `p_ticker`
  runs all `Thinker::Player` first (thrust + P_CalcHeight/bob), then
  all other thinkers — vanilla P_Ticker order; (2) `update_specials`
  cycles `flattranslation`/`texturetranslation` per vanilla
  P_UpdateSpecials, renderer applies `texturetranslation` in
  wall/masked ranges; (3) `P_CalcSwing` — vanilla never calls it
  anywhere in the reference tree; the real weapon-bob bug was Rust
  passing fine angles to the full-angle `fine_sine`/`fine_cosine`
  helpers (shift right by 19, always table index 0), fixed by
  indexing FINESINE/FINECOSINE directly in `a_weapon_ready` and
  `calc_swing`; (4) `p_inter` local `point_to_angle2` deleted, call
  site uses canonical `r_bsp::point_to_angle2` (ANG90−1/ANG180−1/
  ANG270−1). Stage A verification: build clean zero warnings, cargo
  test 211 passed, hostcheck 0 errors, check_catalog.py passes,
  0 derives, 0 unsafe, title hash `d42d8d33` unchanged, E1M1 idle
  hashes unchanged.
  **Stage B re-run (2026-12-08, no code changes; evidence in
  `~/workspace/gamepkg-ports-staging/doom-d2/COMPARISON.md`,
  dumps in `doom-d2/remed/`).** D2's comparison reproduced exactly
  (same harness, tics, row ranges). Demo sim now synced with
  vanilla through tic 210 (was diverging from tic 1): DEMO1 view
  match t30/t50/t75/t200 100%, t10 99.9944%, t20 99.9981%, t100
  99.9554% (D2: 53.41%), t150 99.9126%, t210 98.5268%. Static
  scenes still pixel-exact (title 100%, E1M1 idle t1/t10/t35/t70
  100%, E1M5 idle t1 100% in rows 0..167). E1M5 idle t10 now
  53755/53760 (99.9907%) — the whole D2 difference (3369 view px)
  is gone except 5 px, one slime-edge texel column (x 185..187,
  y 85..90, palette 6 vs 7); the same edge column accounts for
  every pre-split demo residual (t10 3 px, t20 1 px, t100 24 px,
  t150 47 px, t210 792 px, growing as the player nears the pit).
  Divergence onset is sharp at tic 211: the player walks off a
  ledge at ~t206 and falls into the nukage pit (z 0 → −2 → −5 →
  −9 → −14 → −16 floor); both players make the same kind of move
  that tic (own-step change 70.20% Rust vs 70.35% C) but land a
  few units apart — Rust t211 vs C t211 62.20%, no neighbour tic
  (best other 29.92%) and no integer pixel shift recovers it.
  Same room through t250 (40.79% at t220, 32.50% at t250, with
  diverging pickup/damage history: Rust health 88 armor 95 vs C
  98/55), different rooms by t300 (10.95%; t350 2.67%). Demo
  player still dies — first death tic 626 (health 16 at t620, 2
  at t622, 0 at t626; reborn/reload at 629, same recorded USE
  press as D2's 533/629), second death tic 1243, no reborn before
  demo end at 1710. Vanilla's demo player does not die in the
  first 1100 tics, so a residual desync remains, now starting at
  t211 instead of t1. New baselines (twice byte-identical):
  scripted play sim_hash `04a96cb2` (was `70906d29`), end
  (1969,−2558), final framehash `31b19b0b` (was `718436e4`);
  DEMO1 sim_hash `3b0b7062` (was `abee76ae`), end (8,−488),
  health 0, final `c09da1bb` (was `9d6d5f01`); DEMO2 sim_hash
  `592f58b9` (was `aef09545`), end health 98 armor 48, final
  `16493845` (was `aaefb837`); DEMO3 UNCHANGED sim_hash
  `99b91d43`, final `8192532e`; attract 5000 `137f57f4` (was
  `3f49380d`); E1M5 idle t10 `16edd4eb` (was `671c2154`); DEMO1
  t100 `23f59d4b`, t400 `ec0a05a7`, t500 `1ef37187`, t1000
  `bbac4d26` (all moved; t1000 still post-reborn, leveltime 372).
  The Phase 4 / D2 baselines above are STALE and superseded by
  these. Remaining gaps: the t211 ledge-drop split (airborne
  friction/momentum step or ledge step-down timing — the leading
  suspect) and the one-texel animated-NUKAGE edge column.
  Still open (carried forward): button revert timer (no
  `Level` button list — `change_switch_texture(use_again=true)`
  swaps immediately, 35-tic revert needs a `Level` button
  list); secret sector (special 9) sets a HUD message vanilla
  does not; `BT_WEAPONMASK` lives in p_user only; `Game::new()`
  defaults skill to Baby (inert — `init_new`/`do_play_demo`
  always set it); p_map.rs still has its own `point_to_angle2`
  copy; `raiseToTexture` is implemented per-C but unexercised by
  the pinned runs (only E2M2 and E3M2 in this WAD have a
  special-30 line). (Resolved in Stage A: `P_CalcSwing` /
  weapon bob, and p_inter's local `point_to_angle2` — now
  canonical. Resolved in Phase 5B: status-bar rows — E1M1 idle
  is 100% full-frame vs the C reference.)
- **Phase 5 — sound + music.** `s_sound` mixing through
  `audio_submit_stereo`; MUS/OPL music (reference in `music/`,
  ported, not copied). Saves through `save_read`/`save_write`.
  `f_finale`, `f_wipe`, `wi_stuff`, `st_stuff`, `am_map`,
  `m_cheat`, `m_config`, `m_controls`, ENDOOM.
  - **Phase 5 part A — sound + music (done 2026-12-08).**
    New: `sounds.rs` (109 SFX / 68 music ids, vanilla
    priorities, links, quit sounds), `opl_tables.rs`
    (frequency curve 668, volume map 128, voice operators),
    `opl.rs` (OPL2 operator/channel synth, original Rust),
    `s_mus.rs` (GENMIDI parse, MUS parse with mus2mid
    channel allocation, 9-voice sequencer), `s_sound.rs`
    (8-channel SFX, DS lump loading, vanilla distance /
    separation / steal rules, SFX+music mix to stereo
    48 kHz PCM16, submit in <=800-frame chunks via
    `gamepkg::audio_submit_stereo`, `sound_tick` from
    `Doom::tick`). Wired into every `// sound: phase 5`
    site: p_enemy (seesound random pick, attacks, pains,
    screams, boss, vile, fire), p_mobj (teleport fogs,
    missile seesounds, explode deathsound, hard-landing
    oof, stop on removal), p_inter (pickup `sound`
    variable: itemup/getpow/wpnup, console player only),
    p_pspr (all weapon sounds), p_spec (doors, plats,
    floors, ceilings, switches, teleports), p_map (noway),
    g_game (level music on load), d_main (title music),
    m_menu (volume routines apply sfx/music volume x8,
    responder + F-key + message + quit sounds).
    Dev harness: `--audio <path>` writes a 48 kHz stereo
    s16 WAV of the submitted PCM plus a summary (frames,
    peak, RMS, non-silent, submits, per-SFX counts, music
    state); the shim records submits in a dev-only capture
    buffer. `cargo test --release` 226 passed (was 211),
    hostcheck 0 errors, `check_catalog.py` passes,
    0 derives, no unsafe, no banned std in guest code.
    Baselines at the sound branch (pre-sight-fix): title
    `d42d8d33`; DEMO1 `3b0b7062`, DEMO2 `592f58b9`, DEMO3
    `99b91d43`; scripted play `04a96cb2` (long script, end
    leveltime 742). The t970 sight fix (BSP P_CheckSight)
    moved them to DEMO1 `49585b58`, DEMO2 `7212c867`,
    DEMO3 `e4bc2184`, scripted play `d99ace1c` — the demo
    now follows vanilla's P_Random stream for the full
    1710 tics (per-tic trace matches on all 1612 shared
    tics). Framehashes moved with the STBAR: DEMO1
    `03640909`, DEMO2 `5ab43ab0`, DEMO3 `d9e5bca0`.
    Audio evidence (logs in staging, `doom-phase5-sound-*`):
    long scripted play 1,017,600 frames, peak 29020,
    RMS 3232.7, 979,510 non-silent, 27 SFX (pistol 19,
    doropn 1, dorcls 1, popain 2, itemup 1, posit1/2,
    podth2), music e1m1 388 notes; idle E1M1 700 tics
    960,000 frames, peak 12439, RMS 2173.1, 900,142
    non-silent, 355 notes, 2 stolen; DEMO1 192 SFX
    (pistol 23, shotgn 12, firsht/firxpl 22, doropn 2,
    pldeth 1, podth1/3, posact 14, bgact 20), music e1m5;
    menu ESC,DOWN,DOWN,ENTER gives swtchn 1, pstop 2,
    pistol 1, music intro (D_INTROA lump). Mix saturates
    (clamps, no wraparound): 53/4,693,028 samples at
    full scale in the loudest demo run (0.0011%), 0 in
    idle. The seesound / death-sound variant picks DO
    consume the sim P_Random (vanilla A_Look / A_Scream):
    the variant follows from that same value. The sound
    branch first used a sound-local LCG for these picks;
    the merge replaced it with the sim P_Random because
    the LCG desyncs the sim stream from vanilla (it is
    exactly what caused the t210 divergence).
    Fidelity notes: OPL is an original reimplementation,
    not cycle-accurate Nuked OPL3 — envelope is a
    per-sample rate model, KSR/KSL/tremolo/vibrato are
    stored but do not modulate output, rhythm mode is
    ignored (percussion plays as melodic voices, as the
    reference does in OPL2 mode), output mono duplicated
    to stereo, pan stored but not applied (reference
    applies pan only in OPL3 mode). Pitch is exact: the
    driver maps MIDI note 69 to 880 Hz (one octave above
    the MIDI name — verified against music_opl.c
    FrequencyForVoice and opl_synth.c phase math: the
    sine table uses the low 10 bits of phase, so one
    cycle is 2^19 phase units). Fixes made during the
    pass: OPL operator array 22 (not 21 — operator 21
    is a valid carrier index); MUS press-key byte masks
    off the velocity bit; sector sound origins use the
    vertex bbox centre in map coordinates (the stored
    blockbox is in block units — using it silenced every
    sector sound by distance; regression test
    `sector_sound_is_audible_at_the_sector`).
    Remaining Phase 5 after part A: saves
    (`save_read`/`save_write`), `f_finale`, `f_wipe`,
    `wi_stuff`, `st_stuff`, `am_map`, `m_cheat`,
    `m_config`, `m_controls`, ENDOOM, STBAR — all landed
    in part B below except the dedicated `m_controls`
    module (bindings UI lives in `m_menu` instead).
- **Phase 5B — saves/config + UI modules (done 2026-12-08,
  branch `doom-phase5-savesui`).** `m_config` (default.cfg
  record: 11 bindings, mouse buttons/sensitivity, volumes,
  screenblocks, messages, detail, gamma; 64-byte `DOOMCFG1`
  record) + `p_saveg` (vanilla save/load as original Rust; all
  6 slots + config packed into the single 1 MiB tick-save blob:
  header 260 B, magic `DOOMSVB1`; one played E1M1 save is
  61,097 B, 6 slots + config = 366,906 B of 1,048,576 — fits,
  no truncation). `m_menu` wires real save/load slots, a
  Controls menu (12 rows, bindings take effect via
  `build_ticcmd` + the HID remap Ctrl→FIRE / Space→USE /
  Alt→RALT / comma-period→strafe). `st_stuff` (full STBAR:
  health/armor/ammo/weapons/face/keys/frags, 13-colour palette
  logic) — E1M1 idle is now 100% full-frame vs the C reference
  at t001/t010/t035/t070 (was 84.01%, status-bar rows flat).
  `wi_stuff` (intermission counts/time/par, next-level tally),
  `f_finale` (episode texts, cast, bunny scroll), `f_wipe`
  (melt, M_Random only, run synchronously in `display()` so
  one gametic still yields one finished frame), `am_map`
  (lines, player arrow, things as triangles at cheat 2,
  follow/zoom/grid/marks), `m_cheat` (IDDQD/IDKFA/IDFA/IDCLIP/
  IDDT/IDBEHOLD/IDCHOPPERS/IDCLEV/IDMUS/IDMYOS), `endoom`
  (ENDOOM 80x25 rendered as 4x8 cells on quit, VGA colours
  mapped to nearest PLAYPAL). `doom-dev --savetest` proves the
  round-trip (save `50c08603` → load restores it exactly →
  replay reproduces the continuation `169d85e4`). Demo
  sim_hashes unchanged by part B itself (scripted
  `04a96cb2`, DEMO1 `3b0b7062`, DEMO2 `592f58b9`, DEMO3
  `99b91d43` on the pre-sight-fix base); the t970 sight
  fix moved them to scripted `d99ace1c`, DEMO1
  `49585b58`, DEMO2 `7212c867`, DEMO3 `e4bc2184`.
  Title `d42d8d33` throughout.
  Sounds (pistol/barexp/sgcock, intermission/victory/bunny
  music, idmus mixer) were wired in the Phase 6 gaps pass
  (see below); cheats are disabled during demo playback
  (documented deviation, to keep demos deterministic). A
  live E1M1-exit intermission demo was not achieved (blind
  scripted navigation never found the exit switch); the
  wi_stuff tests cover the full StatCount→ShowNextLoc→
  NoState→WorldDone advance to E1M2.
  Merge note: landing parts A+B together overflowed the
  8 MB test stack in the save/load round-trip test (it
  holds two Dooms plus a third under construction). Root
  cause: `Doom` was ~296 KB, mostly `Render` (~211 KB:
  visplanes, light tables) held inline. Fix: `Doom.render`
  is now `Box<Render>` (same fix as Blast Corps boxing
  the framebuffer); `Doom` is ~85 KB, all 263 tests pass
  on the default stack, no pixels or sim state changed.
- **Phase 6 — finish.** Full playthrough check (E1M1–E1M9
  completable via demo/scripted input), determinism (demo hash
  twice byte-identical), frame times vs the 10 ms standard,
  optimisation. Out of scope: multiplayer / netgame (`d_net`),
  extra WAD/mod loading, DeHackEd.
  - **Frame-time measurement (done 2026-12-08, branch
    `doom-phase6-frametimes`).** `doom-dev --frametimes
    <scenario>` (main.rs only — the guest library is
    untouched) times every `doom.tick()` in wall-clock
    microseconds, one line per tic plus a summary (count,
    mean, p50/p95/p99, worst frame with tic + leveltime,
    count over 10 ms). Scenarios: title (170 tics), demo1/2/3
    (full playback), attract (5000 tics), play (pinned E1M1
    script), idle-e1m1 / idle-e1m5 (700 tics, skill 3 Hard),
    heavy (idle E3M5, 1400 tics, skill 3). Logs in staging,
    `doom-phase6-ft-*`.
    Results (2 runs each; demo1/2/3, attract, heavy a 3rd):
    steady state is far under budget everywhere — means
    0.39–0.82 ms, p50 0.38–0.72 ms, p95 0.47–1.27 ms, p99
    0.59–2.63 ms; worst steady frame 6.6 ms (heavy run 3,
    tic 952). Title/play/idle: 0 frames over 10 ms in every
    run. Demo/attract/heavy runs show isolated over-budget
    spikes (12–55 ms: demo1 4/0/0, demo2 4/3/0, demo3 2/1/6,
    attract 10/1/0, heavy 0/2/0) — but zero repeating
    (scenario, tic) keys across runs, and the spike tics'
    immediate neighbours sit at 0.7–1.3 ms (e.g. demo3 run 2
    tic 3414 = 21.7 ms, neighbours 819/786 us; the 3100–3600
    window means are 885/861/1148 us across the three runs),
    so they are host scheduling noise on the shared VM, not
    a systematic engine cost. The 10 ms standard is met in
    the reproducible sense (same bar as Blast Corps 8K/8L);
    no systematic over-budget cost exists, so no guest fix
    was made and none is warranted. Caveat: the harness is
    headless with no vsync and no host overhead, so these
    are guest tick+render times, not real-package frame
    times — the best available proxy, same method as the
    other ports' dev-harness measurements. Baselines
    re-verified after the change (main.rs only): title
    `d42d8d33`, DEMO1 `49585b58`/`03640909`, DEMO2 `7212c867`/
    `5ab43ab0`, DEMO3 `e4bc2184`/`d9e5bca0`, scripted play
    `d99ace1c`, attract 5000 `70af2b25`; cargo test 263
    passed, build clean zero warnings, hostcheck 0 errors,
    check_catalog.py passes, 0 derives, no unsafe.
  - E1M1 exit DONE live 2026-12-08 (no cheats): a real walk
    to the exit switch (linedef 330, special 11, x=2912,
    y -4800..-4736; USE from ~(2952,-4782) facing west),
    LEVEL -> INTERMISSION -> LEVEL on E1M2. The intermission
    advances only on ATTACK/USE button edges (only those set
    acceleratestage in `wi_check_for_accelerate`); the UP key
    alone never advances it. Pinned as lib test
    `g_game::tests::e1m1_exit_to_e1m2` (intermission at
    leveltime 1187, kills 1/6, items 2/37; E1M2 at leveltime
    69, pos (-32,521), health 40, sim_hash 0x4fb79c79).
    Evidence: `doom-phase6-play-e1m1-e1m2.log` (drive26).
  - E1M2 exit → E1M3 DONE live 2026-12-08 evening (no cheats,
    deterministic across two runs), RE-PINNED at 99 HP on
    2026-12-09 (commit `fb7a5e7`, superseding `1f7e95a`): a
    waypoint autopilot in the dev binary (`--drive` /
    `--drive-file` / `--from-e1m1` / `--drive-record`, main.rs,
    dev-only) steers through a BFS-generated portal route
    (`~/workspace/doom-verification/e1m2_gen_drive_v2.py` →
    `e1m2_drive_v2.txt`, 204 tokens). The v2 route adds a
    soulsphere detour first: green armor (240,432) + medikit
    (240,336) via doors ld 378/386 (approach at y≈288), then
    the tag-5 switch ld 389 (special 103, S1 Door Open Stay,
    at verts (96,352)–(96,416), one-sided, front faces east —
    USE it from a long straight run due west from (256,384);
    the player's slide (~50 units) makes short approaches
    miss the 64-tall segment) to open sector 21 (ld 492),
    then around the SOUTH end of the x=1568/1584 walls — east
    along y=1000 to (1900,1000), then north at x=1900 — to the
    soulsphere at (1920,352) (the direct line hits a pillar
    at x=1792–1808, y=288–416 and the x=1808 wall seals the
    corridor), and back the same way; around the north end
    (y=650) of the x=-320 wall (ld 135) on the return, not the
    straight line to ld 141 (it funnels into the sector-108
    maze pocket). Then the shotgun (-176,496), red key
    (1136,352, sector 62), red door ld 527/528, west
    staircase, tag-11 lift (ld 715/178/720), tag-12 switch
    ld 777 (special 103, at (-1536,2112) — USEing the door
    line ld 299/771 does nothing, the sectors have ceiling
    at floor), north staircase, exit lifts ld 869/939, exit
    switch ld 873 (face EAST, A 0 — the player enters from
    the west lift). The blue armor at (-1408,1792) does NOT
    spawn on this skill (flags=1, skills 1–2 only), so the
    45 armor at E1M3 start is worn-down green armor.
    Load-bearing autopilot details: combat only inside
    effective range (shotgun 280, pistol 130) with tight aim
    (<12°), abandon a target after 3 bursts with no damage,
    skip monsters |dz| ≥ 64; blocked measures progress
    *toward* the waypoint (USE first at blocked==2, long
    strafe at 4/6, STUCK ≥8); through-points 48 units past
    each door/lift portal along the line's *normal* (side
    picked by destination sector); Face loops until within
    8° (max 6 turns); the intermission is accelerated with
    FIRE:2 taps only (a recorded UP script overshoots into
    the trooper field). Health trace (v2): 40 → 37/25 (armor
    door) → 50 → 100 armor → 48 → 148 (soulsphere at wp 98)
    → 138 → 130 → 118 → 116 (red door) → 99 at E1M3 start.
    Pinned as lib test `g_game::tests::e1m2_exit_to_e1m3`
    (E1M1 exit → intermission leveltime 1187, health 40,
    kills 1/6, items 2/37; E1M2 start leveltime 1, (-32,-240),
    health 40, sim_hash `0xb0121a3e`; E1M2 exit → intermission
    at wp 203, leveltime 8205, pos (-272,2346), health 99,
    armor 45, ammo [129,14], kills 21/41, items 3/42, secrets
    2/6; E1M3 start leveltime 1, (-1472,-3344), health 99,
    armor 45, ammo [129,14], wpn=2, owned=0x7, sim_hash
    `0x41372013`; drive end E1M3 leveltime 42, sim_hash
    `0x7b658eb7`). The test replays the recorded drive
    script (599 tokens) with weapon-key support (`"2"`/`"3"`
    → BT_CHANGE); `--play` cannot replay it. Evidence:
    `~/workspace/doom-verification/e1m2_drive_v2.log` and
    `e1m2_drive_v2_record.txt`. The v1 record (33 HP,
    `1f7e95a`, leveltime 7830, sim_hash `0x1e93c030`) is
    superseded — the v1 drive file and log are kept under
    `~/workspace/doom-verification/` for reference.
- **Phase 6 gaps pass (branch `doom-phase6-gaps`).** The
  remaining small gaps, closed or recorded:
  1. NUKAGE edge column — NOT a port bug. The 5 px at
     E1M5 idle t10 (and the same column at t24/t100) are
     spectre fuzz pixels; the Rust and C fuzz draws were
     each reproduced exactly by simulation from their
     start phases (Rust 24 / C 2 at t24, Rust 0 / C 28 at
     t10). The phase differs only because the C harness's
     29 ms step skips rendering gametics 2–5 (2 tics per
     Tick), desyncing the global fuzzpos by 72 px (4
     renders × 18). Visplanes, sprites, drawsegs/clips
     and all 257 mobjs are byte-identical; the Rust
     render-every-tic behaviour matches real vanilla.
     No code change. The same investigation found the
     wipe consumed 160 M_Random calls vs vanilla's 320
     (f_wipe.rs now fills all 320 widths) — that fixed
     the STBAR face at t24/t100 (was 73 px off, now
     exact). Attract final framehash moved 70af2b25 →
     28d7f540 (face only, toward vanilla); every other
     hash unchanged.
  2. Button revert timer — FIXED. Level.buttons holds
     the 16 button_t slots; change_switch_texture starts
     one on a use_again swap and update_specials counts
     it down, restoring the original texture after 35
     tics with the switch sound. No baseline move.
  3. Secret-sector HUD message — FIXED (removed).
     Vanilla sets no message; the secret is still
     counted and the special cleared. No baseline move
     (the DEMO1 message had expired by its final frame).
  4. BT_WEAPONMASK — already correct. Upstream uses the
     mask exactly once, in P_PlayerThink (p_user.c:281);
     p_pspr works with pending/readyweapon. No change.
  5. Game::new() default skill Baby — already correct.
     C's gameskill global is zero-initialised (sk_baby)
     and the value is overwritten by init_new /
     do_play_demo / the load path before any level runs.
     No change.
  6. p_map point_to_angle2 copy — FIXED (reconciled
     onto r_bsp::point_to_angle2). A differential test
     proved the copy equal on 172 cases including the
     i32 edges before removal. No baseline move.
  7. raiseToTexture — EXERCISED. DEMO2 never reaches
     E2M2's special-30 line (player x peaks at 1677;
     the line is at x 2048–2240), so a test triggers it
     on the real E2M2 map: sectors 154–156 rise from
     floor 24 to 24 + 72 = 96 (COMPTALL, the shortest
     bottom texture, from TEXTURE1).
  8. Remaining sound — FIXED (all small items). The
     intermission tally sounds (pistol ticks, barexp
     section-ends, sgcock), mus_inter / mus_dm2int at
     bcnt == 1, mus_victor / mus_read_m at F_StartFinale,
     mus_bunny at the episode-3 text→artscreen
     transition, and the idmus mixer (S_ChangeMusic,
     looping, both formulas including the v1.9 bug).
     Barexp deathsounds were already covered by
     A_Scream. Audio verified: demo1 renders 2,345,142
     frames, 307 SFX started, music e1m5 / 439 notes.
     No sim-hash move (sound picks never touch
     P_Random). Known deviation: on this v1.9 WAD a
     valid idmus selection asks for a DOOM II track
     whose lump is absent, so the guest stops the music
     instead of crashing the way vanilla's
     W_GetNumForName would. Tests: 272 passing.
  Still open (not in this pass): the melt-wipe M_Random fix
  above is the only face-related change and it is verified.
  (The t211 ledge-drop sim split is CLOSED — see the t211
  resolution note at the end of this file, 2026-12-09.)

- **Phase 6 close-out — merge + final verification
  (done 2026-12-08, main `72fab5e`).** The three Phase 6
  branches merged into main (frametimes `5785db9`,
  playthrough `f5a710d`, gaps `72fab5e`; combined diff vs
  `bab3709`: 11 files, +1306/−97). Merge conflicts in
  `doom/PLAN.md` (2) and `doom/source/src/main.rs` (1)
  resolved by keeping both sides (all three `--frametimes` /
  `--planedump` / `--fuzztrace` arg branches, all three
  PLAN entries).
  Final verification on the merged build (coordinator,
  each baseline run twice, byte-identical): `cargo test
  --release` 273 passed, 0 failed (263 + 1 playthrough +
  9 gaps), 0 warnings; `cargo build --release` clean;
  hostcheck (`doom-hostcheck.py`) exit 0, 0 errors;
  `check_catalog.py` passes (11 entries); 0 `#[derive]`,
  0 unsafe; banned std only in 2 test-only reads
  (`wad.rs:170`, `video.rs:170`) and comments. Title
  `d42d8d33`; DEMO1 sim `49585b58` / frame `03640909`;
  DEMO2 `7212c867` / `5ab43ab0`; DEMO3 `e4bc2184` /
  `d9e5bca0`; scripted play `d99ace1c`; attract 5000
  `28d7f540` (moved from `70af2b25` by the gaps wipe
  face fix, as predicted — the brief's `137f57f4` was
  the pre-STBAR value). Savetest PASS (`50c08603` →
  `169d85e4`). Pixel comparison re-verified on the
  merged binary (fresh dumps, D2/Stage B method):
  title 100% full-frame; E1M1 idle t1/t10/t35/t70 100%
  FULL-frame; E1M5 idle t1 100%, t10 99.9907% view
  (5 px fuzz edge, known); DEMO1 t10 99.9944%, t20
  99.9981%, t50 100%, t100 99.9554% view, t150
  99.9126%, t200 100%, t210 100% (was 98.5268% in
  Stage B — the t970 sight fix put the player on the
  exact vanilla position). Frame times: 10 ms standard
  met in the reproducible sense (means 0.39–0.82 ms,
  worst steady 6.6 ms; over-budget frames are isolated
  host-noise spikes with zero repeating tic keys).
  Playthrough: E1M1 exit → intermission → E1M2 done
  live, no cheats, pinned as lib test
  `g_game::tests::e1m1_exit_to_e1m2` (E1M2 end
  sim_hash `0x4fb79c79`). E1M2 → E1M3 DONE live
  2026-12-08 evening, no cheats, deterministic across two
  runs, pinned as lib test `g_game::tests::e1m2_exit_to_e1m3`
  and RE-PINNED at 99 HP on 2026-12-09 (`fb7a5e7`,
  soulsphere detour — see the E1M2→E1M3 section above;
  E1M2 exit leveltime 8205, health 99, armor 45, kills
  21/41, items 3/42, secrets 2/6; E1M3 start leveltime 1,
  (-1472,-3344), health 99, armor 45, ammo [129,14], wpn=2,
  owned=0x7, sim_hash `0x41372013`; drive end E1M3 leveltime
  42, sim_hash `0x7b658eb7`). E1M3 attempted after the
  landing (11 drives at 33 HP, stopped in sector 38; then
  a green-armor detour and a soulsphere round trip at 99 HP
  — see the E1M3 attempt note below); E1M4–E1M9 not attempted.
  No port bug was found in the E1M2 work (USE range 64,
  door rise ~28 tics, door span centring are all
  vanilla-correct); the two earlier failures were
  survivability, fixed by the armor-first route.
  Incident (2026-12-08 ~23:20): the staging directory
  (`~/workspace/gamepkg-ports-staging/`) was wiped and
  replaced by a copy of the guest source; the WAD, the
  hostcheck script, the comparison reference and all
  Phase 6 evidence logs were lost from the machine.
  The WAD was re-downloaded from the official URL and
  MD5-verified identical (`1cd63c5d…`), and the
  baselines above were re-run on the merged binary
  after the restore (all match). The verification
  numbers in this record survive; the raw logs do not.
  The repos, worktrees, doom-dev binary, Blast ROM and
  TM2 disc were unaffected.
  Remaining known deviations: E1M3–E1M9 episode
  playthrough incomplete (see above); real-host
  behaviour (ROM-grant timing, `gamepkg run`)
  unverified. (The t211 ledge-drop sim split is CLOSED —
  see the t211 resolution note at the end of this file,
  2026-12-09. The idmus, button-list and
  cheats-during-demo deviations are FIXED — see the
  I_Error fidelity note at the end of this file,
  2026-12-09.)

- **E1M2 → E1M3 landing (2026-12-08 evening).** The
  playthrough work above, landed on main after the Phase 6
  close-out: `cargo test --release` 274 passed, 0 failed
  (273 + the new `e1m2_exit_to_e1m3`); `cargo build
  --release` clean, zero warnings; hostcheck
  (`~/workspace/doom-verification/doom-hostcheck.py`,
  RECONSTRUCTED after the staging wipe — it rebuilds the
  real injected host module from the vendor tree exactly
  as `preparation.rs` assembles it for a game_tick package
  and `cargo check`s the guest lib against it) exit 0,
  0 errors; `check_catalog.py` passes (11 entries);
  0 `#[derive]` in the guest lib (2 real derives only in
  the dev-binary `main.rs` autopilot structs), 0 unsafe
  (all grep hits are comments), banned std only in the
  2 test-only reads (`wad.rs:170`, `video.rs:170`) and
  comments. Title `d42d8d33`, DEMO1/2/3 sim+frame hashes
  unchanged, attract 5000 `28d7f540`. The `e1m2_demo.log`
  doom-dev re-run is byte-identical to drive 19.

- **E1M3 attempt (2026-12-08 evening, after the 1f7e95a push) — STOPPED in sector 38, not completed.** 11 drives (`~/workspace/doom-verification/e1m3_driveN.log`, generator `e1m3_gen_drive.py`, route `e1m2_e1m3_drive.txt`). The player starts E1M3 at 33 HP / 29 armor (the pinned E1M2 end state) and the level is a survivability grind, not a port bug: no new guest bug was found. Route facts: the exit needs the Build Stairs line ld 967 (special 8, tag 14) — the exit block is otherwise unreachable (all step-ups > 24). Blue key sector 162, yellow key sector 28, exit switch ld 982 (special 11, sector 5). Best run is drive 11: through the sector-67 pit cluster (east corridor + backtrack west, both medikits, 83 HP peak), through ld 329 into sector 97/98, past sector 38, died at (-1769,-1221) leveltime 2468 wp 216, kills 12/74, health 0 to a Shotguy + trooper at 1 HP. Earlier drives: 1–3 died in sector 67 (pit falls, then the west-corridor troopers at 58 HP); 4–5 regressed E1M2 (weapon-selection experiments — shotgun range 280→180, then pistol-past-180 — both reverted, main.rs is back at 1f7e95a); 6–7 ground on the pit's north walls (ld 636–639 + 810–811, a continuous barrier with no gap); 8 died just past ld 329 to an imp at 49 HP; 9 went west around the imp but STUCK on a waypoint in sector 101 (unreachable from 98 — fixed); 10 died in sector 38 at 39 HP without firing (imps to the west while the route runs north-east); 11 added a sector-38 detour toward the imps so they are ahead and get shot (kills 9→12). A turn-to-face combat change (turn cap 120→combat range) was tried and REVERTED: it regressed E1M2 badly (died at (-1570,419), leveltime 5374, wp 111) — the player turns toward distant monsters instead of walking the route. The autopilot only fires when already facing a monster (turn capped at 120), so side monsters shoot it while it walks on. Root cause: the 33 HP E1M3 start. That option is now DONE: the E1M2 drive was reworked (soulsphere detour, see the E1M2→E1M3 section above) and re-pinned at 99 HP / 45 armor in `fb7a5e7` (leveltime 8205, sim_hash `0x41372013`), but the E1M3 retry from 99 HP still died — the extra 66 HP bought ~0 tokens in the north corridor, because leg A costs ~143 damage and the two sector-67 medikits are wasted (the player passes them at ~100 HP, so they give ~+17, not +50). Two further E1M3 attempts followed, both recorded in `~/workspace/doom-verification/`:
- **E1M3 v2 — green-armor detour (2026-12-09, generator `e1m3_gen_drive_v2.py`, combined drive `e1m2v2_e1m3v2_drive.txt`, log `e1m3_drive_v2_1.log`).** Leg A is split so the player detours to the green armor in sector 168 BEFORE entering sector 38: up the staircase to sector 109, then WEST (109→112→…→101→123, lift 122→168) instead of north into sector 38, so the detour avoids the corridor on the way out and the player re-enters sector 38 with full armor. The medikit at (-1504,-2016) has NO walk/door/lift path (unreachable); the soulsphere (sector 129) is 32 hops out / 45 back (too long, tried in v3); the sector-171 medikits are 3 hops past the armor and were not taken. Result: DIED at (-2175,-1930), leveltime 2656, wp 246, health 0 — on the lift to the armor (ld 179, sector 123→122), one lift ride from 100 armor. The player arrives at the staircase top (sector 109) at 12 HP / 0 armor (50 → 15 HP fighting 3 imps in sectors 98–109, wp 230, kills 6→9), loses 6 HP in the west corridor (12→6, trooper idx 58 at wp 240), and dies at the lift at 6 HP. The armor detour starts too late: the damage is done in the staircase BEFORE the detour. Furthest E1M3 progress so far (wp 246 vs drive 11's wp 216).
- **E1M3 v3 — soulsphere round trip before the staircase (2026-12-09, generator `e1m3_gen_drive_v3.py`, combined drive `e1m2v2_e1m3v3_drive.txt`, log `e1m3_drive_v3_1.log`).** A soulsphere round trip is inserted before the staircase: start → sector 98 → soulsphere (sector 129, 33 hops) → back to sector 98 (33 hops) → staircase → armor → yellow → blue → exit, so the player would enter the staircase at ~150–180 HP instead of 99. Result: DIED at (-1959,-2268), leveltime 2405, wp 236, health 0 — on the WEST route to the soulsphere (sectors 121/117/118), before reaching it. The player enters the west route at 50 HP / 13 armor (100 → 50 HP in sectors 62–98) and takes ~50 HP damage there (50 → 21 at wp 233, kills 6→8, then 0 at wp 236). The west route is too damaging at 50 HP; the soulsphere is not reachable at this health. The soulsphere detour is NOT viable from the 99 HP start.
- **Combat change tried and REVERTED — fire-while-moving (2026-12-09).** The autopilot's engage branch held FIRE only for 12 tics (the player stands still while shooting, a stationary target for imp fireballs). Changed to hold UP+RUN+FIRE so the player runs forward while firing (moving target, closes to shotgun range, keeps progressing). Validated against the pinned E1M2 drive FIRST, as required: it REGRESSED E1M2 badly — the v2 E1M2 drive died at wp 162, leveltime 7604, pos (-1530,1756), health 0, kills 18/41 (the lift area; the player runs forward into danger while firing). Reverted immediately; `main.rs` is back to FIRE-only (line 1173), the binary rebuilt, `git status` clean. This joins the turn-to-face and weapon-range changes as failed combat ideas — do not repeat any of the three without a new idea. Note: the lib tests replay recorded input scripts, so they do NOT exercise the autopilot; a combat change must be validated by re-running the E1M2 drive file, not by `cargo test`.
- **E1M3 fresh attempt, v4–v44 (2026-12-09, drives `e1m2v2_e1m3vN_drive.txt`, logs `e1m3_drive_vN.log` in `~/workspace/doom-verification/`).** New ideas only; the three failed combat ideas and both detours were not repeated. **Door switch SOLVED, staircase SOLVED, player reaches the blue-key area — E1M3 still NOT complete (survivability at 26 HP).** v4 shotgun aim tolerance (14/md, floor 12°, cap 25°, shotgun only; KEPT): E1M2 identical (99/45, sim `41372013`); staircase survived at 78 HP / 30 armor (was 15/0); reached wp 256 with 50 HP / 100 armor (green armor). v5 wait-before-USE superseded (ld 178 cannot be USEd from sector 168 — back side, vanilla side rule). v6 north WR trigger (cross ld 181, wait 15, return): lift platform drops but a Shotguy burns the ~105-tic down window and the player grinds. v7 Sprint (S) flag on the two lift-crossing moves (KEPT): lift SOLVED, player in sector 122. v8/v9 nukage-pit switch ld 1020 (S1 Plat Raise, tag 16): v8 USE missed (player slid ~96u east during the Face turn); v9 `W 30` settle + walk west back to the switch: pit SOLVED. v10 wall ld 743 north bypass via ld 751: wall SOLVED; died wp 290 to Shotguy idx 164 at 2 HP. v11 medikit detour (-1760,-992): yellow key obtained, died wp 310 on the backtrack at 4 HP (drifted into pit sector 39/46). v12 sprint through the yellow-key room: FAILED, died wp 302 in the room. v13 global projectile range-gate: FAILED, regressed E1M2 and the staircase; reverted. v14 close-combat (K) flag on the yellow-key room waypoints (KEPT): left the room at 40 HP (was 4 HP); got the yellow key, backtracked, tic budget at wp 324 — sector 121 is a closed door sector (floor 64, ceiling 64, gap 0), opened only by ld 535 (special 103, S1 Door Open Stay, tag 10) from the sector-113 alcove. v15 deep target, v16/v17/v18 switch detours (eastward pass, dogleg, retrace): USE reached (wp 267) but the staircase then blocked (wp 280, v18). v19 early detour: FAILED, died at (-2078,-2199). v20–v24 staircase doglegs: all FAILED at the corridor→staircase step; root cause: corridor floors descend westward while sector 109 is floor 96, so the step up is 24 at x=-1960 (MAXSTEP limit) and 32 at x=-1968 (impossible) — the sweet spot is x≈-1950. v25 control (switch USE replaced by `W 2`): DECISIVE — the player got through the staircase, proving the switch press itself correlates with the staircase block; but it then died in the yellow-key area (timing shift). v26 backtrack switch detour: ROUTE WORKED, DOOR DID NOT OPEN (USE at wp 336, retraced to wp 355, tic budget at wp 358, `door121ceil=64`). v27/v28 forced-entry / USE from south of ld 536: FAILED, door still closed. **Root cause found (temporary `use_lines` intercepts diagnostic, guest code, since removed): the Use handler auto-faces the NEXT Go waypoint before USEing, which is northwest (139°) for the retrace, overriding the Face token (90° north) — so the USE trace hit ld 543 (the alcove's west wall, one-sided, openrange 0) and never reached ld 535.** Fixed in the dev harness (`main.rs`): the Use handler skips the auto-face when the previous token was a Face. v30 (v28 + fix): **DOOR OPENED** — trace straight north to (-1922,-2050), `door121ceil=132`; retraced, stuck at wp 346 (ld 131 wall at y=-1952). v31 added `G -1920 -1900` (through the ld 132 doorway): **STAIRCASE SOLVED**; player through ld 531 into sector 121 and the blue-key area (wp 355–370), DIED at (-2700,-1932), wp 371, leveltime 9542, 26 HP, kills 29/74 — to three shotgun guys (T9 at (-2496,-1920), (-2528,-1968), (-2448,-1888)). v32 K on wp 371: no change (identical sim_hash — the player was not stopping to fight). v33 medikit detour (-2112,-1440): FAILED, died at (-2460,-1347). v34 northern detour around the shotgun guys: died at (-2543,-1775) heading to the stimpack. v35 K on the staircase approach: no change. v36 lure-and-kill (steer at the shotgun guy): died at (-2639,-1872), kills still 29/74 (autopilot did not engage). v37 turn-to-engage (T) flag — NEW, raises the combat turn cap 120→combat range (280 shotgun) on that waypoint only (KEPT): the player ENGAGED (killed 1, 3 bursts at Shotguy idx 117 from 158–194u, did not kill it), died at (-2640,-1872), leveltime 9637, health 26→10→0. v38 T on the leg-A approaches: REGRESSED BADLY (died wp 247, health 24→9); reverted — T is only for the blue-key approach, never general. v39 northern detour + T to the stimpack: killed 3, died at (-2470,-1702), leveltime 9675. v40 K on the pit crossing: no change. v41 T on the blue-key approach: **BEST — died at (-2641,-1873), leveltime 9973, ~100u from the blue key (-2688,-1728), health 26→2, fired 7 shells, killed 1** (the `2`/`3` weapon tokens in it are no-ops: the autopilot forces the shotgun while it has shells). v42 range-based weapon (pistol at long range): REGRESSED E1M2 BADLY (died wp 168, leveltime 6829); reverted — the shotgun, even spread at range, lands more damage per shot than the pistol's 15. v43 T + close-gate (T waypoints only fire within 120u): died at (-2639,-1872), leveltime 9972, 1 shell fired; no improvement over v41. v44 medikit detour + T: FAILED, died at (-2275,-1532) heading to the medikit. Health budget: leg A 39 HP (USE/wait standing-still damage: 20 at wp 221→224, 22 at wp 243→246), yellow-key fight 20 HP (60→40, K flag), pit crossing 26 HP (40→14, then +10 stimpack → 24), backtrack+switch 14 HP (40→26). The player enters the blue-key area at 26 HP / 57 armor. The soulsphere (sector 129) is PAST the blue-key area (BFS 98→129 runs through the blue-key sectors), so it cannot help; the medikit (-2112,-1440) detour fails (monsters on the way north). Dev-harness changes in `doom/source/src/main.rs` (dev-only, do not affect the guest lib, the pinned lib tests, or the baselines): shotgun aim tolerance (14/md), Sprint (S), Close-combat (K), Turn-to-engage (T) flags plus the T close-gate, Use-handler Face exception, `player_z_floor` / `player_sector_info` diagnostics, nearest-monster / close-mobj diagnostic in the blocked print, `door121ceil` in the after-USE print. The temporary `use_lines` intercepts/trace diagnostic in `doom/source/src/p_map.rs` (guest code) was REMOVED before landing.
- **E1M3 v45–v57 — blue-key cluster fight (2026-12-09, drives `e1m2v2_e1m3vN_drive.txt`, logs `e1m3_drive_vN.log`, analysis `~/workspace/doom-verification/e1m3_bluekey.py`).** **Correction to the v4–v44 record: the "three shotgun guys at (-2496,-1920), (-2528,-1968), (-2448,-1888)" do NOT spawn on Medium — those are WAD things 343/344/345 with flags=4 (hard-only).** E1M3 Medium has 74 monsters (matches totalkills 74); Hard would be 129. On Medium the actual blue-key-area fighters are imp idx 114, Shotguy idx 117, demon idx 118, imp idx 115 (spawn things 75 at (-2000,-2128) flags=14 and 129 at (-2304,-1600) flags=6). The player does NOT have the chaingun in E1M3 (owned=0x7 = Fist/Pistol/Shotgun). **BFS: the blue key does NOT need the yellow key.** Start (sector 62) → blue-key sector 162 is 17 hops direct (62→63→64→67→97→103→98→121 via ld 531→117→118→119→120→124→125→126→127→131→162 via ld 761); the yellow-key branch off sector 98 is separate (19 hops) and only needed for the EXIT (yellow door (400,-2288)). The soulsphere route (62→129) is 37 hops through the blue-key sectors — past the blue key, so it cannot help. **New `B` token (dev harness only, kept):** `B x y` fine-aims at a barrel (`fine_face`: coarse turns to 8°, then 1-tic turns to ~2° — the ordinary Face stops at 8°, too coarse for a 10u barrel at 150u+) and fires one blast, guaranteeing the shotgun is ready first (up to 40 tics). Blast math verified in the port: damage = 128 − dist (max(|dx|,|dy|) − target radius, clamped ≥ 0), no damage ≥ 128u; a barrel needs ≥ 4 of 7 shotgun pellets; at 143u one blast destroys it ~60–70%. **v45** barrel attempt: FAILED mechanically — the preceding `2` token left the pistol switching, so no shot fired and the player died earlier than v41 (leveltime 9597, 0 shells fired in the fight). **v46** (B token fixed): barrel EXPLODED (ammo 30→29, player unharmed, `barrel_after=None`) but kills stayed 29/74 — the monsters were not near it at blast time; died at (-2640,-1872), leveltime 9543. **v47** aim floor 8° + T close-gate removal: REGRESSED E1M2 (stuck wp 220, entered E1M3 at ~70 HP, wedged on a barrel at (-1676,-3135)); reverted. **v48** stand-and-fight F tokens: FAILED, died standing at the entry in 171 tics (3 shells, 0 kills); movement is the player's defense. **v49 blue key FIRST, skip the yellow-key detour (tokens 272–323 removed; switch pressed on the first pass through sector 101): BIG WIN — the player enters the blue-key area at 51 HP / 100 armor (was 26/57), saving ~46 HP (20 yellow-key fight + 26 pit crossing).** It died at (-2639,-1872), leveltime 6239, wp 320, kills 12/74 — only 212 tics in the area, firing 1 burst; it arrived ~3300 tics earlier, when the monsters were concentrated near the blue key. The player has NO yellow key in v49, so the exit (yellow door) would block after the blue key — a later drive must add the yellow-key detour AFTER the blue key. **v50** T close-gate removal alone: NO-OP, byte-identical to v49. **Root cause found: the direct line from (-2639,-1872) to the blue key crosses one-sided ld 217 at (-2653,-1853); the player slides along it into the corner at (-2640,-1840) and wedges — that is why v41/v46/v49/v50 all died at (-2639,-1872)/(-2641,-1873).** Dogleg: (-2600,-1820) → (-2680,-1810) → through ld 761 at (-2720,-1760). **v51** dogleg: wedged on the barrel at (-2496,-1856) at (-2521,-1882); kills 12→14. **v52 barrel + dogleg: BEST SO FAR — barrel detonated (player unharmed, 165u away, outside the 128u blast radius), player fought at wp 320 firing 6 bursts, killed 3 cluster monsters (Shotguy 117, imp 115, imp 114 — each died in 1 burst), and DIED at (-2543,-1776), leveltime 6455, wp 320, health 0, armor 71, ammo [159,32], kills 15/74, sim_hash `c3ec09f9` — at 1 HP to the demon idx 118 (150 HP, melee), ~150u from the blue key.** Only 3–4 of the 6 bursts consumed shells — the rest were dry 12-tic FIRE segments while the shotgun was still refiring (29-tic cycle). **v53** focus-fire (override threat with the focused target until it dies): NO-OP, byte-identical to v52 — each target died in 1 burst anyway; the player was not spreading damage, it was killing one monster per burst and dying to the 4th. **v54** sprint through the sector-122 lift approach (S on tokens 246–247): REGRESSED — died at (-2188,-1807), leveltime 2556, wp 250, before the green armor; leaving the lift Shotguy alive is worse than the 22 HP it costs to kill it. **v55** sprint the final approach (S at index 322): NO-OP, byte-identical to v52 — the player dies at wp 320 before reaching it. **v56** weapon-readiness check (idle 1 tic and continue when the weapon is not in its ready state, instead of burning a dry 12-tic segment): REGRESSED BADLY — the player entered E1M3 at 9 HP / 0 armor (vs 99/45) and died at wp 217, leveltime 762; the 1-tic idle leaves it standing still in E1M2's time-critical fights; reverted (the unused `monster_threat` helper from v53 was also removed). **v57** stimpack detour (+10 HP at (-2752,-1792), sector 131, right by the ld 761 doorway): NO-OP, byte-identical to v52 — the player dies at wp 320 before reaching the stimpack waypoint. Health trace (v52): enters E1M3 at 99/45; wp 213–217: 100 HP (both sector-67 medikits collected at ~100 HP); wp 224: 80/31 (20 HP in sector 97); wp 229–234: 78/30 (staircase); wp 243: 72; wp 246: 50/16 (22 HP + 11 armor in the sector-122 lift fight — the biggest single pre-blue-key chunk); wp 251: 50/100 (green armor); wp 318: 51/100, kills 12. So ~49 HP is lost before the blue-key area: ~20 sector 97, ~6 corridor, ~22 lift fight. **The remaining blocker is the demon (150 HP, melee-only): the player kills the 3 ranged monsters and dies at 1 HP to it.** It needs ~30+ HP more (to tank 1–2 bites while landing ~5 close-range blasts) or a way to kill the demon before it closes. The stimpacks at (-2624,-1664)/(-2752,-1792) are in sector 131 but past the wp 320 fight, so they do not help as placed. Dev-harness changes in `doom/source/src/main.rs` (dev-only, do not affect the guest lib, the pinned lib tests, or the baselines): `B` token + `fine_face`/`barrel_near` helpers (KEPT); the v50 T-gate removal, v53 focus-fire, and v56 readiness check were all reverted, so the autopilot is back to the v41 state (close-gate `(wp.close || wp.turn) && md > 120.0`, threat = `nearest_monster`, fire a 12-tic segment even if dry) — confirmed by v57 reproducing v52 byte-identically. After this pass, the tree is green: `cargo test --release` 276 passed, hostcheck 0 errors, `cargo build --release` clean zero warnings, title `d42d8d33`, DEMO1 `49585b58` / DEMO2 `7212c867` / DEMO3 `e4bc2184`, attract 5000 `28d7f540`, savetest PASS (`50c08603` → `169d85e4`), `check_catalog.py` 11 entries, 0 real derives (only comments mentioning it), no unsafe, banned std only in test-only reads.
- **E1M3 v58–v65 — the demon, eight more attempts (2026-12-09, drives `e1m2v2_e1m3vN_drive.txt` / `e1m2v2_e1m3v52_drive.txt`, logs `e1m3_drive_vN.log`).** All use the v52 drive as the base; the demon fight at wp 320 is a DPS race the player loses at 51–60 HP — it kills the 3 ranged monsters (Shotguy 117, imp 115, imp 114) and dies at ~1–13 HP to the demon (150 HP, melee-only). The burst log's `health` is the PLAYER's health; only 3 of the 6 v52 bursts consumed shells (the rest were dry 12-tic FIRE segments while the shotgun refired on its 29-tic cycle). **v58** demon-first targeting (prefer a Sergeant within 250u over the nearest monster): REGRESSED — died at (-2543,-1775), leveltime 6329, wp 320, kills 13/74; the player ignored a Shotguy at 43u and fired at a demon at 227u (shotgun barely damages at that range), taking 38 HP between bursts; reverted (a Shotguy at 43u is a more immediate threat than a demon at 227u; demon-first is only sane when the demon is close). **v59** T on wp 243 (turn-to-engage before the lift door): NO-OP, byte-identical to v52 — the door is still closed before the USE at wp 244, so there is no line of sight to turn toward. **v60** T on wp 246 (turn-to-engage after the USE, door open): NO-OP, byte-identical to v52 — the monsters close to 43u/62u during the W 40 wait, so they are already inside the 120u turn cap when wp 246 starts. **v61** shorten the post-USE wait (wp 245 W 40 → W 5): SAVED 4 HP in the lift fight (54/18 at wp 246 vs 50/16) but BROKE THE ROUTE — the player ground to a halt at wp 286, wedged on the barrel at (-2064,-2080), burning the tic budget. Root cause: the only way north is a ~36u squeeze between that barrel and the corner at (-2048,-2088) (wall ld 542 at y=-2088 blocks any eastern route); v61's player arrived at wp 285 9u further west than v52's and wedged instead of sliding past. **v62** backpedal-while-firing at the demon (DOWN+RSHIFT+FIRE when the target is a Sergeant; run 16 u/tic vs demon 10 u/tic): NO-OP, byte-identical to v52 — the backpedal never triggered because the player never TARGETS the demon; it dies while dry-firing at imp 114. Kept in main.rs (dev-only, demon-gated, never fires in E1M2). **v63** low-health weapon-readiness poll (if the shotgun is refiring and health < 20, idle 1 tic and re-check instead of a dry 12-tic segment): player survived 60 tics longer (died leveltime 6515 vs 6455, at (-2428,-1908)) and held 13 HP through the fight instead of dropping to 1 — but still died. The health gate (< 20) is safe: E1M1/E1M2 never drop below 25 HP, E1M3 stays ≥ 50 until wp 320, so E1M2 is unchanged (99/45, leveltime 8205). Diagnostic finding: the v63 "dry bursts" were actually idle polls — the burst log printed BEFORE the readiness check, so idles were logged as bursts with no shell consumed; the check is now before the log, so only live bursts print. **v64** stimpack grab at wp 253 (move the waypoint onto the stimpack at (-2176,-1664), sector 169 — the player is already at z=176 there, 39u away, outside pickup radius): WORKED as a pickup (+10 HP, 60 at wp 253) but the player still died at wp 320 after only 2 bursts, taking 30 HP before the first one (vs 14 in v52) — the +10 HP shifted the deterministic RNG and the monsters hit harder early, negating it. **v65** strafe-dodge while the weapon refires (alternate KEY_STRAFE_L/R + RSHIFT, 1 tic, instead of idling, when the readiness poll triggers): 3 live bursts only, died at (-2543,-1776), leveltime 6477 — the strafe did not save it; at 13 HP a single hitscan burst or bite is lethal, and dodging does not help against hitscan. **Pattern across v58–v65: marginal HP gains (+4, +10) are negated by the deterministic RNG cascade (any timing shift re-rolls the monsters' attack pattern), and the player cannot kill a 150 HP melee monster at ~13 HP — it needs ~30+ more HP at the demon (to tank 1–2 bites while landing ~5 close-range blasts) or a fundamentally different tactic.** Untried, for the next attempt: (a) a doorway choke / hold-and-fight at ld 761 (needs Wait waypoints to run the combat check, or a new Hold waypoint kind — an autopilot change affecting all waits, validate against the full-drive E1M2 end state 99/45 at leveltime 8205); (b) a high-ground lure — kill the demon from the sector-168 lift platform (floor 176, demon cannot climb 48u) after grabbing the blue key, then return north; (c) a bigger upstream HP saving (sector 97 costs 20 HP, lift fight 22 HP — same USE/wait/point-blank pattern as v61, so any change there must also survive the wp 285–286 barrel squeeze, e.g. by detonating that barrel from wp 284 with a B token first — the player there is ~129u away, just outside the 128u blast radius, so it takes no damage). Dev-harness changes kept in `doom/source/src/main.rs` (dev-only, guest lib untouched): v62 demon backpedal, v63/v65 low-health readiness poll + strafe-dodge (both health-gated to < 20 HP, demon/strafe scoped, E1M2 verified unchanged). After this pass the tree is green: `cargo test --release` 276 passed, hostcheck 0 errors, `cargo build --release` clean zero warnings, title `d42d8d33`, DEMO1 `49585b58`, `check_catalog.py` 11 entries, 0 real derives, no unsafe. E1M3 is NOT complete; E1M4–E1M9 not attempted; the yellow-key detour still needs re-inserting after the blue key before any drive can complete E1M3 (blue key → yellow key → exit via ld 967 stairs and ld 982 exit switch).
- **E1M3 v66–v71 — high-ground lure (impossible), Hold waypoint, B retry, staircase gap (2026-12-09, drives `e1m2v2_e1m3vN_drive.txt`, logs `e1m3_drive_vN.log`).** **High-ground lure (option 1) is GEOMETRICALLY IMPOSSIBLE as conceived.** The port's `aim_line_attack` (`p_map.rs:863`) limits the aim slope to ±`100*FRACUNIT/160` = ±0.625 (vanilla Doom's limit), and the gun is at player z+36. From the sector-168 platform (floor 176, gun at 212), a demon below in sector 122 (floor 32, body 32–88) needs horizontal distance ≥ (212−88)/0.625 = **198u** to be hittable, but the demon chases the player to ~30–60u. The player cannot hit the demon from the platform when it is directly below. Do not retry the high-ground lure. **New `H` token / Hold waypoint kind (dev harness only, kept):** `H n` holds in place and fights for up to n tics (full combat range as the turn cap, fires in place even at a demon — no backpedal, the point of holding is to keep the doorway), exiting early after 35 tics with no engagement. **v66** (B token detonating the squeeze barrel from wp 284 + W 40→W 5 at wp 245): +4 HP at wp 246 (54/18), squeeze barrel detonated cleanly, but the wp-320 barrel MISSED (RNG) and the player died at the ld 217 corner at wp 321 with 14 kills — worse endgame. Marginal gains negated again. **v67** (Hold at both upstream waits: H 45 at wp 223, H 60 at wp 245): the lift-fight Hold is a BIG WIN — wp 246 at **71/26 (was 50/16), zero damage in the lift fight** (one hold burst at Shotguy idx 64, dist 125). The door-fight Hold at wp 223 was useless (monsters >280u away at that point, it just idled 34 tics). But the drive broke at wp 287 — the wp-284 barrel MISSED again (RNG) and the player wedged on it. **B retry (dev harness only, kept):** the `B` token now retries up to 3 blasts until the barrel is gone (a single blast misses ~30–40% at 130–150u; v66/v67 both missed one). **v68** (v67 with wp 223 reverted to W 30): REGRESSED the lift fight (44/13) — the wp-223 revert shifted timing ~34 tics and re-rolled the RNG (the Hold engaged a different monster first, player took 13 HP before the first burst). The B retry worked (squeeze barrel gone in 2 attempts). Died at wp 321 at 45 HP. **v69** (v67 drive + B-retry binary): lift fight reproduced v67 exactly (71/26, sim `c41bbc77`); squeeze barrel destroyed on attempt 3; but the player STUCK at wp 295 (-1920,-1900) — the staircase climb now runs on the WEST side (x≈-1940, floor 88) and wedges in the **32u ld 132/133 gap** (player is 32u wide — an exact fit, any off-center drift wedges it). v52 climbed on the EAST side (x≈-1916, floor 96) and slid around ld 131's east end. **v70** (wp 295 moved west to (-1944,-1900) to clear ld 131's west end): NO-OP — still wedged in the gap (the player is off-center in it, not blocked by ld 131). **v71** (eastward detour: wp 295 → (-1880,-2000) through two-sided ld 132 into sector 109, then (-1880,-1900) north, clearing ld 131's east end by 8u): **STAIRCASE/GAP SOLVED** — player through to the blue-key area at **79 HP / 99 armor (was 51/100)**, wp 320 at leveltime 4641. But it DIED at wp 322 (-2517,-1891), leveltime 4981, kills 12/74 — it fired only 2 bursts (Shotguy idx 114 at 52u, demon idx 117 at 111u) and took 52 HP before the first burst. Root cause: the monsters are 400–500u away when the player enters, out of the 280u shotgun combat range, so they shoot it for free while it closes; the autopilot only fires when a monster is in front, and the monsters keep moving off-axis while it turns. **v72** (T turn-to-engage on the dogleg wp 322/323): **NO-OP, byte-identical to v71** (same sim `6aed80eb`, same death) — the turn cap was never the limiting factor; the player fired at anglediff -2/+3 (dead-on) when it fired, so it was already facing them; the problem is it only fired twice in 255 tics. **v73** (sprint the dogleg S + Hold 150 at the ld 761 doorway): FAILED — sprinting (no combat) ran the player into Shotguy idx 114 at (-2546,-1922), which blocked its path solid; the player got stuck, died, and respawned at the E1M3 start (-1647,-3216, health 100, pistol), and the drive aborted as "stuck" at wp 322. Sprint without fighting is unsafe when a monster is in the path. **v74** (Hold 200 in place right after the barrel at wp 321, letting the monsters come to the player): the Hold fired 3 bursts at 3 different long-range monsters (136u/208u/261u) and killed none — the shotgun is too weak at that range, and the target kept switching (see the focus-fire bug below). Then the player went directly to (-2720,-1760) without the dogleg, wedged on ld 217 at (-2639,-1872), and died at leveltime 18239 (it ground there for ~13000 tics). **v75** (Hold focus-fire: keep shooting the current target via new `monster_info` helper; removed the `target_health < th` reset that cleared the target on every successful hit; restored the dogleg after the Hold): NO-OP — same 3 bursts, same monsters; the focus-fire did not change the outcome (the first burst killed the Shotguy, so the target legitimately switched; the demon then did not die from 3 long-range bursts). The player died at the ld 217 corner (-2640,-1872) at leveltime 14785, wp 323, having burned all 24 shells (ammo [163,0,0,0], on the pistol). **v76** (Hold pistol-at-range: combat_range 400, prefer the pistol beyond 180u, shotgun inside — scoped to Hold only): focus-fire worked (killed the Shotguy, then 3 bursts into the demon idx 117 at 208u/196u/184u), but the demon (150 HP) did not die from long-range fire and the player died at 15 HP leaving the Hold (leveltime 4888, (-2521,-1999)). Diagnostic: the pistol only fired 1 bullet in 3 bursts — the weapon switch does not wait for the new weapon to raise, so the FIRE segment is dry (the pistol raise is ~14 tics: lower + raise). Standing still in the open at long range is a losing trade: the player takes full monster fire while its return fire is weak. **Chaingun: NOT pursued.** There is a chaingun (thing 109) at (-2080,-1376) with two ammoboxes, but it sits in a walled pocket (continuous walls at x=-1984 y=-1280..-1696 and x=-1952 y=-1696..-1344; only a ~3u-margin gap around the south ends) — too fragile for a detour. A chaingun preference was added to the Hold (v77 code, dead code unless the chaingun is ever owned; E1M2's player never owns it) but no detour was built. **v77** (v71's drive + a 1500-tic wait at the staircase after wp 296, out of the blue-key monsters' sight, so the player reaches the blue-key area at ~v52 timing ~6300 instead of ~4641): BACKFIRED — the player arrived at wp 320 at leveltime 6044 at 80/99, but the monsters had wandered right to the entrance during the wait; it took 66 HP in ~100 tics before its first burst (77→25) and died at wp 323 at leveltime 6227, kills 12/74, after ONE burst. The barrel was detonated by a monster's shot (attempt 2 found it already gone) with no kill. Arriving later is worse, not better — the monsters' positions at arrival are what matter, and they wander. **v78** (grab-and-run: sprint to the blue key, grab it, sprint out — the player outruns the demon 16 vs 10 u/tic): FAILED — the player died at wp 323 (-2516,-1876) at leveltime 6366, having sprinted straight into the monsters at the entrance (80/99 → 0/57 in ~260 tics); it never reached the blue key. **v79** (v71's early arrival + Hold 200 at the ld 761 doorway after wp 325, a choke where the monsters must come through one at a time): NO-OP, byte-identical to v71 (same sim `6aed80eb`, same death at wp 322, same 2 bursts) — the player dies on the approach before reaching the doorway, so the Hold never runs. **v80** (Go-branch readiness poll extended from health < 20 to all of E1M3, map == 3, so the player stops burning dry 12-tic FIRE segments while the shotgun refires): REGRESSED the upstream (arrived at wp 320 at 50 HP vs 79, 431 tics later, 30 shells) and still only fired twice — proving dry segments are NOT the limiter; the monsters are rarely in a fireable position (in front + in range), and the player spends its time turning and moving, not firing. REVERTED immediately; E1M2 re-validated byte-identical after the revert (99/45 at leveltime 8205, sim `41372013`/`7b658eb7`, repro5). **Pistol-at-range in Go: NOT tried** — the 12° aim tolerance means a ~42u miss at 200u, and the shotgun's spread is what compensates for the autopilot's coarse aim (v42 already proved the pistol's 15 dmg/shot is too weak in Go). **Assessment after v66–v80 (15 attempts): the blue-key fight is beyond the current autopilot.** The player arrives at 79/99 and dies after 2 bursts; the monsters' positions at arrival are effectively random (they wander during the ~4600–6000-tic upstream, and small timing changes cascade through the deterministic RNG); no arrival time, wait, sprint, Hold, poll, or weapon choice has changed the outcome. The autopilot only fires when a monster is dead-ahead and in range, and it cannot strafe-dodge while firing, use cover, or clear a room monster-by-monster — a fundamentally more capable combat mode (or a different approach to the room) is needed to win a 4-monster open-room fight. E1M2 re-validated after all v66–v80 autopilot changes: still 99/45 at leveltime 8205, sim `41372013`/`7b658eb7`, identical (repro5). Dev-harness changes kept in `doom/source/src/main.rs` (dev-only, guest lib untouched): `H` token + Hold branch, B retry (up to 3 blasts), Hold focus-fire (`monster_info` helper), Hold pistol-at-range (combat_range 400, pistol beyond 180u), Hold chaingun preference (dead code without the pickup). E1M3 is NOT complete; E1M4–E1M9 not attempted; the yellow-key detour still needs re-inserting after the blue key before any drive can complete E1M3 (blue key → yellow key → exit via ld 967 stairs and ld 982 exit switch).
E1M3 is still not pinned and not complete. The lift fight is now solved by the Hold (71/26 at wp 246, zero damage); the player reaches the blue-key area at 79 HP / 99 armor (was 51/100); the staircase gap is solved by the eastward detour around ld 131; the high-ground lure is geometrically impossible (aim-slope limit); the chaingun detour is too fragile to pursue. After 15 attempts (v66–v80) the blue-key fight itself is still unsolved: the player arrives at 79/99 and dies after 2 bursts, and the monsters' positions at arrival are effectively random (they wander during the long upstream; small timing changes cascade). No arrival time, wait, sprint, Hold, poll, or weapon choice changed the outcome — the autopilot only fires when a monster is dead-ahead and in range, and it cannot strafe-dodge while firing, use cover, or clear a room monster-by-monster. A fundamentally more capable combat mode is needed to win this 4-monster open-room fight. The yellow-key detour still needs re-inserting after the blue key before any drive can complete E1M3 (blue key → yellow key → exit via ld 967 stairs and ld 982 exit switch). E1M4–E1M9 not attempted. No port bug was found in E1M3 in any of these attempts.

## Verification bar (same as TM2/Blast)

Host-faithful stub check 0 errors; `cargo test --release`
passing; `cargo build --release` clean; `check_catalog.py`
passing; 0 `#[derive]`; boot to title, demo playback, and
input-driven E1M1 gameplay with the WAD; determinism check
twice byte-identical; frame times reported honestly against
the 10 ms standard (zero frames over 10 ms, not just means).

- **t211 ledge-drop sim split — CLOSED (2026-12-09, no guest
  change).** The Stage B split is gone. The C reference harness
  was rebuilt from scratch after the staging wipe (the Phase 4
  harness and all its evidence were lost): native Linux
  doomgeneric build, CMAP256 320x200, virtual 29 ms clock,
  `DG_DrawFrame` dump/trace/mobdump hooks, in
  `~/workspace/doom-verification/doom-ref/` (`doomgeneric_harness.c`,
  `build.sh`, `README.md`, `compare.py`; full write-up in the
  README). The rebuild is validated by reproducing the old
  harness's numbers exactly: title 100% full-frame vs Rust;
  E1M1 idle t1/t10/t35 100%; DEMO1 t100 99.9554% view and t150
  99.9126% view, same pixel regions as Stage B.
  Full DEMO1 per-tic trace comparison (rebuilt C harness vs
  current guest): 1681 common tics, **zero differing** — position,
  z, momentum, floorz, angle, health, M_Random and P_Random
  indices all byte-identical. The 29 C-skipped tics are the
  expected cadence (2–5 at startup during the melt wipe, then
  one every ~67 tics from the 29 ms clock). Frames t200/t210/
  **t211**/t212/t215/t220/t250 all 100% full-frame (t211 was
  62.20% in Stage B). Mobdumps at t211 and t240 identical.
  The ledge drop is byte-identical: z 0→−2→−5→−9→−14→−16,
  landing at the same position. The t970 sight fix put the
  player on the exact vanilla trajectory; no guest fix was
  needed. Baselines unchanged (title `d42d8d33`, DEMO1
  `49585b58`/`03640909`, DEMO2 `7212c867`/`5ab43ab0`, DEMO3
  `e4bc2184`/`d9e5bca0`, scripted play `d99ace1c`, attract
  `28d7f540`, savetest PASS, 274 tests, hostcheck 0 errors).
  - **NUkAGE edge column — re-confirmed NOT a port bug.**
    E1M5 idle t1 100%, t10 99.9907% view (the same 5 px,
    x 185–187, y 85–90, palette 6/7 swapped). Both renderers
    implement the identical fuzz formula (`*dest =
    colormaps[6*256+dest[fuzzoffset[fuzzpos]]]`, fuzzpos +1 per
    pixel, wraps at 50, 50-entry pseudo-random ±320 table
    copied as data); the sim is byte-identical (mobdumps
    identical at t10/t211/t240, traces identical). The only
    difference is the fuzz phase: at t10 the C fuzzpos is 28
    (start of frame) vs Rust 0 — a phase difference of 28,
    caused by the C harness rendering fewer frames (skipped
    tics 2–5, then one skip every ~67 tics; Rust renders every
    tic, matching real vanilla). The same mechanism accounts
    for the DEMO1 t230 (1 px, x 162 y 103) and t240 (88 px,
    x 138–158 y 85–113, values from {0,2,6,8,127} assigned
    differently) residuals: the t240 trace and mobdump are
    identical, so those are fuzz-phase too, not sim divergence.
  - Residual fuzz-phase pixels are a harness artifact, not a
    port deviation: in a real package the guest renders every
    tic at 35 Hz, exactly like the Rust dev harness, so its
    fuzz phase matches vanilla. No further action.
  - Still open after this pass: E1M3–E1M9 episode playthrough
    (E1M3 stalled on autopilot survivability, not a port bug);
    real-host behaviour (ROM-grant timing, `gamepkg run`)
    unverified; idmus DOOM II-track deviation; 16-slot button
    list skip vs `I_Error`; cheats disabled during demo
    playback (documented). (All three deviations are FIXED —
    see the I_Error fidelity note below, 2026-12-09.)

- **I_Error fidelity — idmus, button list, cheats during
  demos (done 2026-12-09).** Three small deviations closed;
  no baselines moved (title `d42d8d33`, DEMO1
  `49585b58`/`03640909`, DEMO2 `7212c867`/`5ab43ab0`, DEMO3
  `e4bc2184`/`d9e5bca0`, scripted play `d99ace1c`, attract
  `28d7f540`, savetest PASS, 276 tests, hostcheck 0 errors).
  - **Mechanism — `crate::doom::i_error` (doom.rs).**
    Vanilla I_Error (i_system.c) prints the message, runs
    its exit funcs and terminates the game process. The
    guest has no fatal-error service and the host compiles
    guests with panic=abort, so a panic is the guest's
    abort: the game terminates, as vanilla's I_Error
    terminates it, and the panic message is the vanilla
    message. Use only where vanilla I_Errors — never for
    recoverable conditions. A clean quit (quit_requested +
    ENDOOM) was rejected: vanilla terminates, it does not
    show the end screen and keep running. (Precedent:
    p_mobj.rs panics on internal invariants that cannot
    happen; p_inter.rs / p_enemy.rs degrade gracefully at
    I_Error sites that are unreachable for real data. The
    two sites below are reachable vanilla I_Errors, so
    they abort instead of silently diverging.)
  - **idmus — FIXED (s_sound.rs).** Verified in the C
    source first: S_ChangeMusic looks the lump up with
    W_GetNumForName (s_sound.c:637), which I_Errors when
    the lump is absent (w_wad.c:314). On a missing lump
    the guest now aborts with the exact vanilla message
    ("W_GetNumForName: d_<name> not found!" — namebuf is
    built as "d_%s" in S_ChangeMusic; the message is built
    by hand in a stack buffer, no format! macro in the
    guest). Demonstrated live: doom-dev --play
    I:1,D:1,M:1,U:1,S:1,1:1,2:1 types idmus12 on the v1.9
    WAD (commercial formula → track 12, Theda2, lump
    absent) and aborts with exit 134 (SIGABRT) and
    "W_GetNumForName: d_theda2 not found!" (log:
    ~/workspace/doom-verification/idmus-abort.log). The
    lookup is factored as `Doom::music_lump` so tests can
    pin the decision without triggering the abort (cargo
    test --release builds with panic=abort): theda2 is
    None, e1m1 resolves. The old idmus test asserted the
    stop-the-music deviation; it now asserts the lookup
    decision and keeps the Ultimate-path (idmus12 → E1M2)
    and idmus99 (IMPOSSIBLE SELECTION) cases.
  - **Button list — FIXED (p_spec.rs).** Verified in the
    C source first: P_StartButton I_Errors when no slot
    is free (p_switch.c:183, "P_StartButton: no button
    slots left!"). The guest now aborts with that exact
    message. The free-slot scan is factored as
    `free_button_slot` so tests can pin the decision
    without triggering the abort: 16 distinct lines fill
    all 16 slots → None; freeing slot 3 → Some(3). A
    live doom-dev demonstration is not feasible (17
    switches within 35 tics cannot be arranged by
    scripted play on a real map); the decision test plus
    the identical i_error mechanism demonstrated live
    for idmus is the evidence. Reaching this in real
    play requires 17 distinct button switches within 35
    tics — essentially unreachable, and vanilla crashes
    there too.
  - **Cheats during demos — FIXED (m_cheat.rs).** The
    blanket `demo_playback` guard in cheat_responder was
    stricter than vanilla and is removed. Vanilla's
    ST_Responder has NO demoplayback guard (st_stuff.c):
    cheats are blocked during non-singledemo demos only
    because G_Responder's menu-popup branch (g_game.c)
    consumes any key first, which the port mirrors in
    g_responder. In singledemo (-playdemo) that branch is
    skipped and cheats work, as in vanilla. Verdict:
    keep the menu-popup branch as the only gate (it
    already matched vanilla); no guard in the cheat
    responder. Tests: typing iddqd through g_responder
    during singledemo playback toggles god mode; during
    an attract demo the menu pops up and god mode stays
    off. The old test asserting the blanket guard
    (cheats_do_not_fire_during_demo_playback) is removed
    — its premise contradicted vanilla; the two new
    tests supersede it. Baselines cannot move: the
    responder only fires on key-down events and demo /
    attract runs feed none.
  Still open after this pass: E1M3–E1M9 episode playthrough
  (E1M3 stalled on autopilot survivability, not a port bug);
  real-host behaviour (ROM-grant timing, `gamepkg run`)
  unverified. No other known deviations remain.

- **Better combat mode + E1M3 COMPLETE (2026-12-13, drives
  v81–v97 in `~/workspace/doom-verification/`).** New per-tic
  combat controller in the dev harness (`main.rs` only, guest
  lib untouched): `X x y` combat-go and `R x y` room-clear
  tokens. Unlike the old segment autopilot (turn standing
  still, 12-tic stationary FIRE, idle tic between segments,
  nearest-monster, no LOS check), it decides every tic and
  combines keys like a player: turn toward the priority
  target while strafing in an orbit, keeping shotgun range
  (close on distant targets, back away from melee), firing
  the tic the weapon is ready and aim is inside the target's
  angular radius, dodging missiles perpendicular to their
  flight. Target priority by threat (hitscan first, then
  projectile, then melee unless imminent), LOS via
  P_CheckSight, cover behaviour (several LOS hostiles or low
  health pulls back to the R anchor), wall/obstacle
  repulsion, hazard avoidance (damaging floors, deep drops),
  door USE when progress stalls near a door line, and a
  progress watchdog with wall-follow escape. Raw per-tic
  input is recorded as `!KEYS:COUNT` segments (no idle tic)
  so drives replay exactly. E1M2 drive re-validated
  byte-identical (99/45, leveltime 8205, sim
  `41372013`/`7b658eb7`, record identical).
  Corrections to the earlier record: the key west of the
  staircase (thing 18, type 6) is the **yellow** key, not
  blue; the blue key is thing 19 (type 5) at (-160,-864).
  The yellow door (ld 912/913, floor 304) is a secret, not
  the exit route. Winning route: R room-clear at the
  yellow-key entrance (79/99 → cleared, kills 12→15, 4
  shots), north around the central block to the yellow key,
  back, south around to the blue door, north-west route to
  the blue key, back, blue door, outdoor sector 7, stairs
  trigger ld 967, exit door, exit switch ld 982.
  **E1M3 exit → intermission at leveltime 9783, health 7,
  armor 64, ammo [200,28], kills 52/74, items 20/95;
  E1M4 start leveltime 1, pos (2032,1120), health 7, armor
  64, sim_hash `aa464c93`** (v97 log
  `e1m3_drive_v97.log`). Health is low entering E1M4 — the
  outdoor/stairs fight cost 51→6. E1M4–E1M9 in progress.
  Note: the DOOM manifest `engine_version = ">=0.1.38,
  <0.2.0"` excludes the current 0.2.3 host; not changed here.

## Combat mode v2 + E1M4 complete (2026-12-13, drives v98–v115)

Combat controller additions (main.rs only): target-abandon (no
damage for 450 tics → ignore 350 tics, stops doorway fights);
chaingun preference vs 2+ LOS hostiles, with shotgun kept vs
melee targets under 210u; tighter shotgun aim tolerance
atan(12/dist) clamped 3–12°; X tokens retreat toward their
start position as cover when outnumbered (3+ LOS) or health
<35. E1M2 drive re-validated unchanged (99/45, sim
41372013/7b658eb7).

E1M4 (Command Control) complete live, no cheats (v115):
entered at 90 HP / 74 armor (E1M3 exit improved by the
exit-plateau medikit detour + combat v2), medikit/stimpack
detours, lift, chaingun, blue key — the tag-1 walk-trigger
doors close after a wait, so the route re-triggers them via
the north ring line (ld 676) both entering and leaving the
blue-key ring. Stepwise room-clears south to the blue door
and west to the yellow key, green armor + medikit, platform
switch ld 592 pressed from 24u (63u missed), yellow door,
raised platform to the exit ledge, exit switch ld 554.
E1M4 kills 27/54. E1M5 start: pos (-224,-624), health 24,
armor 93, ammo [239,43,20,1], sim_hash fed64cb9.

## E1M5 progress (2026-12-13, drives v116–v157)

New dev token Y x y: combat-go engaging only close threats
(150u), for pit/nukage crossings. E1M5 (Phobos Lab) route
worked out: stimpacks/green armor, north door, east stairs
medikit, east corridor trigger ld 271 (spec 22) raises the
nukage platform sector 91, platform east then north into the
yellow-key room (yellow key obtained, health ~57), backtrack
west corridor, yellow door ld 157, lift down to sector 18.
Blocker: crossing the west pit (sector 19, nukage) to the
switch ld 189 (spec 103, tag 2) that opens the east stairs
door sector 82 — cage imps north/south of sector 18 swarm
the crossing and kill the player (51 HP / 88 armor) in every
variant tried (X, Y, stepwise R, north/south openings).
Blue key, its switch ld 420 (tag 7), blue door and exit are
route-mapped but not yet reached live.

## Playthrough pinned + verification (2026-12-13)

Lib test e1m3_e1m4_exit_to_e1m5 replays the recorded v115
drive (playthrough_e1m1_e1m5.txt, raw ! segments + weapon
digits supported in the test runner): E1M1->E1M5, ending
E1M5 leveltime 42, pos (-224,-624), health 24, armor 93,
ammo [239,43,20,1], sim_hash 81437bab. Two live drives
deterministic identical. cargo test --release: 277 passed.
cargo build --release clean. Hostcheck 0 errors.
check_catalog.py passes. Guest lib: 0 real #[derive], no
unsafe, std::fs test-only. E1M2 drive unchanged
(99/45, sim 41372013/7b658eb7). Engine-version note stands:
manifest >=0.1.38,<0.2.0 excludes the 0.2.3 host; not widened.

## E1M5 complete (2026-12-13, drives v158–v174)

West-pit crossing beaten. Diagnosis: sector 18's west wall is
solid — the only pit entry is the north/south stairs to
sector 9, and crossing ld 191/192 (spec 2, tag 4) into
sector 9 opens both monster closets (sectors 31/39: imps,
spectre, shotguys each); the cage sectors 20/35 release via
spec 98 when the switch platform is entered. Winning route:
trigger the closets, retreat to a chokepoint anchor on the
north stairs and room-clear the funnel, then the far-west
secret detour (sectors 7/5/3/0: radsuit, chainsaw,
soulsphere) to enter the crossing strong, then a new dev
token Z x y (push-go: combat-go that skips hazard steering
and cover-retreat, which otherwise refuse/abort nukage
crossings) across sector 19 to switch ld 189, back via
sector 9, north lift sector 48, secret 49, west corridor,
east stairs (door sector 82 opened by ld 189), demon funnel
back to sector 89, sector-99 medikit detour via door 121,
sector-100 east column + north strip, blue key + green
armor, stairs, blue door, both sector-106 medikits, exit
switch ld 409. E1M5 kills 91/91, exit leveltime 19664.
E1M6 start: pos (32,-1376,48), health 44, armor 52, ammo
[153,84,20,3], sim_hash c09c0b3b; drive end leveltime 62,
sim_hash fc553ed1.

Dev harness: --fast flag (Doom.fast, default false) skips
sound_tick+display in tick() for drive iteration; verified
byte-identical record/sim_hash with and without on the full
drive. Route lessons: door auto-USE needs goal_dist > 60, so
aim goals beyond doors, not inside door sectors; barrel
obstacle repulsion blocks goal arrival within ~81u of a
barrel; sector bboxes overlap — check real sector shapes
(ASCII point-in-sector map) before placing waypoints.
Reverted after regressing E1M4 (death wp 474): door-USE
toward-goal filter, goal_dist threshold change, obstacle
repulsion fade near goal. E1M4 drive is fragile to
controller changes; fix via route tokens.

Lib test e1m5_exit_to_e1m6 replays the recorded v174 drive
(playthrough_e1m1_e1m6.txt): E1M1->E1M6, ending E1M6
leveltime 62, pos (32,-1376), health 44, armor 52, ammo
[153,84,20,3], sim_hash fc553ed1. Deterministic across two
runs (fast + non-fast records byte-identical). cargo test
--release: 278 passed. cargo build --release clean, zero
warnings. Hostcheck 0 errors. check_catalog.py passes.
Guest lib: 0 real #[derive], no unsafe. E1M2 drive unchanged
(99/45, leveltime 8205, sim 41372013). E1M6–E1M9 next.

## E1M6 complete (2026-12-13, drives w1–w26)

E1M6 (Central Processing) complete live, no cheats, kills
113/118, exit leveltime 26657. Route: stimpacks/shotgun/
rockets at start, red key east first (blue key is behind
the red door; pedestal crossing opens the tag-10 closets),
chaingun + closet medikits, red door west, blue key,
megaarmor/medikit sector 180 via a direct push-go nukage
crossing (the radsuit detour north is a long nukage
exposure — skip it) and the south stairs return loop to
the start, north door, blue door east, switch ld 438 in
sector 221 (press from 36u; 96u missed) opens tag-4 door
242, sector-215 medikits, yellow key, rocket launcher +
invis sector 190, medikit 152, lowered platform 151,
nukage 149, lift sector 92 + yellow door 94, switch
ld 822 in sector 51 (opens door 37), sector-34 medikit,
funnel retreat to sector 41, sector-20 trigger/retreat
cycles to the sector-95 anchor (open-ground and doorway
room-clears both die to the demon/shotguy convergence),
switch ld 599, closet funnel, spectre pit, exit switch
ld 627. E1M7 start: pos (96,528), health 61, armor 16,
ammo [89,99,60,19], sim_hash c2144d49; drive end
leveltime 62, sim_hash 0c4c6960.

Dev harness: drive tic budget raised 60000 -> 300000 (the
full-episode drive exceeds the old cap at E1M6). Route
lessons: verify every waypoint with point-in-sector (bbox
centers are often solid); switch presses must be within
USE range of the line; room-clear leash wanders deep into
converging groups — trigger/retreat cycles beat anchors
in open areas.

Lib test e1m6_exit_to_e1m7 replays the recorded w26 drive
(playthrough_e1m1_e1m7.txt): E1M1->E1M7, ending E1M7
leveltime 62, pos (96,528), health 61, armor 16, ammo
[89,99,60,19], sim_hash 0c4c6960. Deterministic across two
runs (fast + non-fast records byte-identical). cargo test
--release: 279 passed. cargo build --release clean, zero
warnings. Hostcheck 0 errors. check_catalog.py passes.
E1M7–E1M9 next.

## E1M7 complete (2026-12-13, drives x1–x25)

E1M7 (Computer Station) complete live, no cheats, kills
78/84, exit leveltime 22665, exit pos (1935,-2319).
Route: shellbox, door 62 south to sector 13, east to lift
sector 23 tag 1, east strip sector 27 (goal (1440,-464);
aiming at sector-26 floor drops the player west off the
lift), yellow key sector 47, yellow door 39 south,
sector-116 trigger/retreat vs the tag-3 platform shotguys
(open entry dies), west through red door sector 2, lift
sector 70, red key sector 73, back east (health fell to
12; medikit sector 12 via stairs 53–59), red door 79,
blue key sector 76 grabbed from below the platform (32
step, do not goal the key pos), yellow door, east around
sector-36 platform, blue door 89, south route 85/86/144/87
(sector-82 step traps steering), switch ld 762 in sector
128 from (352,-1760) facing north (opens door 104; 83u
facing south missed), door 104, medikit sector 108, exit
switch ld 810 facing east. Skipped: megaarmor sector 3
nukage, soulsphere sector 71 (narrow stair entry timed
out). E1M8 start: pos (-128,-224), health 77, armor 64,
ammo [72,100,60,19], owned 0x9f (no plasma; cells
unusable), sim_hash bf7bd649; drive end leveltime 62,
sim_hash e27f9bbe.

Lib test e1m7_exit_to_e1m8 replays the recorded x25 drive
(playthrough_e1m1_e1m8.txt). Deterministic across two runs
(fast + non-fast records byte-identical).

## E1M8 complete — episode finale (2026-12-13, drives y1–y13)

E1M8 (Phobos Anomaly) complete live, no cheats, kills
16/27, secrets 1/1, finale leveltime 5793, end pos
(606,6491) health 6, armor 45, ammo [56,100,60,7],
sim_hash b80002c7. Route: switch ld 141 lowers sector
10, demon-pit room-clear (8 kills, 77->27 HP), soulsphere
sector 24 (127 HP), sector 32 medikit + green armor
(124/99), corridor sector 26, lift sector 28 tag 6,
trigger baron doors ld 176 tag 5 at (416,2700), retreat
push-go to corridor mouth (416,2432), room-clear funnel:
both barons dead untouched at 124/99, 12 rockets fired.
Arena rocketbox (416,3904) + medikit (416,4032), drop to
pit sector 29, switch ld 233 spec 7 at (320,4370) facing
north builds the tag-9 stairs (spec 7 is a switch, not a
walk trigger — diagonal corner crossings do nothing),
climb to teleporter pad sector 68, spec-11 end pit
sector 66 drains health to 6 and ends the episode.

Combat mode (dev harness only): boss-class targets
(Bruiser/Knight/Cyborg/Spider) get rocket preference at
dist > 150 and range-keeping radial (back away under
260, approach over 340) so the baron never closes to
melee/splash. Before this, chaingun orbit at 100–150u
emptied 72 bullets killing ~1 baron and died (y1–y5);
open-arena and ammobox-grab variants also died. New Dash
token `V x y` (per-tic strafe-run steering, no combat)
added for timed windows; unused by the pinned drives.
Earlier levels unchanged: every y-drive prefix reproduced
the pinned intermissions/sims through E1M7 (E1M2 end
99/45, leveltime 8205, sim 41372013).

Lib test e1m8_finale_episode_complete replays the
recorded y13 drive (playthrough_e1m1_finale.txt):
E1M1->FINALE. Deterministic across two runs (fast +
non-fast records byte-identical, md5
355956e12638c034432890974134e20f).

## E1M9 not reached — secret-exit chain blocker

E1M9 is the secret level, reached only from E1M3's secret
exit switch ld 785 spec 51 in sector 35. The pinned
full-episode drive took E1M3's normal exit, so E1M9 was
attempted as a branch drive (z1–z36 in
~/workspace/doom-verification/, prefix = pinned tokens
through E1M3 wp333). Chain mapped: blue-key area platform
sector 165 (floor 176, tag 2) lowers via walk triggers
ld 116 (sector 120/124), ld 235 (166/167), ld 396
(151/152); stepping on it crosses ld 231 spec 2 opening
secret door sector 167; north through 166/154/153/157/
156/159 to switch ld 360 spec 20 tag 27 in sector 173,
which raises nukage pit sector 66; then door sector 51
(opened by crossing ld 988 spec 2 tag 12 in the pit),
52, door 53 (ld 54 tag 48), sector 32, cross ld 88
tag 51 opening doors 33/34, sector 31, doors 45/43,
sector 35 secret exit. Blocker: the tag-2 platform window
is ~129 tics (down 12 + wait 105 + up 12 at speed 4);
the ld 116 trigger is ~1050u from the platform and the
controller's best sprint (push-go waypoints, Dash token,
pre-positioning east of the trigger) arrives at the
platform edge ~15 tics after it has risen past step
height, every variant. No port bug found; the guest sim
matches vanilla plat timing. E1M9 itself (147 sectors)
was not attempted. Remaining open overall: E1M9 via the
secret chain, real-host run (needs Jeffrey's creator key
or a maintainer release), 0.2.3 host acceptance of the
engine_version bound.

## E1M9 reached — secret chain solved, exit endgame open

(2026-12-13, drives z37–z150 in ~/workspace/doom-verification/.)

Timed platform beaten: root cause was the dev Dash token —
`segment()` holds keys then runs one idle tic (half speed)
and steering faced the goal (straight run). Rewritten as
SR40 strafe-run: per-tic RUN+UP+STRAFE_L/R via tic_raw,
facing offset atan(40/50) ≈ 38.66°, side held for the whole
dash (`V x y [side]`). Combined with a momentum-preserving
ld 116 trigger crossing (staging slide SE of the trigger,
dash NW across it at full speed), the platform is reached
with large margin: dash legs t5726→5756→5778, platform
sector 165 floor 128 at leveltime 5818. Secret exit fired
first in z42; current best spine (z126) exits E1M3 at
85 HP / 81 armor, kills 34/74, secret exit leveltime
10105, E1M9 start sim 101947bf. Combat changes kept
(dev harness only): melee-pack repulsion (los >= 3, melee
within 180u), rockets vs groups (los >= 2, 190–430u),
chaingun vs melee beyond 120u, weapon tokens 4–7.
Reverted after breaking E1M3: hitscan orbit-flip 12,
stronger cover pull, melee target priority, stronger pack
repulsion (3.0), goal-progress bias. E1M3 soulsphere
(thing 9) investigated and geometrically sealed in single
player (ld 434 crossing blocked by step check, east ledge
ML_BLOCKING, no teleporters); do not retry.

E1M9 facts: key-door D1 specs are 32 blue / 33 red /
34 yellow (swapped vs DR; port matches vanilla p_doors.c,
no guest change). Proven route: yellow key west (barrel +
room-clear) → NW rocket launcher/medikits → run-go return
→ south-stairs red key (barrels + room-clear + SE stimpack/
medikit, health 100) → chaingun secret via plat-124 reverse
entry from sector 120 → SW red door east entry + stairs
funnel → switch ld 362 (opens blue-room door 130) → blue
medikit door → blue demons room-clear → blue key → blue
door → exit basin. Best drive z126: basin entry 75 HP,
kills 57/72, switch alcove reached at 31 HP after pressing
ld 567 (bridge sector 17 raises); dies on the bridge/
underpass leg to sector 16 (best kills 61/72, z149/z150).
Exit endgame damage (~75 HP from basin entry) exceeds the
health budget; alcove leg alone costs ~36 HP. E1M9 not yet
complete, not pinned. Verification at this checkpoint:
cargo test --release 281 passed, hostcheck 0 errors,
check_catalog.py passes, E1M2 end state unchanged
(99/45, leveltime 8205, E1M3 start sim 41372013).
Best endgame spine after z150: chaingun plat wait W 160→200,
W 17 before basin dash, X (not Z) alcove leg, then W 21 after
basin room-clear or dash side -1: alcove reached at 56 HP,
kills 61/72, items 8/43, secrets 1/2; bridge/underpass leg
to sector 16 still lethal (ranged sector-16 monsters +
closet spectres; X legs stall on cover retreat and time out
alive at 40–52 HP, Z legs die crossing). Reverted endgame
experiments: map-9 goal-progress bias, wider melee keep-away,
rocket group range floor 145 (splash deaths). E1M9 completion
needs a fundamentally better exit fight or ~30 more HP/armor
entering the basin; green-armor NE pit and west-stimpack
underpass routes were tried and cost more than they return.


## Phase 7 — GamePKG 0.4.x `game_main` migration, 1x–4x internal scaling, and SIMD

- Migrated the guest runtime from retired `game_tick` to GamePKG 0.4.x
  `native_service_entry = "game_main"` (`doom/source/src/runtime.rs`):
  - Capability ROM grant kind 3 (`file_rom_view` / `file_read`)
  - Capability save grant kind 2 (`doom-saves.blob` atomic replace via
    `file_open` / `file_write` / `file_sync` / `file_replace`) + legacy kind 5
    migration
  - Launch options via `launch_settings()` (`--render-scale 1..4`,
    `--fullscreen`/`--windowed`, `--aspect-ratio 4:3|16:9`, `--antialiasing`)
  - Independently resizable window scaling (`window_state()` + `fit_aspect_rect`
    + `image_create`/`present`/`image_release`)
  - Non-destructive keyboard + mouse + gamepad merging, `` ` `` stats overlay,
    `Alt+Enter` fullscreen toggle, `Alt+F4` clean exit, exact rational 35 Hz
    loop (`monotonic`/`wait_until`)
- Separated dev harness (`doom-dev`), dev `gamepkg.rs` shim, playthrough
  scripts, and all 48 test modules out of `doom/source/` into repo-root `dev/`
  so `doom/source/` passes GamePKG 0.4.x `source::scan`, `portability.rs`,
  isolated native compilation, and `audit::objects` with zero exceptions.
- Implemented true 1x–4x internal resolution scaling (`320x200` to `1280x800`)
  across `video.rs`, `r_defs.rs`, `r_main.rs`, `r_bsp.rs`, `r_segs.rs`,
  `r_plane.rs`, `r_sky.rs`, `r_things.rs`, `r_draw.rs`, `v_video.rs`,
  `am_map.rs`, `f_finale.rs`, `f_wipe.rs`, `endoom.rs`, and `m_menu.rs`
  (including live `F11` `GAMMATABLE` gamma and mouse turning/strafing).
- Added compile-time GamePKG SIMD (`simd_u32x8_add`/`shr`, `simd_f32x8_mul`/
  `mul_add`) in `video.rs`, `r_draw.rs`, and `s_sound.rs`.
- Verification: `cargo test --release` in `dev/` passes 284/284 tests; vanilla
  `TITLEPIC` (`d42d8d33`), `DEMO1`/`2`/`3`, `SAVETEST`, and 1x/2x/4x `sim_hash`
  match bit-for-bit; headless frame times average 0.53 ms (1x), 1.45 ms (2x),
  1.06 ms (2x heavy E3M5), and 2.81 ms (4x).

## Phase 8 — Vanilla Accuracy Pass & Generic + SIMD Optimizations

- **Accuracy fixes (all vanilla 1x baselines & `sim_hash` preserved bit-for-bit)**:
  - `s_mus.rs`: fixed `release_voice` key-off masking (`& 0x1f` instead of `& 0x03`) so released notes preserve their 3-bit OPL octave `block` instead of dropping 3–5 octaves; fixed percussion channel volume filter to check remapped `MIDI_PERCUSSION_CHAN` (`9`).
  - `opl.rs`: upgraded to YM3812-accurate synthesis — exponential `TL_GAIN[64]` (0.75 dB/step) and `SL_GAIN[16]` (3.0 dB/step) tables, full ±4-cycle FM phase modulation (`4.0 * PHASE_CYCLE`), 2-sample averaged feedback, `KSL_ROM` key-scale-level attenuation, `KSR` key-scale-rate adjustment, 3.7 Hz AM tremolo and 6.1 Hz FM vibrato LFOs, and precomputed per-register step constants.
  - `s_sound.rs`: removed double music-volume attenuation (`s_mus` already scales OPL2 carrier TLs) and balanced OPL master gain (`0.35`, zero clipping).
  - `r_draw.rs` / `d_main.rs`: implemented vanilla `F5` low-detail (`detailshift == 1`) pixel-doubling across wall, sprite, fuzz, translated, and span drawers; added `redraw_view_border` for `screenblocks < 10` so overlays never leave stale border pixels; fixed `M_PAUSE` patch centering for shrunk viewports.
  - `p_inter.rs`, `f_finale.rs`, `r_things.rs`: added `AM_Stop()` on console-player death; wired Episode 3 bunny scroll pistol sound and DOOM II cast call see/death/attack sounds; used `wrapping_add` in `draw_sprite` opening-table offset.
  - `doom.rs` / `f_wipe.rs` / `endoom.rs` / `runtime.rs`: fixed `f_wipe.rs` melt step to authentically slide/drip the old screen downward (`start[r2 - y2]`) instead of revealing over a static start screen; added live 35 Hz frame-by-frame melt in `game_main` (`Doom.live_wipe = true`); replaced the illegible 4×8 horizontally-subsampled `STCFN` `ENDOOM` hack with a native-resolution 80×25 VGA CP437 bitmap font renderer (`8×16` cells at 2× `640×400`, `12×24` at 3×, `16×32` at 4×, crisp 3×5-in-4×8 at 1×) with palette-0 reset; fixed stray post-`present()` cursor reset in `runtime.rs` and switched to unlocked OS cursor hiding (`cursor_visible(false)` while focused, no `cursor_locked`).
- **Generic & GamePKG SIMD optimizations**:
  - Zero-copy wall texture columns (`r_data.rs`, `r_segs.rs`, `r_sky.rs`) and visplane flats (`r_plane.rs`), unchanged-span skipping, tight `vis.x1..=vis.x2` sprite clip copies and stack-allocated vissprite sort (`r_things.rs`), cached `STARMS` lump (`st_stuff.rs`), hoisted bezel lookups (`r_draw.rs`), and 1x/2x/4x scale-specialized patch blits (`v_video.rs`).
  - GamePKG SIMD (`simd_u32x8_add`/`shl`/`shr`, `simd_f32x8_add`/`mul`/`mul_add`/`abs`/`max`/`dot`) in `video.rs` (256-entry RGBA8 LUT + 8-pixel streaming), `r_draw.rs` (`draw_column`, `draw_sprite_column`, `draw_span` with short-run guards & hoisted bounds), `opl.rs` (8-sample batched OPL2 rendering), and `s_sound.rs` (hoisted per-tic gains + SIMD stereo mixing and peak/RMS metering).
- **Verification**:
  - `cargo test --release` in `dev/`: **290 passed; 0 failed** (6 new tests for OPL2 TL/FM, MUS key-off block bits, low-detail pixel doubling, live melt wipe, downward melt dripping, and 2× native VGA `ENDOOM`).
  - Baselines bit-exact: `TITLEPIC` `d42d8d33`, `E1M1 1x` 0/64,000 diffs, `DEMO1` `050fe17d`/`49585b58`/`03640909`, `DEMO2` `6fb3aaad`/`7212c867`/`5ab43ab0`, `DEMO3` `6eff80b9`/`e4bc2184`/`d9e5bca0`, `SAVETEST` `50c08603` -> `169d85e4`.
  - Portable release frametimes: `demo1` 1x `0.53 ms`, 2x `0.74 ms` (`1.70×`), 4x `2.07 ms` (`2.03×`); `heavy` E3M5 1x `0.39 ms`, 2x `0.45 ms` (`2.25×`), 4x `1.55 ms` (`2.35×`); `0` gameplay frames over 10 ms at all scales.
