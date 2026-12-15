# Roadmap

What Glimp is expected to gain, in rough order. Tick an item in the change that ships it, and move
it to `README.md › Features` in the same change. Nothing here is a promise or a date.

Every item has to keep to the [privacy rules](../AGENTS.md#privacy): no network access, and no
permission beyond Screen Recording and Accessibility.

## Release readiness

- [ ] Verify capture on a Retina display and with several displays
  ([#6](https://github.com/jeroenzeelmaekers/glimp/issues/6))
- [ ] Verify Auto-Scroll on a real screen
  ([#7](https://github.com/jeroenzeelmaekers/glimp/issues/7))
- [ ] Notarization ([#8](https://github.com/jeroenzeelmaekers/glimp/issues/8))
- [ ] Intel build ([#9](https://github.com/jeroenzeelmaekers/glimp/issues/9))

## Next

- [x] **Text recognition**: select an area and copy its text to the clipboard, on-device. Reads QR
  codes too. ([#10](https://github.com/jeroenzeelmaekers/glimp/issues/10))
- [ ] **Precision picker**: a magnifier and crosshair at the pointer, and a frozen screen while
  selecting, for menus, hover states and moving content.
  ([#11](https://github.com/jeroenzeelmaekers/glimp/issues/11))
- [x] **Pin a screenshot**: keep a capture floating above other windows, with resize, opacity and a
  lock mode that lets clicks through to the app underneath.
  ([#12](https://github.com/jeroenzeelmaekers/glimp/issues/12))
- [ ] **Capture history**: reopen recent captures, with their annotations still editable. Needs a
  retention setting. ([#13](https://github.com/jeroenzeelmaekers/glimp/issues/13))
- [x] **Self-timer**: capture after a delay.
  ([#14](https://github.com/jeroenzeelmaekers/glimp/issues/14))
- [x] **Retake last selection**: capture the same region again, and lock a region to a fixed size or
  aspect ratio. ([#15](https://github.com/jeroenzeelmaekers/glimp/issues/15))

## Later

### Picker and capture

- [x] Colour picker: copy the colour under the pointer, or the average colour of an area
  ([#16](https://github.com/jeroenzeelmaekers/glimp/issues/16))
- [ ] Screen ruler: measure the distance between elements and stamp it on the image
  ([#17](https://github.com/jeroenzeelmaekers/glimp/issues/17))
- [ ] Window capture options: transparent background with a shadow toggle, or a padded backdrop
  ([#18](https://github.com/jeroenzeelmaekers/glimp/issues/18))
- [ ] Hide desktop icons during a capture
  ([#19](https://github.com/jeroenzeelmaekers/glimp/issues/19))

### Editor

- [x] Rotate, flip and resize ([#20](https://github.com/jeroenzeelmaekers/glimp/issues/20))
- [x] Filled rectangle, curved arrows and text style presets
  ([#21](https://github.com/jeroenzeelmaekers/glimp/issues/21))
- [ ] Combine several captures on one canvas
  ([#22](https://github.com/jeroenzeelmaekers/glimp/issues/22))
- [x] Redact only the text in an area, and detect emails and keys automatically
  ([#23](https://github.com/jeroenzeelmaekers/glimp/issues/23))
- [x] Editable project file: save a capture with its annotations still live
  ([#24](https://github.com/jeroenzeelmaekers/glimp/issues/24))

### Thumbnail

- [x] Restore a closed thumbnail ([#25](https://github.com/jeroenzeelmaekers/glimp/issues/25))
- [x] Swipe to dismiss ([#26](https://github.com/jeroenzeelmaekers/glimp/issues/26))
- [x] Configurable auto-close ([#27](https://github.com/jeroenzeelmaekers/glimp/issues/27))

### Saving and automation

- [x] File name template with date, app name and counter
  ([#28](https://github.com/jeroenzeelmaekers/glimp/issues/28))
- [ ] Capture from the command line (`--capture area`) and a URL scheme
  ([#29](https://github.com/jeroenzeelmaekers/glimp/issues/29))
- [x] Global shortcut to open the clipboard image in the editor
  ([#30](https://github.com/jeroenzeelmaekers/glimp/issues/30))

## Someday

- [ ] **Screen recording**: video and GIF, with clicks and keystrokes shown. A large addition; it
  waits until the screenshot side is complete.
  ([#31](https://github.com/jeroenzeelmaekers/glimp/issues/31))

## Not planned

- **Cloud upload and share links**: captures stay on the Mac.
- **Telemetry or accounts**.
