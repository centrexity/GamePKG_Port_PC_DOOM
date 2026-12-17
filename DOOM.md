# DOOM for GamePKG

A 100% Rust native port of DOOM (1993) to GamePKG using the audited GamePKG 0.4.x
native-services SDK (`game_main`) only. The guest (`doom/source/`) carries zero
Cargo dependencies, zero C, zero `unsafe`, and no host-owned engine; it is
statically compiled by GamePKG with no emulation. Your own original PC
`DOOM.WAD` or `DOOM2.WAD` is read in place through a read-only ROM grant; no
WAD or extracted assets are included. Total package memory limit is 512 MiB (covering GamePKG 0.4.x process, graphics, media, and diagnostics budgets).

## Build and Run

```sh
gamepkg keygen -o /path/to/private/creator.key
gamepkg pack doom -o /path/to/doom.gamepkg --key /path/to/private/creator.key
gamepkg install /path/to/doom.gamepkg --trust-creator
gamepkg build com.gamepkg.doom --optimized
gamepkg run com.gamepkg.doom --rom /path/to/DOOM.WAD --render-scale 2
```

Supported launch options (from CLI or `gamepkg configure-graphics` / GUI):
- `--render-scale 1|2|3|4`: true internal 3D & 2D resolution scaling (`320x200`,
  `640x400`, `960x600`, `1280x800`; default `2`). Simulation stays 100%
  bit-identical across all scales.
- `--windowed` / `--fullscreen`: initial window mode (the window is
  independently resizable and scales the internal framebuffer cleanly while
  preserving aspect ratio).
- `--aspect-ratio 4:3|16:9`: 4:3 CRT aspect ratio (default) or 16:9 widescreen
  presentation.
- `--antialiasing off|fxaa|smaa`: nearest-neighbor crisp pixels (`off`,
  default) or linear presentation filtering.

## Controls & Hotkeys

