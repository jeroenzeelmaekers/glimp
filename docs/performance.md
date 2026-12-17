# Performance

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
  That is the Apple silicon build; a release also carries the Intel binary beside it, which
  makes the download about 57 MB, but only the slice for the Mac's own processor is loaded.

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

`GLIMP_AUTO` runs steps without a hand on the mouse, for tracing. It only runs with
`GLIMP_TRACE` set.

> [!CAUTION]
> `GLIMP_AUTO` captures for real: thumbnails appear, and the clipboard is written if the
> preferences say so.

| Step | Does |
| --- | --- |
| `area`, `region`, `window`, `fullscreen`, `scrolling`, `previous`, `timed`, `colour`, `ruler`, `text` | Start a capture |
| `release`, `release-all` | Let go of a selection: a part of the main display, or all of it |
| `cancel` | Dismiss the picker |
| `confirm` | Return: starts a scrolling capture, and a second time ends it |
| `auto` | Turn on the scrolling capture's Auto-Scroll |
| `settings`, `quit` | Open Settings, quit |
| `w250` | Wait 250 ms |
| `drag:300:400:900:800:350` | Drag on the first display's picker from (300, 400) to (900, 800) over 350 ms, through the picker's own pointer handling, without moving the real pointer |
