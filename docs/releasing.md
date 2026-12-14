# Releasing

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
