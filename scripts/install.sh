#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
./scripts/bundle.sh
osascript -e 'tell application id "io.github.jeroenzeelmaekers.glimp" to quit' >/dev/null 2>&1 || true
rm -rf /Applications/Glimp.app
ditto target/Glimp.app /Applications/Glimp.app
echo "Installed /Applications/Glimp.app"
open /Applications/Glimp.app
