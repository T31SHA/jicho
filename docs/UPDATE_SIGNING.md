# Signing Windows and Linux updates

Automatic updates on Windows check two things before they run an installer: the SHA-256 GitHub publishes for that file, and a [minisign](https://jedisct1.github.io/minisign/) signature checked against a public key compiled into the app. Linux packages are not installed by the updater (the release page is opened instead). The same verification is in the shared updater, so a future Linux install path uses it too.

Until `windows/src-tauri/update.pub` contains a real public key, the updater refuses to install and tells the user to open the release page. No key is generated in this repository. The secret key must never be committed.

## Create the key, once

Install minisign (Homebrew: `brew install minisign`; Debian: `apt install minisign`). Then, on a machine you control:

```sh
minisign -G -p jichobot-update.pub -s jichobot-update.key
```

- `jichobot-update.pub` is the public key. Replace `windows/src-tauri/update.pub` with this file and commit it. Also change the test `the_shipped_public_key_is_not_configured_yet` in `windows/src-tauri/src/minisign.rs` so it expects the key to parse.
- `jichobot-update.key` is the secret. Store it as the GitHub Actions secret `MINISIGN_KEY` (the whole file, including the password line if you set one). Do not commit it, and do not put it in `update.pub`.
- Rebuild and ship the app after the public key is committed. Copies built before that still have no key and will not install updates themselves. The first signed release is installed by hand.

## Sign a release

Default minisign signatures are prehashed (`ED`: BLAKE2b-512, then Ed25519). The updater rejects legacy `Ed` signatures. Do not pass `-H` or `-l`. Leave the trusted comment at its default so it contains `file:<name>`: the updater checks that name when it is present.

```sh
minisign -S -s jichobot-update.key -m JichoBot-Windows-0.5.0-setup.exe -x JichoBot-Windows-0.5.0-setup.exe.minisig
minisign -S -s jichobot-update.key -m JichoBot-Windows-0.5.0.msi -x JichoBot-Windows-0.5.0.msi.minisig
```

Upload each `.minisig` next to its installer on the same GitHub release. The file name must be the installer name plus `.minisig`.

Check before publishing:

```sh
minisign -Vm JichoBot-Windows-0.5.0-setup.exe -p jichobot-update.pub
```

## What the updater does

1. Downloads the installer from GitHub only and checks GitHub's `sha256:` digest.
2. Refuses to continue when `update.pub` is not a minisign public key.
3. Downloads `<installer>.minisig` from the same release (at most 16 KB, GitHub hosts only).
4. Verifies the prehashed signature and the trusted comment with the compiled-in public key.
5. Runs the installer only after both checks succeed.

A missing signature, a wrong key id, a tampered file, or a trusted comment that names a different file all leave the installer unrun. The temporary download is deleted.
