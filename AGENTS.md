# Glimp Contributor Guide

The engineering contract for Glimp. `README.md` describes what users see; `docs/` holds the detail this file points to.

## Verification

- Run `scripts/check` before merging and say so in the PR; CI runs its steps as parallel jobs. Name steps to run a
  slice (`scripts/check clippy test`); add a new check as a step there, never only in `ci.yml`.
- The toolchain is pinned once, in `rust-toolchain.toml`; the `flake.nix` dev shell (loaded by direnv) and rustup both
  read it. Run cargo inside that shell (`nix develop -c …` when direnv hasn't loaded it), not with a global cargo.
- The dev shell links with Xcode's `/usr/bin/clang`, not Nix's clang: a binary linked against `/nix/store` won't run
  on other Macs. Keep `otool -L target/debug/glimp` free of `/nix/store` paths.
- Snapshot interface changes before and after ([docs/development.md › Headless
  snapshots](docs/development.md#headless-snapshots)).
- Code shape: when a Rust file nears 800 non-test lines, split a module out (`scripts/file-size.sh` fails it at 1,500).
- Write code, scripts, workflows and config comment-free: carry the reason in names, tests or `docs/`. The Claude
  hook `.claude/hooks/strip_comments.py` removes whole-line comments Claude adds.

## Architecture

- Keep to the one-way module dependencies in [docs/development.md › Source layout](docs/development.md#source-layout);
  read it before adding a module or an import across modules.
- macOS calls live in `src/platform/`, one file per thing asked of the system; shared C declarations go in `ffi.rs`.
  Keep `unsafe` inside those wrappers, behind safe functions.
- AppKit, Rune windows, the status item and the pasteboard stay on the main thread. Slow work (export, encoding,
  saving prefs) runs on a spawned thread and posts back through `hub.root.update` or `hub::toast_*`.
- Before touching the Rune dependency or its features, read [docs/development.md › Rune](docs/development.md#rune).
- Performance budget (binary size, start-up, memory) is in [docs/performance.md](docs/performance.md); measure with
  `--bench` when a change could affect it.

## Privacy

- Captures stay on the machine: Glimp has no network access and no telemetry. Images are written only to the user's
  save folder, the clipboard, a drag destination, or `~/Library/Caches/Glimp`.
- The only permissions are Screen Recording, and Accessibility for Auto-Scroll. Glimp uses public APIs only.

## Commits and pull requests

- Commit subjects and PR titles are Conventional Commits: `type(scope): summary`, at most 72 characters, lower
  case, imperative, no full stop. The scope is the module the change is in (`editor`, `picker`, `platform`, …), or
  none when it spans several. `scripts/commit-title` is the rule; the Claude hook and `.github/workflows/pr.yml` run it.
- `main` is protected and squash-merged, so the PR title becomes the commit on `main`. Branch as `type/short-topic`.
- Write the body from `.github/pull_request_template.md` and tick only what was done. The type label is applied by
  `pr.yml`; add `accessibility` yourself when it applies.

## Docs and releases

- Update `README.md` and `docs/` in the same change when shortcuts, settings, CLI flags, env vars, file paths or
  permissions change. Check every command and label against the source.
- Releases are cut by pushing a `v*` tag matching `Cargo.toml`; see [docs/releasing.md](docs/releasing.md).
