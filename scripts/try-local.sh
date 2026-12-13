#!/usr/bin/env bash
# Try a local build in place of the installed Genie: quit it, bundle, run the new one.
# Quit the local build and reopen the installed Genie (or log out/in) to go back.
#
#   scripts/try-local.sh
#
# Sign with the same Developer ID as releases (GENIE_SIGN_IDENTITY) so macOS keeps the
# permissions you granted the installed app.
set -euo pipefail
cd "$(dirname "$0")/.."

scripts/bundle.sh
osascript -e 'tell application id "com.hansbala.genie" to quit' 2>/dev/null || true
# Wait for the installed copy to exit so the new one becomes the single instance.
for _ in $(seq 1 50); do pgrep -qx genie || break; sleep 0.1; done
open -n target/bundle/Genie.app
echo "running target/bundle/Genie.app — quit it from the menu bar or with \"Quit Genie\""
