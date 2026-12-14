# DOOM for GamePKG

A 100% Rust native port of DOOM (1993) to GamePKG using native
services only — the same architecture as the Twisted Metal 2 and
Blast Corps ports. The guest is an original Rust reimplementation
of the doomgeneric behaviour (see `host-integration/engines/doom/`
for the reference source); it carries no C, no dependencies, and no
host-owned engine. Your own original PC DOOM.WAD or DOOM2.WAD is
read in place through a ROM grant; no WAD or extracted assets are
included. Total package memory is capped at 96 MiB.

```sh
gamepkg keygen -o /path/to/private/creator.key
gamepkg pack /path/to/GamePKG_Ports/doom -o /path/to/doom.gamepkg --key /path/to/private/creator.key
gamepkg install /path/to/doom.gamepkg --trust-creator
gamepkg build com.gamepkg.doom
gamepkg run com.gamepkg.doom --rom /path/to/DOOM.WAD --frames 120
gamepkg-gui
```

Select the package and add your WAD under **ROM files**, then Play. No signing key or Python is needed for players.

Desktop controls use original bindings: arrows move and turn, Ctrl
fires, Space uses doors/switches, Shift runs, Alt strafes, comma
and period strafe left/right, and Tab toggles the automap. Enter
confirms menus, Escape opens/closes them, and original
function-key shortcuts work. Controller: B fires, A uses, Y runs,
X maps, shoulders strafe, Start confirms and Select opens the
menu. Backquote toggles the stats overlay.

## Status

- **Phase 0 (scaffold): done.** Native-services manifest
  (`native_services`, `game_tick`, v0.2.0), guest skeleton,
  ROM-grant WAD loading, `draw_image` presentation, stats
  overlay, `doom-dev` headless harness, host-faithful stub
  check at 0 errors, `check_catalog.py` passing.
- **Phase 1 (title): in progress.** WAD directory, zone
  allocator, fixed point, trig tables, random, palette and
  patch drawing — `doom-dev --title` renders TITLEPIC.
- **Phase 2 (game core):** startup, game state machine, menu,
  demo playback (DEMO1/2/3).
- **Phase 3 (play simulation):** map setup, mobjs, enemy AI,
  sectors, saves.
- **Phase 4 (renderer):** BSP, segs, planes, things, column
  drawing — pixel comparison against reference renders.
- **Phase 5 (sound + music):** SFX mixing and MUS/OPL music
  through host audio; saves; finale, wipe, intermission,
  status bar, automap, cheats, config, ENDOOM.
- **Phase 6 (finish):** full playthrough check, determinism,
  frame times vs the 10 ms standard, optimisation.

Out of scope: multiplayer / netgame, extra WAD/mod loading,
DeHackEd.

Engine behaviour reference: https://github.com/ozkl/doomgeneric
