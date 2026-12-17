# PC — DOOM

GamePKG port maintained by Centrexity. Package recipe: [doom/](doom/).
Package ID: `com.gamepkg.doom`. Credits, upstream attribution and licenses remain
in the package and integration directories.

This repository begins with an exact copy of the selected public source from
[GamePKG_Ports at 3ee08c444664](https://github.com/centrexity/GamePKG_Ports/tree/3ee08c4446646c2242edde7bab3368a7eb444f6b/doom).
Earlier history remains in that repository. `migration.json` records the source
revision and hashes of the imported files. The existing package layout is kept
so relative paths and game initialization are unchanged.

## Build and services

Use the GamePKG app to verify, build and launch signed packages. Maintainers can
pack `doom/` with `gamepkg pack doom --key /path/to/creator.key -o /tmp/doom.gamepkg`.
Use the established publisher key identified in `creator-identity.json` for
updates; do not generate a replacement identity for releases.

Game crates remain dependency-free (`doom/source/`). System access belongs to
the audited [GamePKG service SDK](https://github.com/centrexity/GamePKG/blob/main/docs/PORT_SERVICES.md)
(`game_main` native services). The headless development harness and test suite
live separately under `dev/` so `doom/source/` remains pure for GamePKG source
scanning and isolated native compilation. Reference upstream behavior sources
remain under `host-integration/engines/doom/` and are not linked into the port.
See [DOOM.md](DOOM.md) for controls, launch options (`--render-scale 1..4`,
`--fullscreen`, `--aspect-ratio`), SIMD optimizations, and verification results.

## Catalog and releases

The shared catalog and historical releases remain in
[GamePKG_Ports](https://github.com/centrexity/GamePKG_Ports). Existing manifest
update URLs and package versions are preserved until a separately authorized
release migration supplies real replacement assets. No release is created by
this split. Supply any required original game data yourself; ROMs, private
verification data, saves and credentials are not included in this import.
