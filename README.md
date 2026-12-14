<p align="center">
  <img src="assets/AppIcon.png" width="128" height="128" alt="Glimp app icon">
</p>

<h1 align="center">Glimp</h1>

<p align="center">A menu bar screenshot tool for macOS, written in Rust on <a href="https://github.com/anomalyco/rune">Rune</a>.</p>

Glimp captures an area, a window, a whole display or a scrolling page, and shows the result as
a floating thumbnail you can copy, save, drag into another app or annotate.

Rune draws the interface on the GPU; everything else is the system's own: `NSStatusItem`,
non-activating `NSPanel` overlays, Liquid Glass toolbars, ScreenCaptureKit for capture, and
CoreGraphics and CoreText for export. Colours are AppKit's dynamic system colours, and Reduce
Transparency, Increase Contrast and Reduce Motion are honoured.

## Features

- **Area**: drag and it is captured on release. Shift for a square, Option from the centre,
  Esc to cancel.
- **Region**: drag, then adjust with handles, arrow keys and padding, and press Return.
  Selections snap to window edges, display edges and lines inside apps (⌘ to place freely).
- **Window** and **fullscreen** (the display under the pointer).
- **Scrolling**: pick a region, press Start, scroll, press Done. Auto-Scroll does the
  scrolling for you and stops where the content ends (needs Accessibility access).
- **Thumbnail**: Copy, Save, drag out as a file, or Annotate.
- **Editor**: arrow, line, rectangle, ellipse, pen, highlighter, text, counter, pixelate, blur
  and spotlight; crop and backgrounds; zoom; full undo and redo. It also opens any image file
  (`--open`, or Open With).
- **Settings**: after-capture behaviour, save folder, format (PNG, JPEG, HEIC, WebP, AVIF),
  file name prefix and recordable global shortcuts.

This is an early version. Capture has been run end to end on one non-Retina display; it has
not been tried on a Retina display or with several displays, and Auto-Scroll has not been tried
on a real screen.

Not built yet: screen recording, pinning a screenshot, a magnifier in the picker, capture
history, cloud upload, notarization and an Intel build.

## Install

Glimp needs macOS 14 or later on Apple silicon. There is no packaged release yet, so build it
from source (Rust 1.99; the first build takes about six minutes):

```sh
./scripts/install.sh     # builds, copies to /Applications/Glimp.app and opens it
```

Glimp has no Dock icon. Look for the viewfinder in the menu bar.

Once a release is published it will install with Homebrew:

```sh
brew install --cask jeroenzeelmaekers/tap/glimp
```

### Screen Recording permission

macOS asks the first time you capture. Grant it in System Settings › Privacy & Security ›
Screen & System Audio Recording, then quit and reopen Glimp. Under `cargo run` the permission
belongs to the terminal. To confirm capture works, or to clear a stale entry:

```sh
cargo run -- --self-test /tmp/glimp-test.png
tccutil reset ScreenCapture io.github.jeroenzeelmaekers.glimp
```

## Shortcuts

| Action | Default |
| --- | --- |
| Capture region | ⌃⇧2 |
| Capture fullscreen | ⌃⇧3 |
| Capture area | ⌃⇧4 |
| Capture window | ⌃⇧5 |
| Capture scrolling | ⌃⇧6 |

Change them in Settings › Shortcuts. The defaults mirror macOS's own ⌘⇧3, ⌘⇧4 and ⌘⇧5 with ⌃;
to use the ⌘ versions, turn the system ones off in System Settings › Keyboard › Keyboard
Shortcuts › Screenshots.

In the editor:

| Key | Does |
| --- | --- |
| `V` `C` | Select, crop |
| `A` `L` `R` `O` `P` `H` | Arrow, line, rectangle, ellipse, pen, highlighter |
| `T` `N` | Text, numbered counter |
| `X` `B` `S` | Pixelate, blur, spotlight |
| Shift while dragging | 45° lines, squares and circles |
| ⌫, arrows, ⌘D | Delete, nudge (Shift for 10), duplicate the selection |
| Return, Esc | Apply or cancel a crop |
| ⌘Z, ⇧⌘Z | Undo, redo |
| ⌘C, ⌘S, ⇧⌘S | Copy, save and close, save as |
| ⌘+, ⌘−, ⌘0, ⌘9 | Zoom in, zoom out, actual size, zoom to fit |

## Performance

Measured on an M2 MacBook Air driving one 1920 × 1200 display. At rest Glimp uses 0 % CPU and
about 27 MB.

| | Time |
| --- | --- |
| Shortcut to the capture starting | under 0.1 ms |
| Area capture: release to pixels in hand | 2–13 ms |
| Fullscreen: shortcut to thumbnail on screen | 60–90 ms |
| Export, flattening the annotations | 3.0 ms |

```sh
cargo run --release -- --bench             # each step of the pipeline, on a real capture
cargo run --release -- --bench shot.png    # the same, on an image (no permission needed)
GLIMP_TRACE=1 target/release/glimp         # one line per step, with milliseconds since launch
```

## Development

```sh
cargo run                                  # debug build, runs from the terminal
cargo test                                 # unit tests
./scripts/bundle.sh                        # release build as target/Glimp.app
cargo run -- --list-windows                # settings, editor, picker-N, quick, toast
cargo run -- --window editor --scene demo --snap /tmp/editor.png   # headless snapshot
```

| Path | What it holds |
| --- | --- |
| `src/main.rs` | Start-up: the windows, overlays, shortcuts and menu bar item |
| `src/hub.rs` | Runs a capture from the shortcut to the thumbnail |
| `src/platform/` | Everything that calls macOS directly |
| `src/capture/` | Capture modes, the captured image, encoding, the live watch and scroll joining |
| `src/picker/` | The area and window picker overlay, and its snapping |
| `src/editor/` | The editor, its annotation model, text and full-resolution export |
| `src/surfaces/` | The menu bar item, the floating thumbnail and the toast |
| `src/ui/` | Controls, theme and icons |
| `src/diag/` | `GLIMP_TRACE` timing marks and `--bench` |

`platform` and `capture` know nothing of the interface, and `ui` knows only `platform`. Rune is
pre-release and pinned to one revision in `Cargo.toml`; its `[patch.crates-io]` entries must
stay on the same revision.

## Releasing

```sh
./scripts/make-icon.sh   # only when the icon's design changes: writes assets/AppIcon.icns
./scripts/release.sh     # dist/Glimp-<version>.zip and dist/glimp.rb, the Homebrew cask
```

Attach the zip to a GitHub release tagged `v<version>` and copy `dist/glimp.rb` into
`jeroenzeelmaekers/homebrew-tap` as `Casks/glimp.rb`. Set `GLIMP_SIGN_IDENTITY` and
`GLIMP_NOTARY_PROFILE` to sign and notarize. An unsigned release needs clearing by hand:

```sh
xattr -dr com.apple.quarantine /Applications/Glimp.app
```

## License

MIT. See [LICENSE](LICENSE).
