# Releasing

Pushing a version tag publishes a release. Tag a commit on `main` whose CI run is green, after
setting the new version in `Cargo.toml`:

```sh
cargo build                          # writes the version into Cargo.lock
git commit -am "chore: release 0.2.0"
git tag v0.2.0
git push origin main v0.2.0
```

The [release workflow](../.github/workflows/release.yml) checks that the tag matches the version
in `Cargo.toml`, runs the tests, builds `Glimp.app` with `scripts/release.sh` as a universal app
for Apple silicon and Intel, and creates the
GitHub release with `Glimp-<version>.zip` and the Homebrew cask `glimp.rb` attached. A failed
run can be re-run from the Actions tab; it replaces the files of a release that already exists.

## Secrets

Every secret is optional. Set them with `gh secret set <NAME>`.

| Secret | Without it |
| --- | --- |
| `TAP_TOKEN`: a fine-grained token with Contents read and write on `jeroenzeelmaekers/homebrew-tap` | The cask is not pushed to the tap: copy `glimp.rb` from the release to `Casks/glimp.rb` there by hand |
| `MACOS_CERTIFICATE`, `MACOS_CERTIFICATE_PASSWORD`: a Developer ID Application certificate exported as `.p12`, base64 encoded (`base64 -i cert.p12 \| gh secret set MACOS_CERTIFICATE`), and its password | The app is signed ad hoc |
| `NOTARY_KEY`, `NOTARY_KEY_ID`, `NOTARY_ISSUER_ID`: an App Store Connect API key (the contents of the `.p8` file), its key ID and issuer ID | The app is not notarized |

## Signing and notarization

A downloaded app only opens without complaint when it is signed with a Developer ID and
notarized by Apple. That needs an Apple Developer Program membership. An unsigned release
installs, but macOS refuses to open it until it is cleared by hand; the workflow says so in the
release notes.

> [!WARNING]
> Until releases are notarized, clear the quarantine flag after installing:

```sh
xattr -dr com.apple.quarantine /Applications/Glimp.app
```

The official `homebrew/cask` repository only accepts notarized apps from established projects;
a personal tap has no such requirement.

## Building a release locally

```sh
./scripts/make-icon.sh   # only when the icon's design changes: writes assets/AppIcon.icns
./scripts/release.sh     # dist/Glimp-<version>.zip and dist/glimp.rb, the Homebrew cask
```

`scripts/release.sh` runs `scripts/bundle.sh --universal`, which builds for
`aarch64-apple-darwin` and `x86_64-apple-darwin` and joins the two with `lipo`; it stops if the
app lacks either. Both targets are named in `rust-toolchain.toml`, so the Nix shell and rustup
already have them. The first universal build compiles Rune twice, once for each architecture.

To sign and notarize a local build, set `GLIMP_SIGN_IDENTITY` and `GLIMP_NOTARY_PROFILE` (see
`scripts/release.sh`).
