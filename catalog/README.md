# Provider catalog

`catalog.json` lists the vendor SDKs the app can offer to install: which USB boards each one drives and where to
download it, with the SHA-256 of the archive and of the DLL inside. `catalog.json.minisig` is its minisign signature.
The app embeds a copy at build time (trusted without a signature) and refreshes a signed copy from
`https://raw.githubusercontent.com/NoxLoveYa/lampkey/main/catalog/catalog.json` (code: `crates/catalog`, design:
`docs/ARCHITECTURE.md`, "Provider catalog").

## Editing the catalog

1. Edit `catalog.json`. Keep `"schema": 1`. Every `url` is `https://`; every artifact needs `size`, `sha256` (archive) and
   `entry_sha256` (the one file that is unpacked).
2. Open a PR. Its tests pass without a signature. After it merges to `main`, the `catalog` workflow downloads every
   artifact, runs it through the app's own install checks, bumps `serial`, signs and commits `catalog.json.minisig`.
   Nobody signs by hand.
3. Check a committed pair: `cargo xtask catalog-verify`.

A catalog with a `serial` below the one an install has seen is rejected, so `serial` only goes up (`--bump` does this).

### Until it is signed

From the merge until the owner has approved the signing, `main` holds a catalog that its `.minisig` does not sign:

- Apps in use refuse what they fetch and keep their cached or built-in list.
- A build of `main` embeds the new list, which needs no signature. A cached list with the same `serial` still wins over
  it: set `LAMPKEY_SDK_DIR` to an empty folder to try the new one.
- `ci` passes and warns. `release` fails before it builds: no release until the catalog is signed.

The commit that signs carries `[skip ci]`, and GitHub starts nothing for a tag on such a commit. To release right after
it, push the tag, then start `release` by hand on the tag (Actions, "Run workflow"), or tag a later commit.

## The signing key

The public half is `PUBLIC_KEY` in `crates/catalog/src/signature.rs`: the owner's production key since v1.0.0. The secret half is
encrypted, in the owner's backup and in the `catalog-signing` environment on GitHub, and nowhere in the repo. The `release`
workflow fails if a `TODO(owner)` marker for a development key ever comes back to that file.

### Key ceremony (owner; done on 2026-12-23, again for a rotation)

1. On a trusted machine: `$env:CATALOG_SIGNING_PASSWORD = '<a long passphrase>'; cargo xtask catalog-keygen <empty dir>`.
   It writes `catalog.key` (encrypted secret) and `catalog.pub`, and prints `PUBLIC_KEY = RW...`.
2. Store `catalog.key` and the passphrase in a password manager. That is the offline backup; keep no other copy.
3. Put the printed public key into `PUBLIC_KEY` in `crates/catalog/src/signature.rs`, then sign the catalog with it:
   `cargo xtask catalog-sign --bump --key-file <dir>\catalog.key`, and commit both files and the key change in one PR.
4. Give the workflow the secret. Create the `catalog-signing` environment (Settings > Environments) with the owner as
   required reviewer, then:

   ```powershell
   gh secret set CATALOG_SIGNING_KEY --env catalog-signing --repo NoxLoveYa/lampkey < <dir>\catalog.key
   gh secret set CATALOG_SIGNING_PASSWORD --env catalog-signing --repo NoxLoveYa/lampkey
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
