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
from source. [Development › Setup](docs/development.md#setup) covers the toolchain (a Nix dev
shell or rustup); the first build takes about six minutes:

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

## More

- [Performance](docs/performance.md): what keeps Glimp fast and small, and how to measure it.
- [Development](docs/development.md): setup, `scripts/check`, headless snapshots and the source
  layout.
- [Releasing](docs/releasing.md): building a release, the Homebrew cask, signing and notarization.
- [Security](SECURITY.md): reporting a vulnerability, and what Glimp can access.
- [AGENTS.md](AGENTS.md): the rules for changing the code, for people and coding agents alike.

## License

MIT. See [LICENSE](LICENSE).
