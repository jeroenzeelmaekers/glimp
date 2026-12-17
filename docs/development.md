# Development

Setting up, checking a change, running and snapshotting the app, and how the source is laid
out.

## Setup

Glimp needs macOS 14 or later, Xcode's command line tools and Rust 1.99.1, the version Rune
pins. `rust-toolchain.toml` names it, and both ways of getting it read it from there:

- **Nix**: `flake.nix` has a dev shell with that toolchain, rust-analyzer and cargo-audit. With
  [nix-direnv](https://github.com/nix-community/nix-direnv), run `direnv allow` once and the
  shell loads whenever you `cd` in; without it, run `nix develop`. The shell still compiles and
  links with Xcode's clang, so what it builds matches CI and runs on Macs without Nix.
- **rustup**: installs the toolchain with clippy and rustfmt the first time cargo runs here.

The first build compiles Rune and takes about six minutes; later builds take seconds.

## Checks

```sh
scripts/check                  # fmt, size, clippy, test (with the export path), audit, diff
scripts/check clippy test      # only the steps named
```

Run it before merging. Outside the Nix shell, the audit is skipped when `cargo-audit` isn't
installed (`cargo install cargo-audit`). Formatting follows `rustfmt.toml`, and
`scripts/file-size.sh` warns when a Rust file passes 800 non-test lines and fails it past 1,500.

CI runs the same steps on every pull request and push to `main`, skipping changes that only
touch docs. They run as three parallel jobs: fmt, size and audit on Linux, with clippy and the
tests each on macOS. CI sets `GLIMP_CHECK_PROFILE=ci`, which builds with `[profile.ci]` from
`Cargo.toml`: no optimization and no debug info, so a cold build is quicker. The tests take
seconds either way.

A second workflow, `pr.yml`, runs on every pull request, docs included. It checks the title with
`scripts/commit-title` and adds the label for its type: `feat` → enhancement, `fix` → bug,
`perf` → performance, `docs` → documentation, anything else → maintenance. A pull request from a
fork gets a read-only token, so its title is checked but its label is added by hand. The same script
backs the Claude Code hook in `.claude/settings.json`, which refuses a commit or `gh pr create`
whose title doesn't pass.

Another Claude Code hook, `.claude/hooks/strip_comments.py`, runs after every edit Claude makes
and deletes the whole-line comments among the lines it added, in Rust, shell, Python, TOML, YAML
(including `run:` blocks) and Nix. It reads strings and heredocs, so a `//` or `#` inside one is
kept, leaves comments at the end of a code line alone, and changes nothing in a file it can't
read with confidence. Comments that were already there, like those in `Cargo.toml`, stay.

## Running

```sh
cargo run                      # debug build, runs from the terminal
cargo run -- --settings        # the same, opening Settings on launch (debug builds only)
./scripts/bundle.sh            # release build as target/Glimp.app
./scripts/bundle.sh --universal  # the same for Apple silicon and Intel in one app, as releases are
./scripts/install.sh           # builds, copies to /Applications/Glimp.app and opens it
```

> [!NOTE]
> Under `cargo run` the Screen Recording permission belongs to the terminal, not to Glimp.

`GLIMP_TRACE`, `GLIMP_AUTO` and `--bench` are described under [Performance](performance.md).

## Headless snapshots

```sh
cargo run -- --render-demo /tmp/demo.png               # the export path, no screen needed
cargo run -- --render-demo /tmp/demo.png --backdrop    # the same, cropped on a background
cargo run -- --window editor --scene demo --snap /tmp/editor.png   # also: select, crop, backdrop, image
cargo run -- --window picker-0 --scene selecting --snap /tmp/picker.png
cargo run -- --list-windows                            # settings, editor, picker-N, quick, toast
```

`--snap` renders a surface with Rune's real renderer and `--scene` picks a prepared state; both
are in debug builds only.

> [!IMPORTANT]
> Take a snapshot before and after any change to the interface.

- Native glass never renders headlessly, so glass shows its flat fallback fill.
- `GLIMP_ACCESS=rt,ic,rm` turns on Reduce Transparency, Increase Contrast and Reduce Motion.
- The settings window fits its content, so a snapshot at the default size can cut off the
  bottom: take its height from `--tree` and pass `--size`.

## App icon

The icon's source is the Icon Composer file `assets/AppIcon.icon`. `scripts/bundle.sh` compiles
it into `Assets.car` when Xcode's `actool` is installed, and always ships `AppIcon.icns` as well.
`scripts/make-icon.sh` draws every icon file in `assets/` from `examples/make-icon.rs`; run it
when the design changes.

## Source layout

| Path | What it holds |
| --- | --- |
| `src/main.rs` | Start-up: the windows, overlays, shortcuts and menu bar item |
| `src/hub.rs` | Runs a capture from the shortcut to the thumbnail; `hub/window.rs`, a window capture's shadow and backdrop |
| `src/automation.rs` | `--capture` and `glimp://capture/<mode>` links |
| `src/prefs.rs` | The preferences file |
| `src/settings.rs` | The Settings window; `settings/window.rs`, its Window section; `settings/retention.rs`, its History section |
| `src/history.rs` | Recent captures: kept as `.glimp` projects in `~/Library/Caches/Glimp/History`, pruned to the retention set in Settings, and reopened, copied, saved or deleted from the menu bar |
| `src/platform/` | Everything that calls macOS directly, one file per thing asked of it: `screen.rs` (ScreenCaptureKit, displays, windows), `permission.rs`, `image.rs` (ImageIO), `pointer.rs`, `appearance.rs` (system colours, menu symbols), `apps.rs` (the app in front, for file names), `desktop.rs` (Finder's desktop icons, left out of captures), `launch.rs` (a running Glimp, opening a link), `paths.rs`, `text.rs` (Vision, reading text and QR codes or barcodes on-device); `ffi.rs` holds the C declarations they share |
| `src/capture/` | The capture `Mode`; `shot.rs`, the captured image; `file.rs`, encoding, naming and writing it; `watch.rs`, the live look at the displays while an area is picked; `scroll.rs`, joining the frames of a scrolling capture into one image; `colour.rs`, the average colour of a capture as hex |
| `src/picker/` | The area and window picker overlay: its state and gestures (`mod.rs`), `geometry.rs`, `view.rs`, `snap.rs`, its snapping to edges, `precision.rs`, the magnifier, crosshair and frozen screen, and `ruler.rs`, the screen ruler |
| `src/editor/` | The editor: its state and commands (`mod.rs`), `stage.rs`, `gestures.rs`, `toolbar.rs`, `demo.rs`; `annot.rs`, the annotation model and geometry; `transform.rs`, rotating, flipping and resizing; `combine.rs`, adding other images to the canvas; `project.rs`, the `.glimp` project file ([format](project-file.md)); `redact.rs`, finding text and sensitive strings to cover; `typeset.rs`, measuring and drawing text with CoreText; `render.rs`, full-resolution export with CoreGraphics |
| `src/surfaces/` | `tray.rs`, the menu bar item; `quick.rs`, the floating thumbnail; `pin.rs`, a capture pinned above other windows; `toast.rs`, the confirmation toast |
| `src/ui/` | Controls; `theme.rs`, HIG colours, type and metrics; `icons.rs` |
| `src/diag/` | `trace.rs`, `GLIMP_TRACE` timing marks; `bench.rs`, `--bench` |

Dependencies point one way: `platform` and `capture` know nothing of the interface, and `ui`
knows only `platform`. The picker, editor, settings and surfaces build on those, and ask `hub`
for anything that spans more than one of them. `history` sits beside `hub`: it reads prefs
through `hub` and opens the editor, and the menu bar, thumbnail and settings call it directly.

## Rune

Rune is pre-release and pinned to one revision in `Cargo.toml`. The `rune` and `rune-headless`
dependencies and the `[patch.crates-io]` entries must all stay on that revision: change them
together. Rune is built with `default-features = false` and only the features Glimp draws with;
a new use of Rune that needs another (a different image decoder, say) has to add it there.
