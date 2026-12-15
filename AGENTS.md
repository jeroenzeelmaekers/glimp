# Glimp Contributor Guide

The engineering contract for Glimp. `README.md` describes what users see; `docs/` holds the detail this file points to.

## Verification

- Run `scripts/check` before merging and say so in the PR; CI runs the same script on every PR and push to `main`.
- The toolchain is pinned once, in `rust-toolchain.toml`; the `flake.nix` dev shell (loaded by direnv) and rustup both
  read it. Run cargo inside that shell (`nix develop -c …` when direnv hasn't loaded it), not with a global cargo.
- The dev shell links with Xcode's `/usr/bin/clang`, not Nix's clang: a binary linked against `/nix/store` won't run
  on other Macs. Keep `otool -L target/debug/glimp` free of `/nix/store` paths.
- Check interface changes with headless snapshots (`--window … --scene … --snap`, see
  [docs/development.md](docs/development.md)) before and after, and the export path with `--render-demo`.
- Code shape: Rust files stay under 800 non-test lines (1,500 hard cap, 1,000 for test files; `scripts/file-size.sh`).

## Architecture

- Layout and dependency direction are in [docs/development.md](docs/development.md): `platform` and `capture` know
  nothing of the interface, `ui` knows only `platform`, and anything spanning several surfaces goes through `hub`.
- macOS calls live in `src/platform/`, one file per thing asked of the system; shared C declarations go in `ffi.rs`.
  Keep `unsafe` inside those wrappers, behind safe functions.
- AppKit, Rune windows, the status item and the pasteboard stay on the main thread. Slow work (export, encoding,
  saving prefs) runs on a spawned thread and posts back through `hub.root.update` or `hub::toast_*`.
- Rune is pinned to one revision: its `rune`, `rune-headless` and `[patch.crates-io]` entries in `Cargo.toml` move
  together. Rune is built with only the features Glimp uses; a new feature is added there deliberately.
- Performance budget (binary size, start-up, memory) is in [docs/performance.md](docs/performance.md); measure with
  `--bench` when a change could affect it.

## Privacy

- Captures stay on the machine: Glimp has no network access and no telemetry. Images are written only to the user's
  save folder, the clipboard, a drag destination, or `~/Library/Caches/Glimp`.
- The only permissions are Screen Recording, and Accessibility for Auto-Scroll. Glimp uses public APIs only.

## Docs and releases

- Update `README.md` and `docs/` in the same change when shortcuts, settings, CLI flags, env vars, file paths or
  permissions change. Check every command and label against the source.
- Releases are cut by pushing a `v*` tag matching `Cargo.toml`; see [docs/releasing.md](docs/releasing.md).
