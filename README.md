<p align="center">
  <img src="assets/AppIcon.png" width="128" height="128" alt="Glimp app icon">
</p>

<h1 align="center">Glimp</h1>

<p align="center">A menu bar screenshot tool for macOS, written in Rust.</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="#editor">Editor</a> ·
  <a href="#command-line">Command line</a> ·
  <a href="docs/development.md">Development</a>
</p>

Glimp captures an area, a window, a whole display or a scrolling page, and shows the result as
a floating thumbnail you can copy, save, drag into another app or annotate.

The interface is drawn on the GPU; everything else is the system's own: `NSStatusItem`,
non-activating `NSPanel` overlays, Liquid Glass toolbars, ScreenCaptureKit for capture, and
CoreGraphics and CoreText for export. Colours are AppKit's dynamic system colours, and Reduce
Transparency, Increase Contrast and Reduce Motion are honoured.

> [!NOTE]
> This is an early version. Capture has been run end to end on one non-Retina display; it has
> not been tried on a Retina display or with several displays, and Auto-Scroll has not been
> tried on a real screen.

## Features

- **Area**: drag and it is captured on release. Hold <kbd>⇧</kbd> for a square,
  <kbd>⌥</kbd> to draw from the centre, <kbd>Esc</kbd> to cancel.
- **Region**: drag, then adjust with the handles, the arrow keys and padding, and press
  <kbd>Return</kbd> or double-click inside it. Selections snap to window edges, display edges
  and lines inside apps; hold <kbd>⌘</kbd> to place freely.
- **Window**: click the window to capture. While picking an area or region, <kbd>Space</kbd>
  switches to picking a window and back.
  The window comes on a transparent background with its rounded corners clear, with or without
  its shadow, or on a gradient backdrop padded by 24, 48 or 80 pt, ready to share without the
  editor. Choose in **Settings › General › Window**.
- **Fullscreen**: the display under the pointer.
- **Scrolling**: pick a region, press **Start**, scroll, press **Done**. **Auto-Scroll**
  (<kbd>Space</kbd>) does the scrolling for you and stops where the content ends; it needs
  Accessibility access.
- **Precision**: a magnifier and a crosshair at the pointer, and a frozen screen while picking
  an area or region, so menus, hover states and moving content hold still. Each is turned on
  in **Settings › General › Precision**.
- **Hide desktop icons**: captures leave out the icons and files on the desktop and show the
  wallpaper behind them, without touching the desktop itself. Turn it on in
  **Settings › General › Desktop**.
- **Previous area**: **Capture Previous Area** captures the same part of the screen as the last
  area or region, at once.
- **Aspect ratio and fixed size**: while adjusting a region, the **Aspect ratio** menu in its
  bar locks the selection to 1:1, 4:3, 3:2 or 16:9, or to its current size; a click then places
  a selection of that size. The choice is kept for the next region.
- **Self-timer**: **Capture with Timer** counts down 3, 5 or 10 seconds, then captures the
  display under the pointer, so a menu or hover state can be set up first. Set the delay in
  **Settings › General**; <kbd>Esc</kbd> or **Cancel** stops it.
- **Text**: **Capture Text** reads the text in the area you drag, and any QR code or barcode
  in it, and copies it to the clipboard. Recognition runs on the Mac with Vision.
- **Colour**: **Pick Colour** copies the colour under the pointer as hex (`#1E90FF`) when you
  click, or the average colour of the area when you drag.
- **Measure**: drag between two points, or two edges it snaps to, to measure the distance
  across or down in points. **Copy** copies it; **Stamp** (<kbd>Return</kbd>) captures the
  part of the screen around it and opens it in the editor with the line and its length drawn
  on, still editable.
- **Thumbnail**: **Copy**, **Save**, **Annotate** or **Close**, or drag it out as a file. It
  stays until closed, or closes on its own after a time set in **Settings › General**, but
  not while the pointer is on it.
  **Restore Thumbnail** in the menu bar brings back the one closed last.
  Drag it against the screen edge to dismiss it.
- **Pin**: the pin on a thumbnail keeps the capture floating above other windows. Drag it to
  move it and pull its edges to resize it; on hover, the droplet steps its opacity (100, 75, 50,
  25 %), the lock lets clicks through to the app underneath, and <kbd>Esc</kbd> or the cross
  closes it. **Unlock Pinned Captures** and **Close Pinned Captures** are in the menu bar.
- **Capture history**: **Recent Captures** in the menu bar lists the last ten captures, by
  time. Each one can be reopened with **Annotate**, its marks still editable, or copied, saved
  or deleted; **Clear History** deletes them all. Marks made in the editor are kept when it
  closes. Set how long captures are kept (1 day, 1 week or 1 month, or **Off**) in
  **Settings › Saving › History**; history stays on the Mac, in `~/Library/Caches/Glimp`.
