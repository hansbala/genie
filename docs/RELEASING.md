# Releasing Genie

```sh
# 1. bump [workspace.package] version in Cargo.toml, commit, push
git tag v0.1.1 && git push origin v0.1.1
# 2. approve the "release" deployment: Actions › Release › Review deployments (or the email)
# 3. a few minutes later
brew upgrade --cask genie
```

The workflow (`.github/workflows/release.yml`) builds on a macOS 26 runner, signs with the
Developer ID certificate, notarizes and staples, attaches `Genie-<version>-arm64.zip` to a GitHub
release, and commits `Casks/genie.rb` to [hansbala/homebrew-tap](https://github.com/hansbala/homebrew-tap).

## Security model

| Guard | Where |
| --- | --- |
| Releases run only on pushed `v*.*.*` tags, never on pull requests | `release.yml` `on:` |
| Only repo admins can create, move or delete `v*` tags | Ruleset "Release tags" |
| Secrets live in the `release` environment, which needs a reviewer's approval and accepts only `v*` tags | Settings › Environments › release |
| The job that compiles dependencies (build scripts, proc macros) has no secrets | `release.yml` `build` job |
| The job with secrets runs no cargo, only Apple's tools and repo scripts, in a temporary keychain it deletes | `release.yml` `release` job |
| Third-party actions are pinned to commit SHAs; the default token is read-only | workflows, Settings › Actions |
| Pull request caches can't reach release builds (only `main` saves the cache) | `ci.yml` `save-if` |
| Workflows from outside contributors' PRs wait for approval | Settings › Actions › Fork PR approval |
| Each credential does one thing and can be revoked alone | below |

## One-time setup (secrets in the `release` environment)

All commands set secrets on the environment, not the repo. `gh secret set` reads the value from
stdin or prompts for it, so nothing lands in shell history.

### 1. Developer ID Application certificate

1. In Xcode › Settings › Accounts › your team › Manage Certificates, click + › **Developer ID
   Application** (needs the Account Holder role), or create one at
   developer.apple.com › Certificates with a CSR from Keychain Access.
   Use a certificate for CI only, so you can revoke it without affecting anything else.
2. In Keychain Access › My Certificates, right-click "Developer ID Application: …" › Export, save
   as `genie-ci.p12` with a long random password.
3. Store it, then delete the file:

   ```sh
   base64 -i genie-ci.p12 | gh secret set MACOS_CERT_P12 --env release --repo hansbala/genie
   gh secret set MACOS_CERT_PASSWORD --env release --repo hansbala/genie   # paste the password
   gh secret set APPLE_TEAM_ID --env release --repo hansbala/genie         # developer.apple.com › Membership
   rm -P genie-ci.p12
   ```

### 2. Notarization key (App Store Connect API)

1. App Store Connect › Users and Access › Integrations › App Store Connect API › Team Keys › +.
   Name it "genie-notary", role **Developer** (enough for notarization).
2. Download `AuthKey_<KEYID>.p8` (only possible once) and note the Key ID and Issuer ID.
3. Store it, then delete the file:

   ```sh
   gh secret set NOTARY_KEY_P8 --env release --repo hansbala/genie < AuthKey_XXXXXXXXXX.p8
   gh secret set NOTARY_KEY_ID --env release --repo hansbala/genie
   gh secret set NOTARY_ISSUER_ID --env release --repo hansbala/genie
   rm -P AuthKey_XXXXXXXXXX.p8
   ```

### 3. Tap token

1. github.com › Settings › Developer settings › Fine-grained tokens › Generate new token.
   Repository access: **Only select repositories › hansbala/homebrew-tap**. Permissions:
   **Contents: Read and write**, nothing else. Expiration: 1 year.
2. `gh secret set TAP_TOKEN --env release --repo hansbala/genie`

## If something leaks

- Certificate: revoke it at developer.apple.com › Certificates. Signed releases that are already
  notarized keep working; issue a new certificate and replace `MACOS_CERT_P12`/`MACOS_CERT_PASSWORD`.
- Notary key: revoke it in App Store Connect › Integrations and make a new one.
- Tap token: delete it in GitHub › Developer settings and make a new one.

## Testing a local build

`scripts/try-local.sh` quits the installed Genie, bundles the working tree and runs it in its
place. Set `GENIE_SIGN_IDENTITY` to your Developer ID so macOS keeps the permissions it granted
the installed app. Reopen the installed Genie when you're done.
