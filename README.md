# Glimp

A menu bar screenshot tool for macOS, written in Rust on [Rune](https://github.com/anomalyco/rune).
It captures an area, a window or a whole display, shows the result as a floating thumbnail you
can copy, save, drag into another app or annotate, and reads text out of any part of the screen.

Rune draws the interface on the GPU; the parts that have to be the system's are the system's:
the menu bar item is an `NSStatusItem`, overlays are non-activating `NSPanel`s, toolbars and
popovers sit on Liquid Glass (`NSGlassEffectView`), the area picker uses the system's Cross
pointer, capture goes through ScreenCaptureKit, and export
through CoreGraphics and CoreText.

Styling follows Apple's Human Interface Guidelines. Colours are AppKit's dynamic system colours
read at run time (label, separator, the system fills, window and under-page backgrounds), never
hard-coded, so they track the macOS release and Increase Contrast; the accent is yours from
System Settings. The editor's toolbar uses the HIG's groupings: title leading, tools centred,
edit actions and the one prominent action (Save) trailing, with every toolbar command also in
the menu bar. Settings is laid out like System Settings: the panes (General, Saving,
Shortcuts) in a sidebar on the system's own sidebar material, and grouped forms on the window
background. It reopens on the last pane.

The look follows macOS 27's Liquid Glass and the metrics its AppKit uses: 36 pt glass toolbar
capsules with concentric items, 20 pt popovers with a 13 pt inset, 16 pt window corners,
rounded-rectangle regular controls, and 28 pt hit targets. Glass sits only on controls, never on
content (the thumbnail is the capture itself, with glass controls on it), never on other glass,
and only the one primary action is tinted. Reduce Transparency, Increase Contrast and Reduce
Motion are all honoured in what Glimp draws; the system glass handles itself.

The picker needs to set its pointer while another app is frontmost. That uses Rune's
`macos-background-cursor` feature, which relies on a private WindowServer property: fine for a
directly distributed app, but App Store review may reject it.

## Status

This is an early version. What it does today:

| Feature | State |
| --- | --- |
| Capture area: drag and it's captured on release (crosshair with coordinates, Shift for square, Option from centre, Esc or right-click to cancel) | Built |
| Capture region: drag, then adjust (snapping edges, handles, nudging, padding) and press Return | Built |
| Padding: optional room captured around an area selection (none to 32 pt), in Settings and on the selection's bar | Built |
| Adjusting: a released selection waits with handles; drag edges or corners, move it, nudge with arrows, then Return, double-click or Capture | Built |
| Snapping: selections catch on window edges, display edges and lines inside apps (sidebars, toolbars, dividers); ⌘ to place freely | Built |
| Capture window (click to pick, Space switches from area) | Built |
| Capture fullscreen (the display under the pointer) | Built |
| Capture scrolling: pick a region, press Start, scroll, press Done; the frames are joined into one tall image (bars stuck to the top or bottom are kept once; scrolling back up adds rows above) | Built |
| Capture scrolling: Auto-Scroll scrolls for you and finishes where the content ends (needs Accessibility access) | Built, not yet tried on a real screen |
| Quick access thumbnail: Copy, Save, drag out as a file, Annotate | Built |
| Editor: arrow, line, rectangle, ellipse (outlined or filled), pen, highlighter, text, counter | Built |
| Editor: pixelate, blur and spotlight | Built |
| Editor: select, move, resize, restyle, duplicate, nudge and delete what is drawn | Built |
| Editor: crop, and backgrounds (gradient, padding, rounded corners, shadow) | Built |
| Editor: zoom (pinch, ⌘-scroll, ⌘+ ⌘− ⌘0 ⌘9, View menu, toolbar) and panning when zoomed | Built |
| Editor: undo/redo of everything, Copy, Save, Save As, full-resolution Retina-aware PNG | Built |
| Annotate any image file (`--open`, or Open With) | Built |
| Settings panes: after-capture behaviour; save folder, format (PNG, JPEG, HEIC, lossless WebP, AVIF) and file name prefix (or none); recordable global shortcuts | Built |
| Multiple displays | Built, one picker per display |

The interface, the editor, the export and the image pipeline are covered by tests and headless
snapshots. The capture pipeline has been run end to end by script (`GLIMP_AUTO`, under
Performance) on one non-Retina display: area, region and fullscreen captures, drags that reach
the menu bar, and window capture through the self-test. **It has not been tried on a Retina
display or with several displays**. Capturing needs the Screen Recording permission, which only you
can grant. Run the self-test below after granting it.

A scrolling capture finds how far the content moved from the pixels alone, so it works in any
app, with these limits: scroll no further at once than about nine tenths of the area's height
(the bar says when it lost its place; scrolling back picks it up), select only the part that
scrolls (a sidebar that stands still is ignored when following the scroll, but is repeated in
the image), and a stretch of blank page taller than the area can't be followed. While it runs
the keyboard stays with Glimp (Return is Done, Escape cancels), so scroll with the trackpad
or the mouse. It stops by itself at 60,000 pixels tall or 150 megapixels.

Auto-Scroll, on the capture's bar (or Space), does the scrolling: it holds the pointer in the
middle of the area and scrolls down at about half the area's height a second. The pointer is
not yours meanwhile, so it is stopped from the keyboard, as the bar says: Return ends the
capture where it is, and Space only stops the scrolling, leaving the capture running to
scroll on by hand or start again. Left alone, it finishes the capture
once nothing has moved for a second (the end of the page; a page that loads more as it goes
can end it early). Scrolling another app's
window is sending it input, which needs Accessibility access: pressing Auto-Scroll without it
opens System Settings › Privacy & Security › Accessibility (the access is the terminal's
under `cargo run`).

Not built yet, roughly in the order I would add them:

- Screen recording (video and GIF), with click and keystroke overlays
- Scrolling capture: a live preview of the joined image, sideways scrolling
- Pin a screenshot to the screen
- Editor: text styles (outline, background), arrow styles, combining images
- Area picker: magnifier
- Capture history, self-timer, hiding desktop icons, backgrounds and padding
- Cloud upload and share links
- Notarization (needs an Apple Developer ID), an Intel build, and in-app updates (Homebrew
  updates it today)

## Install

There is no packaged release yet. Until there is one, build it from source (see Build and run
below); `./scripts/install.sh` builds Glimp and puts it in `/Applications`.

Once a release is published it will install with Homebrew:

```sh
brew install --cask jeroenzeelmaekers/tap/glimp
```

Glimp needs macOS 14 (Sonoma) or later on Apple silicon. Glimp lives in the menu bar; look for
the viewfinder. Homebrew upgrades it with `brew upgrade --cask glimp`.

## Releasing

```sh
./scripts/make-icon.sh   # only when the icon's design changes: writes assets/AppIcon.icns
./scripts/release.sh     # dist/Glimp-<version>.zip and dist/glimp.rb, the Homebrew cask
```

Then attach the zip to a GitHub release tagged `v<version>` and copy `dist/glimp.rb` into the
tap repository (`jeroenzeelmaekers/homebrew-tap`, as `Casks/glimp.rb`).

A downloaded app only opens without complaint when it is signed with a Developer ID and
notarized by Apple. That needs an Apple Developer Program membership; with one, set
`GLIMP_SIGN_IDENTITY` and `GLIMP_NOTARY_PROFILE` (see `scripts/release.sh`) and the release
is signed, notarized and stapled. An unsigned release installs, but macOS refuses to open it
until it is cleared by hand:

```sh
xattr -dr com.apple.quarantine /Applications/Glimp.app
```

The official `homebrew/cask` repository only accepts notarized apps from established projects;
a personal tap has no such requirement.

## Build and run

Requires macOS 14 or later and a Rust toolchain (Rune pins 1.99). The first build compiles
Rune and takes about six minutes; later builds take seconds.

```sh
cargo run                      # debug build, runs from the terminal
./scripts/bundle.sh            # release build as target/Glimp.app
open target/Glimp.app
```

Glimp has no Dock icon. Look for the viewfinder in the menu bar.

### Installing a local build

```sh
./scripts/install.sh     # builds, copies to /Applications/Glimp.app and opens it
```

Run the copy in /Applications rather than `target/Glimp.app`: macOS then has one stable app to
list under Privacy & Security.

### Screen Recording permission

macOS asks for it the first time you capture. Grant it in System Settings › Privacy & Security ›
Screen & System Audio Recording, then start Glimp again. When you run from a terminal with
`cargo run`, the permission belongs to the terminal app.

Glimp asks for it as soon as it starts without it, which is what adds it to the list in
System Settings. If it still isn't there, click + under the list and choose Glimp, or drag
Glimp into the list (Settings › General has a "Show Glimp in Finder" button). After switching it
on, quit and reopen Glimp.

The permission is tied to the app's code signature. Local builds are signed ad hoc with a
requirement on the bundle identifier, so access carries over between rebuilds. If an old entry
gets in the way (from an earlier build), clear it and start again with:

```sh
tccutil reset ScreenCapture io.github.jeroenzeelmaekers.glimp
```

The app was called Glint before. Entries left under its identifiers
(`io.github.jeroenzeelmaekers.glint`, and `app.glint.Glint` before that) can be cleared the
same way.

### Check the capture pipeline

```sh
cargo run -- --self-test /tmp/glimp-test.png
```

This prints the permission state, captures the top-left of the main display, saves it, and
captures the front window. It uses no interface, so it is the quickest way
to confirm capture works on your machine.

## Shortcuts

| Action | Default |
| --- | --- |
| Capture area | ⌃⇧4 |
| Capture window | ⌃⇧5 |
| Capture fullscreen | ⌃⇧3 |
| Capture region | ⌃⇧2 |
| Capture scrolling | ⌃⇧6 |

Change them in Settings › Shortcuts: click a shortcut and press the new keys; Delete clears it
and Escape cancels. A shortcut another app already holds is refused, and the old one stays.
⌘⇧3, ⌘⇧4 and ⌘⇧5 belong to macOS's own screenshot tool, so the defaults mirror them with ⌃; to
use the ⌘ versions, first turn the system ones off in System Settings › Keyboard › Keyboard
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
| Click a mark, with any tool | Select it: drag its handles to reshape it, drag it to move it, restyle it from Colour and Stroke |
| Double-click text, or click it with the Text tool, or Return when it is selected | Edit what it says |
| Return, Esc | Apply or cancel a crop |
| ⌘Z, ⇧⌘Z | Undo, redo |
| ⌘C, ⌘S, ⇧⌘S | Copy, save and close, save as |
| ⌘+, ⌘−, ⌘0, ⌘9 | Zoom in, zoom out, actual size, zoom to fit (also pinch, or ⌘ with scroll) |

## Performance

What Glimp does to feel instant and stay small, and how to measure it. The numbers are from an
M2 MacBook Air driving one 1920 × 1200 display.

- **Area and region captures come out of a frame already in hand.** A one-off screenshot from
  ScreenCaptureKit costs 30 ms straight after another and about 75 ms otherwise. While the
  picker is up, Glimp watches each display (`src/capture/watch.rs`), and letting go of the selection
  copies its pixels out of the newest frame: 2 to 13 ms. Fullscreen and window captures have no
  pick to prepare during, and take the one-off screenshot.
- **The live look never shows in a capture.** While a stream runs, macOS puts its
  screen-recording indicator in the menu bar. A selection that reaches a menu bar ends the watch
  at once and is captured as a screenshot, after waiting out what is left of the indicator's
  fade (at most 450 ms). The small dot macOS leaves at the end of the menu bar for a couple of
  seconds after any capture is a window of its own, and is left out of every capture.
- **The thumbnail goes up first**, made straight from the pixels. The PNG for the clipboard and
  the file follow on a worker while it is already on screen, the file's own format (HEIC and
  AVIF take tens of milliseconds) on a second thread beside it.