- **Editor**: arrow, line, rectangle, ellipse, pen, highlighter, text, counter, pixelate, blur
  and spotlight; crop and backgrounds; rotate, flip and resize; zoom; full undo and redo. It also
  opens any image file (`--open`, or **Open With** in Finder), and the image on the clipboard
  (**Open Clipboard Image** in the menu bar, or a shortcut set in **Settings › Shortcuts**).
  Rectangles and ellipses can be filled, an arrow bends into a curve by its middle handle, and
  text comes plain, as a label or on a card (**Style**). **Save Project…** keeps the capture and its marks apart in a `.glimp` file
  that reopens with everything still editable ([format](docs/project-file.md)).
  Paste another capture or add an image file to the same canvas, then move and resize it like
  any mark.
- **Redaction**: pixelate and blur can cover only the text in an area (**Style › Text Only**),
  and one action finds emails, keys, tokens and card numbers and covers them all. Text is read
  on the Mac with Vision.
- **Settings**: what happens after a capture, snapping and padding, the window shadow and
  backdrop, the save folder, the format (PNG, JPEG, HEIC, WebP or AVIF), the file name, how long
  capture history is kept and recordable global shortcuts. The file name is a prefix before the
  date and time, or a template built from `{date}`, `{time}`, `{app}` (the app in front) and
  `{counter}` (the first number not yet in the save folder).

Not built yet: screen recording, cloud upload and notarization.

## Install

Glimp needs macOS 14 or later, on Apple silicon or Intel: a release is one universal app for
both. There is no packaged release yet, so build it from source. [Development › Setup](docs/development.md#setup) covers the toolchain (a Nix dev
shell or rustup); the first build takes about six minutes.

```sh
./scripts/install.sh     # builds, copies to /Applications/Glimp.app and opens it
```

Glimp has no Dock icon. Look for the viewfinder in the menu bar; its menu has every capture,
**Restore Thumbnail**, **Recent Captures**,
**Settings…** (<kbd>⌘</kbd> <kbd>,</kbd>) and **Quit Glimp** (<kbd>⌘</kbd> <kbd>Q</kbd>).

Once a release is published it will install with Homebrew:

```sh
brew install --cask jeroenzeelmaekers/tap/glimp
```

### Permissions

> [!IMPORTANT]
> macOS asks for Screen Recording the first time you capture. Grant it in **System Settings ›
> Privacy & Security › Screen & System Audio Recording**, then quit and reopen Glimp.

Auto-Scroll also asks for Accessibility, in **System Settings › Privacy & Security ›
Accessibility**. Glimp asks for nothing else.

<details>
<summary>Capture still fails after granting the permission</summary>

Under `cargo run` the permission belongs to the terminal, not to Glimp. To confirm capture
works, run the self-test; it captures a corner of the screen and the front window, and writes
the first to the path you give it:

```sh
cargo run -- --self-test /tmp/glimp-test.png
```

If macOS still refuses, clear the stale entry and grant it again:

```sh
tccutil reset ScreenCapture io.github.jeroenzeelmaekers.glimp
```

</details>

## Shortcuts

| Action | Default |
| --- | --- |
| Capture region | <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>2</kbd> |
| Capture fullscreen | <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>3</kbd> |
| Capture area | <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>4</kbd> |
| Capture window | <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>5</kbd> |
| Capture scrolling | <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>6</kbd> |
| Capture previous area | None |
| Capture with timer | None |
| Open clipboard image | None |
| Capture text | None |
| Pick colour | None |
| Measure | None |

Change or clear them in **Settings › Shortcuts**.

> [!TIP]
> The defaults mirror macOS's own <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>3</kbd>,
> <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>4</kbd> and <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>5</kbd> with
> <kbd>⌃</kbd>. To use the <kbd>⌘</kbd> versions, turn the system ones off in **System Settings
> › Keyboard › Keyboard Shortcuts › Screenshots** first.

While picking:

| Key | Does |
| --- | --- |
| <kbd>⇧</kbd> while dragging | Square selection |
| <kbd>⌥</kbd> while dragging | Draw from the centre |
| <kbd>⌘</kbd> while dragging | Place freely, without snapping |
| <kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Nudge the selection by 1, or 10 with <kbd>⇧</kbd> |
| <kbd>Space</kbd> | Switch between area and window; in a scrolling capture, turn Auto-Scroll on or off |
| <kbd>Return</kbd> | Capture the region; in a scrolling capture, start, and a second time stop |
| <kbd>Esc</kbd> | Cancel |

## Editor

Click **Annotate** on a thumbnail to open it in the editor.