- **Stats overlay**: `` ` `` (backtick) toggles the live performance overlay
  (frame render time, FPS, tic/frame counters, internal resolution/scale, and
  window size).
- **Fullscreen**: `Alt+Enter` toggles fullscreen.
- **Quit immediately**: `Alt+F4` exits cleanly.
- **Keyboard**: Arrows move and turn, Left/Right `Ctrl` fire, `Space` uses
  doors/switches, Left/Right `Shift` run, Left/Right `Alt` strafe, `,` / `.`
  strafe left/right, `1`-`8` select weapons, `Tab` toggles the automap,
  `-` / `=` resize the viewport (up to HUD-less fullscreen at block 11),
  `F11` cycles the 5-level `GAMMATABLE` brightness, `Enter` confirms menus,
  `Escape` opens/closes menus, and original function-key shortcuts (`F1`-`F10`)
  and cheats work.
- **Mouse**: Relative horizontal mouse movement turns (or strafes while holding
  strafe), left button fires, right button uses, middle button strafes.
- **Controller**: D-pad or left stick moves/turns, right stick turns, `B` /
  right trigger fires, `A` uses, `Y` / left trigger runs, `X` toggles automap,
  `LB` / `RB` strafe left/right, `Start` confirms, `Select` opens the menu.
  Keyboard, mouse, and gamepad inputs merge non-destructively.

## Architecture & Optimizations

- **Package (`doom/`)**: Pure dependency-free Rust library (`doom/source/`)
  exporting `pub fn game_main()`. All host I/O goes through GamePKG's injected
  `gamepkg` compatibility layer (`grants`, `file_rom_view`, `file_read`,
  `file_open`/`file_write`/`file_replace`, `launch_settings`, `window_state`,
  `fullscreen`, `cursor_locked`/`cursor_visible`, `image_create`/`present`/
  `image_release`, `audio`, `input_events`, `gamepad`, `monotonic`,
  `wait_until`, `diagnostic_bytes`).
- **Vanilla accuracy**:
  - Authentic YM3812 OPL2 FM synthesis (`opl.rs`, `s_mus.rs`): exponential
    0.75 dB/step Total Level and 3.0 dB/step Sustain Level tables, full ±4-cycle
    FM phase modulation, 2-sample averaged feedback, `KSL`/`KSR` key scaling,
    3.7 Hz AM tremolo and 6.1 Hz FM vibrato LFOs, octave-preserving key-off,
    and single-stage carrier volume scaling (no double attenuation).
  - Authentic 35 Hz live downward-dripping screen melt wipe (`f_wipe.rs`,
    enabled in `game_main`), native high-res 80×25 VGA CP437 `ENDOOM` exit
    screen (`endoom.rs`), `F5` low-detail pixel doubling (`r_draw.rs`),
    `screenblocks < 10` border refresh & centered `M_PAUSE` positioning,
    automatic `AM_Stop` on player death, and Episode 3 bunny / DOOM II cast
    finale sound effects.
  - Unlocked OS cursor hiding (`cursor_visible(false)` while focused,
    restoring cleanly on unfocus/exit without trapping the mouse).
- **Generic & SIMD optimization**: Hot loops eliminate per-column/per-plane
  copies, cache per-frame WAD lookups (`STARMS`, `BRDR_*`), specialize 1x/2x/4x
  patch blits, and use GamePKG's compile-time SIMD helpers (`simd_u32x8_add`/
  `shl`/`shr`, `simd_f32x8_add`/`mul`/`mul_add`/`abs`/`max`/`dot`), which lower
  to AVX2 / SSE2 / NEON or portable scalar depending on target CPU (`gamepkg
  build --optimized`):
  - `video.rs`: 256-entry SIMD RGBA8 LUT + 8-pixel-wide streaming conversion.
  - `r_draw.rs`: 8-pixel-wide bit-exact wall (`draw_column`), sprite
    (`draw_sprite_column`), and flat span (`draw_span`) stepping with short-run
    guards and hoisted slice bounds.
  - `r_data.rs`, `r_segs.rs`, `r_plane.rs`, `r_things.rs`, `v_video.rs`:
    zero-copy texture columns and flats, unchanged-span skipping, tight sprite
    clip copies, stack-allocated vissprite sorting, and scale-specialized patch
    blitting.
  - `opl.rs`, `s_sound.rs`: 8-sample-wide batched OPL2 FM synthesis, hoisted
    per-tic SFX channel gains, and 8-frame-wide stereo 48 kHz SIMD mixing +
    peak/RMS metering.
- **Dev harness & tests (`dev/`)**: Separate workspace crate (never shipped in
  `doom/`) hosting `doom-dev` headless verification and all 290 unit and full
  Episode 1 playthrough tests.

## Verification

- **Unit & playthrough tests (`dev/`, `cargo test --release`)**: 290 passed,
  0 failed (covers WAD, zone, fixed point, tables, RNG, video/gamma, patches,
  input/gamepad/mouse, menus, HUD, status bar, automap, renderer BSP/segs/
  planes/sky/sprites, low-detail doubling, OPL2 exponential TL/FM/key-off/MUS/
  SFX audio, saves, live dripping and headless wipes, intermission, finale,
  high-res VGA ENDOOM, 1x-4x internal resolution scaling, bit-exact SIMD
  equivalence, DEMO1/2/3 determinism, and full E1M1->E1M8->FINALE playthroughs).
- **Vanilla accuracy baselines (`DOOM.WAD` registered v1.9)**:
  - `TITLEPIC` framehash: `d42d8d33`
  - `E1M1` 1x frame: 0 / 64,000 pixel diffs vs vanilla baseline
  - `DEMO1`: 1710 tics, `demo_hash=050fe17d`, `sim_hash=49585b58`, frame `03640909`
  - `DEMO2`: 2347 tics, `demo_hash=6fb3aaad`, `sim_hash=7212c867`, frame `5ab43ab0`
  - `DEMO3`: 3863 tics, `demo_hash=6eff80b9`, `sim_hash=e4bc2184`, frame `d9e5bca0`
  - Save/load round-trip: `PASS` (`sim_hash=50c08603` -> `169d85e4` exact match)
- **Headless frame times (`doom-dev --frametimes`, 35 Hz budget = 28.57 ms,
  10 ms target; portable release build without `-C target-cpu=native`)**:
  - 1x (`320x200`) `demo1` / heavy E3M5: mean `0.53 ms` / `0.39 ms`, `0` frames > 10 ms
  - 2x (`640x400`) `demo1` / heavy E3M5: mean `0.74 ms` / `0.45 ms` (`1.70x` / `2.25x` vs pre-opt), `0` frames > 10 ms
  - 4x (`1280x800`) `demo1` / heavy E3M5: mean `2.07 ms` / `1.55 ms` (`2.03x` / `2.35x` vs pre-opt), `0` gameplay frames > 10 ms

Out of scope: multiplayer / netgame, extra PWAD/mod loading, DeHackEd.

Engine behaviour reference: https://github.com/ozkl/doomgeneric