- **Nothing is asked twice.** The answer to "is Screen Recording allowed" (15 to 20 ms from the
  system) is remembered once it is yes, and what can be captured (10 to 50 ms) is asked when
  the app starts, when a pick begins and after each capture, not between the shortcut and the
  screenshot. A capture checks that the kept answer still covers it and asks again only if not.
- **Pixels are copied once.** A capture is drawn straight into the buffer the editor, the
  thumbnail and the encoders share; a display capture is known to be opaque, so the passes that
  exist for transparency are skipped; the system encoders read the buffer where it is.
- **A thumbnail keeps its capture as PNG, not pixels.** The pixels stay for 20 seconds, so
  Annotate opens at once, then go: a full 5K display is 59 MB as pixels and a few as PNG, and a
  card can sit in the corner all day. The editor lets go of its capture when its window closes.
- **Freed pixels go back to the system.** macOS's allocator keeps freed blocks of megabytes
  cached and still counted against the app; the bundle's `Info.plist` turns that cache off
  (`MallocLargeCache=0`), which is the difference between about 40 MB and 90 MB after a run of
  full-display captures. A binary run straight from `target/` doesn't get it; set the variable
  yourself to see the same numbers. Screenshots are also read straight from the bytes the
  system hands over rather than drawn, since CoreGraphics keeps a copy of every image it draws.
