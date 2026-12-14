#!/usr/bin/env bash
# Check a Developer ID .p12 the way the release workflow imports it, then (if you confirm)
# store it and its password in the GitHub `release` environment.
#
#   scripts/set-signing-secrets.sh ~/Desktop/genie-ci.p12
#
# The password is read without echo, never printed, and sent to GitHub without a trailing newline.
set -euo pipefail

p12=${1:?usage: scripts/set-signing-secrets.sh path/to/genie-ci.p12}
repo=hansbala/genie

read -rsp "p12 password: " password
echo

keychain="$(mktemp -d)/genie-check.keychain-db"
security create-keychain -p check "$keychain"
trap 'security delete-keychain "$keychain" 2>/dev/null || true' EXIT

if ! security import "$p12" -k "$keychain" -P "$password" -T /usr/bin/codesign > /dev/null; then
  echo "❌ The password doesn't open $p12 (or the file is damaged)."
  exit 1
fi
if ! security find-identity -p codesigning "$keychain" | grep -q "Developer ID Application"; then
  echo "❌ $p12 has no Developer ID Application certificate with its private key."
  exit 1
fi
echo "✅ Password and certificate check out."

read -rp "Upload both to the '$repo' release environment? [y/N] " answer
[[ $answer == [yY] ]] || { echo "Not uploaded."; exit 0; }

base64 -i "$p12" | gh secret set MACOS_CERT_P12 --env release --repo "$repo"
printf '%s' "$password" | gh secret set MACOS_CERT_PASSWORD --env release --repo "$repo"
echo "✅ Uploaded MACOS_CERT_P12 and MACOS_CERT_PASSWORD."
