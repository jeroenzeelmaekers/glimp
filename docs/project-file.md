# Project file

A Glimp project (`.glimp`) keeps a capture and its annotations apart, so it can be reopened in
the editor with every mark still movable, restylable and deletable. Save one with **File › Save
Project…** (<kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>S</kbd>) in the editor; open it with **File › Open…**
(<kbd>⌘</kbd> <kbd>O</kbd>), `--open`, or a double-click in Finder.

The code is `src/editor/project.rs`. Capture history (`src/history.rs`) keeps each recent
capture in the same format under `~/Library/Caches/Glimp/History`, named by the time it was
taken in milliseconds (`1765725730123.glimp`), and rewrites it with the marks when the editor
closes.

## Layout

A project is UTF-8 text, one record per line, followed by the image as a PNG:

```text
GLIMP 1
scale 2
opaque 1
crop 20 10 580 370
backdrop 2 48 10 1
item arrow a=80,320 b=240,270 color=ff3b30 width=4 filled=0 number=0 look=plain bend=190,330
item pen a=420,250 b=420,250 color=ff9500 width=4 filled=0 number=0 look=plain points=420,250;423,251.4
item text a=300,30 b=300,30 color=ffffff width=4 filled=0 number=0 look=label text=Ship this
png 183245
<183245 bytes of PNG>
```

| Line | Meaning |
| --- | --- |
| `GLIMP 1` | The magic and format version. A reader refuses any other first line. |
| `scale <s>` | Pixels per point of the image; every coordinate below is in points. |
| `opaque <0\|1>` | Whether the image has no transparency. |
| `crop <x> <y> <w> <h>` | The crop, in image points. Absent when not cropped. |
| `backdrop <preset> <padding> <radius> <shadow>` | The background: a preset index, padding and corner radius in points, `1` for a shadow. Absent when there is none. |
| `item <tool> <key>=<value>…` | One annotation, in drawing order. |
| `png <length>` | The last line: the image follows as exactly `<length>` bytes of PNG, at full resolution. |

Lines a reader doesn't know are skipped, so a later version can add records without breaking
older readers that share its version number.

### Items

`<tool>` is one of `arrow`, `line`, `rect`, `ellipse`, `pen`, `highlight`, `text`, `counter`,
`pixelate`, `blur`, `spotlight` or `image` (another picture added to the canvas). The keys are:

| Key | Value |
| --- | --- |
| `a`, `b` | `x,y` points: the ends of an arrow or line, opposite corners of a box, the top-left of text, the centre of a counter |
| `color` | `rrggbb` in hex, sRGB |
| `width` | Stroke weight in points; also sets the size of text and counters |
| `filled` | `1` for a filled rectangle or ellipse |
| `number` | A counter's number |
| `look` | Text style: `plain`, `label` or `card` |
| `bend` | `x,y` control point of a curved arrow (quadratic), when bent |
| `points` | `x,y;x,y;…` the points of a pen stroke |
| `picture` | An added image: `<scale>:<opaque 0\|1>:<base64 PNG>`, its box being `a` to `b` |
| `text` | Always last on its line, running to the end of it; `\n` is a line break and `\\` a backslash |

Pixelate and blur store only their area: the effect is recomputed from the image when the project
opens, so the original pixels under a redaction are still in the file. Export an image, not a
project, to share a redacted capture.