- **Blur previews** (redrawn on every pointer move while a region is dragged) use running sums
  that walk memory in order and divide by multiplying; the result is bit-for-bit what the plain
  definition gives, and a test holds it to that.
- **Only what is used is built.** Rune's default features (video, a spell checker, more image
  decoders, a bundled font, a second GPU backend) are off; the app is 27 MB rather than 37.

At rest Glimp draws nothing and wakes for nothing: 0 % CPU, no idle wake-ups, about 27 MB.
After seven full-display captures with four thumbnails still up it settles at about 40 MB
(it was 90 MB and growing by 9 MB a capture).

| | Before | Now |
| --- | --- | --- |
| Shortcut to the capture starting | 15–22 ms | under 0.1 ms |
| Area capture: release to pixels in hand | 75–110 ms | 2–13 ms |
| Fullscreen: shortcut to thumbnail on screen | 120–175 ms | 60–90 ms |
| Blur preview, 400 × 300 pt, per pointer move | 4.5 ms | 1.0 ms |
| Export, flattening the annotations | 6.7 ms | 3.0 ms |
| App size | 37 MB | 27 MB |

To measure on your own machine:

```sh
cargo run --release -- --bench                 # each step of the pipeline, on a real capture
cargo run --release -- --bench shot.png        # the same, on an image (no permission needed)
GLIMP_TRACE=1 target/release/glimp             # one line per step, with milliseconds since launch
GLIMP_TRACE=1 GLIMP_AUTO=area,w1500,release,w1500,fullscreen target/release/glimp
```

`GLIMP_AUTO` runs steps without a hand on the mouse, for tracing: `area`, `region`, `window`,
`fullscreen` and `scrolling` start a capture, `release` and `release-all` let go of a selection (a part of
the main display, or all of it), `cancel` dismisses the picker, `confirm` is Return (which
starts a scrolling capture, and a second time ends it), `auto` turns on its Auto-Scroll, `settings` and `quit` do
what they say, and `w250` waits 250 ms. `drag:300:400:900:800:350` drags on the first
display's picker from one point to another over 350 ms, through the picker's own pointer
handling and without moving the real pointer. It captures for real: thumbnails appear, and the clipboard
is written if the preferences say so.

## Development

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

## License

MIT. See [LICENSE](LICENSE).