| Key | Does |
| --- | --- |
| <kbd>V</kbd> <kbd>C</kbd> | Select, crop |
| <kbd>A</kbd> <kbd>L</kbd> <kbd>R</kbd> <kbd>O</kbd> <kbd>P</kbd> <kbd>H</kbd> | Arrow, line, rectangle, ellipse, pen, highlighter |
| <kbd>T</kbd> <kbd>N</kbd> | Text, numbered counter |
| <kbd>X</kbd> <kbd>B</kbd> <kbd>S</kbd> | Pixelate, blur, spotlight |
| <kbd>⇧</kbd> while dragging | 45° lines, squares and circles; a square crop |
| <kbd>⌫</kbd> | Delete the selection |
| <kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Nudge the selection by 1, or 10 with <kbd>⇧</kbd> |
| <kbd>⌘</kbd> <kbd>D</kbd> | Duplicate the selection |
| <kbd>Return</kbd> | Apply a crop, or edit the selected text |
| <kbd>Esc</kbd> | Cancel a crop, finish typing, close a popover or deselect |
| <kbd>⌘</kbd> <kbd>Z</kbd> · <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>Z</kbd> | Undo, redo |
| <kbd>⌘</kbd> <kbd>C</kbd> | Copy the image |
| <kbd>⌘</kbd> <kbd>V</kbd> · <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>O</kbd> | Paste an image from the clipboard onto the canvas, add an image file |
| <kbd>⌘</kbd> <kbd>S</kbd> · <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>S</kbd> | Save to the save folder and close, save as |
| <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>S</kbd> · <kbd>⌘</kbd> <kbd>O</kbd> | Save as a project, open an image or project |
| <kbd>⌘</kbd> <kbd>+</kbd> · <kbd>⌘</kbd> <kbd>−</kbd> | Zoom in, zoom out |
| <kbd>⌘</kbd> <kbd>0</kbd> · <kbd>⌘</kbd> <kbd>9</kbd> | Actual size, zoom to fit |
| <kbd>⌘</kbd> <kbd>L</kbd> · <kbd>⌘</kbd> <kbd>R</kbd> | Rotate left, rotate right; flipping and resizing are under **Image** |
| <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>R</kbd> | Redact emails, keys and other sensitive text, with pixelate (or blur, while it is the tool) |
| <kbd>⌘</kbd> <kbd>W</kbd> | Close the editor |

## Command line

The app binary takes a few flags, for starting a capture, opening an image and checking capture
without the menu bar:

| Flag | Does |
| --- | --- |
| `--capture <mode>` | Start a capture: `area`, `region`, `window`, `fullscreen`, `scrolling`, `timed` or `previous` (the last area again). When Glimp is already running, the running app takes it |
| `--open <image>` | Open an image file in the editor |
| `--self-test [out.png]` | Check the Screen Recording permission, capture a corner of the screen and the front window, and write the first to `out.png` |
| `--bench [image]` | Time each step of the capture pipeline, on a real capture or on an image ([Performance](docs/performance.md)) |
| `--render-demo [out.png] [--backdrop]` | Draw the demo annotations with the export path, no screen needed |

From a source checkout, pass them after `--`, as in `cargo run -- --open shot.png`. Debug-only
flags (`--settings`, `--snap`, `--scene`) and the `GLIMP_*` environment variables are in
[Development](docs/development.md#running) and [Performance](docs/performance.md).

Other apps and scripts can start a capture with a `glimp://capture/<mode>` link, with the same
modes:

```sh
open glimp://capture/area
/Applications/Glimp.app/Contents/MacOS/glimp --capture window
```

The link works once Glimp is installed as an app (`./scripts/install.sh`), which registers the
`glimp` scheme; a link Glimp doesn't know shows an error and does nothing.

## Files

| Path | What it holds |
| --- | --- |
| `~/Desktop` | Screenshots, until you choose another folder in **Settings › Saving** |
| `~/Library/Application Support/Glimp/prefs.conf` | Preferences |
| `~/Library/Caches/Glimp` | A thumbnail's file while **Save automatically** is off, for dragging out; removed after a day |
| `~/Library/Caches/Glimp/History` | Recent captures as [`.glimp` projects](docs/project-file.md), kept as long as **Settings › Saving › History** says (a week unless changed), at most ten |

Captures stay on the Mac: Glimp has no network access and no telemetry.

## More

- [Performance](docs/performance.md): what keeps Glimp fast and small, and how to measure it.
- [Development](docs/development.md): setup, `scripts/check`, headless snapshots and the source
  layout.
- [Roadmap](docs/roadmap.md): the features still to come, in rough order.
- [Project file](docs/project-file.md): the `.glimp` format that keeps annotations editable.
- [Releasing](docs/releasing.md): building a release, the Homebrew cask, signing and notarization.
- [Security](SECURITY.md): reporting a vulnerability, and what Glimp can access.
- [AGENTS.md](AGENTS.md): the rules for changing the code, for people and coding agents alike.

## License

MIT. See [LICENSE](LICENSE).
