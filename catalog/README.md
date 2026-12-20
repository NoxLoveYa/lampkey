# Provider catalog

`catalog.json` lists the vendor SDKs the app can offer to install: which USB boards each one drives and where to
download it, with the SHA-256 of the archive and of the DLL inside. `catalog.json.minisig` is its minisign signature.
The app embeds a copy at build time (trusted without a signature) and refreshes a signed copy from
`https://raw.githubusercontent.com/NoxLoveYa/led-setter/main/catalog/catalog.json` (code: `crates/catalog`, design:
`docs/ARCHITECTURE.md`, "Provider catalog").

## Editing the catalog

1. Edit `catalog.json`. Keep `"schema": 1`. Every `url` is `https://`; every artifact needs `size`, `sha256` (archive) and
   `entry_sha256` (the one file that is unpacked).
2. Open a PR. After it merges to `main`, the `catalog` workflow downloads every artifact, runs it through the app's own
   install checks, bumps `serial`, signs and commits `catalog.json.minisig`. Nobody signs by hand.
3. To sign locally with the dev key (only while the key below is a development key):
   `cargo xtask catalog-sign --bump --check-artifacts --key-file <catalog.key>`. Check a committed pair:
   `cargo xtask catalog-verify`.

A catalog with a `serial` below the one an install has seen is rejected, so `serial` only goes up (`--bump` does this).

## The signing key

**The key now in `crates/catalog/src/signature.rs` is a development key.** Its secret half is unencrypted at
`%LOCALAPPDATA%\Temp\opencode\led-setter-dev-key` on the dev machine, and nowhere else. It must never sign a published
catalog, and releases must not ship with it: replace it as below before the first public build. The line to change
carries `TODO(owner): replace with the production key`; the `release` workflow fails while that marker is in the file.

### Key ceremony (owner, once)

1. On a trusted machine: `$env:CATALOG_SIGNING_PASSWORD = '<a long passphrase>'; cargo xtask catalog-keygen <empty dir>`.
   It writes `catalog.key` (encrypted secret) and `catalog.pub`, and prints `PUBLIC_KEY = RW...`.
2. Store `catalog.key` and the passphrase in a password manager. That is the offline backup; keep no other copy.
3. Put the printed public key into `PUBLIC_KEY` in `crates/catalog/src/signature.rs`, then sign the catalog with it:
   `cargo xtask catalog-sign --bump --key-file <dir>\catalog.key`, and commit both files and the key change in one PR.
4. Give the workflow the secret. Create the `catalog-signing` environment (Settings > Environments) with the owner as
   required reviewer, then:

   ```powershell
   gh secret set CATALOG_SIGNING_KEY --env catalog-signing --repo NoxLoveYa/led-setter < <dir>\catalog.key
   gh secret set CATALOG_SIGNING_PASSWORD --env catalog-signing --repo NoxLoveYa/led-setter
   ```

   (the second prompts for the passphrase). Delete the files in `<dir>` afterwards.

### Rotation

Clients only trust the key compiled into the app, so a new key needs an app release first:

1. Generate the new key as above. Ship an app release whose `PUBLIC_KEY` is the new one.
2. Wait until old builds are unlikely to matter (they keep working, but only with a catalog signed by the old key; they
   reject the new one, log it and fall back to their cached or embedded copy, so an install still goes ahead with the
   list they trust).
3. Switch the `catalog-signing` secrets to the new key and sign the next catalog with it.

Until step 3, keep signing with the old key. Never sign with a key no shipped build trusts: every client would reject
the catalog.

## The workflow

`.github/workflows/catalog.yml` runs on a push to `main` that changes `catalog/catalog.json`, and on manual dispatch. It
uses the `catalog-signing` environment, so a run waits for the owner's approval. It never runs for pull requests.
