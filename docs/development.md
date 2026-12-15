# Development

Requires macOS 14 or later, Xcode's command line tools and Rust 1.99.1, the version Rune pins.
`rust-toolchain.toml` names it, and both setups below read it from there. The first build
compiles Rune and takes about six minutes; later builds take seconds.

- **Nix**: `flake.nix` has a dev shell with that toolchain (plus rust-analyzer and cargo-audit).
  With [nix-direnv](https://github.com/nix-community/nix-direnv), run `direnv allow` once and the
  shell loads on `cd`; without it, `nix develop`. The shell still compiles and links with Xcode's
  clang, so builds match CI's.
- **rustup**: installs the toolchain with clippy and rustfmt on first use.

```sh
scripts/check                  # fmt, file sizes, clippy, tests, the export path, cargo-audit
```

Run it before merging; CI runs the same script on every pull request and push to `main`.
Outside the Nix shell, `cargo-audit` is skipped when it isn't installed
(`cargo install cargo-audit`).

```sh
cargo run                      # debug build, runs from the terminal
./scripts/bundle.sh            # release build as target/Glimp.app
./scripts/install.sh           # builds, copies to /Applications/Glimp.app and opens it
```

`GLIMP_TRACE`, `GLIMP_AUTO` and `--bench` are described under [Performance](performance.md).

```sh
cargo test                                             # unit tests
cargo run -- --render-demo /tmp/demo.png               # the export path, no screen needed
cargo run -- --render-demo /tmp/demo.png --backdrop    # the same, cropped on a background
cargo run -- --window editor --scene demo --snap /tmp/editor.png   # also: select, crop, backdrop
cargo run -- --window picker-0 --scene selecting --snap /tmp/picker.png
cargo run -- --list-windows                            # settings, editor, picker-N, quick, toast
```

`--snap` renders a surface headlessly with Rune's real renderer; `--scene` picks a prepared state.
These are available in debug builds. Native glass never renders headlessly, so glass shows its
flat fallback fill. `GLIMP_ACCESS=rt,ic,rm` turns on Reduce Transparency, Increase Contrast and
Reduce Motion for a snapshot. `--settings` (debug builds) opens Settings on launch. The settings window fits its content, so a `--snap` of it at the
default size can cut off the bottom; take its height from `--tree` and pass `--size`.

The app icon has an Icon Composer source in `assets/AppIcon.icon`. `scripts/bundle.sh` compiles
it into `Assets.car` when Xcode's `actool` is installed, and always ships `AppIcon.icns` as well.

| Path | What it holds |
| --- | --- |
| `src/main.rs` | Start-up: the windows, overlays, shortcuts and menu bar item |
| `src/hub.rs` | Runs a capture from the shortcut to the thumbnail |
| `src/prefs.rs` | The preferences file |
| `src/settings.rs` | The Settings window |
| `src/platform/` | Everything that calls macOS directly, one file per thing asked of it: `screen.rs` (ScreenCaptureKit, displays, windows), `permission.rs`, `image.rs` (ImageIO), `pointer.rs`, `appearance.rs` (system colours, menu symbols), `paths.rs`; `ffi.rs` holds the C declarations they share |
| `src/capture/` | The capture `Mode`; `shot.rs`, the captured image; `file.rs`, encoding, naming and writing it; `watch.rs`, the live look at the displays while an area is picked; `scroll.rs`, joining the frames of a scrolling capture into one image |
| `src/picker/` | The area and window picker overlay: its state and gestures (`mod.rs`), `geometry.rs`, `view.rs`, and `snap.rs`, its snapping to edges |
| `src/editor/` | The editor: its state and commands (`mod.rs`), `stage.rs`, `gestures.rs`, `toolbar.rs`, `demo.rs`; `annot.rs`, the annotation model and geometry; `typeset.rs`, measuring and drawing text with CoreText; `render.rs`, full-resolution export with CoreGraphics |
| `src/surfaces/` | `tray.rs`, the menu bar item; `quick.rs`, the floating thumbnail; `toast.rs`, the confirmation toast |
| `src/ui/` | Controls; `theme.rs`, HIG colours, type and metrics; `icons.rs` |
| `src/diag/` | `trace.rs`, `GLIMP_TRACE` timing marks; `bench.rs`, `--bench` |

Dependencies point one way: `platform` and `capture` know nothing of the interface, and `ui`
knows only `platform`. The picker, editor, settings and surfaces build on those, and ask `hub`
for anything that spans more than one of them.

Rune is pre-release and pinned to one revision in `Cargo.toml`. Its `[patch.crates-io]` entries
must stay on the same revision as the `rune` dependency: change them together. Rune is built
with `default-features = false` and only the features Glimp draws with; a new use of Rune that
needs another (a different image decoder, say) has to add it there.
