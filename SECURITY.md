# Security

JichoBot is a local desktop companion. It watches coding-agent hooks, shows them in the notch or the island, and can forward an approval to a phone the user paired. It does not phone home. There is no telemetry. Network calls go only to services the user configured (their model provider, their GitHub, their own relay, and GitHub releases for updates).

This is the threat model for the desktop apps and the two Cloudflare relays. It is not a promise that a process running as the same user cannot draw a fake card. That limit is called out below.

Secrets stay in the OS keystore (macOS Keychain, Windows Credential Manager, Linux Secret Service). They are not written to git, to `settings.json`, or into a webview. The Tauri window cannot ask for a secret's value, only whether a known key is present.

## What we are protecting

| Asset | What goes wrong |
|---|---|
| An approval | A decision allows a command the user did not approve, or a repeated command reuses an old decision. |
| The Live Activity relay | Someone who knows the Worker URL spends the APNs key on pushes. |
| The phone link | A phone on the same café Wi-Fi, or a leaked pairing QR, joins the computer. |
| Hook configuration | An installer overwrites the user's own hooks or expands a path in a shell. |
| Updates | A tampered installer replaces the app. |
| API keys | A key leaves the machine, or is written to disk. |

## Controls

### Hooks

The Mac socket lives in a `0700` directory and is `0600`. The peer must be the same user (`getpeereid`). Bodies are capped at 1 MB and a read gives up after 5 seconds. Windows and Linux do the same with the named pipe or socket, the user SID, and `SO_PEERCRED`. If the app is not there, the hook exits. It does not wait, so Claude Code is not blocked.

A body over 1 MB is not answered `{"ok":true}`. A fragment that still looks like a permission hook is answered `ask`, so the agent shows its own prompt. Anything else is rejected. The hook command is single-quoted, the same rule as `sh_quote` on Windows and Linux, so `$` and backticks in the path are literal.

An instruction typed on the iPhone is one argv after `-p`, not a shell string. A prompt that starts with `-` is refused, and `--permission-mode default` is pinned, so the text cannot be parsed as a flag such as `--dangerously-skip-permissions`.

### Phone approvals

Android decisions are bound to a request id inside the fingerprint, and a decision applies only while that request is still the one on screen.

iPhone decisions are a P-256 signature over the canonical JSON of the approval id, the decision, the device id, the SHA-256 of the command, the nonce and the scope `once`. The Mac accepts one only when that signature checks, the digest is the command on screen, the nonce matches this request and has not been used, the request is still inside 120 seconds, and the public key is the one the user pinned in Settings. The pinned key is in the Mac Keychain. Pinning is checked by comparing the key fingerprint on the iPhone with the one next to Pin this iPhone: both are the first 16 hex characters of the SHA-256 of the public key, and they must match. A public key that arrives only in iCloud is not enough, and an unsigned decision is refused. Only scope `once` is accepted. The iPhone creates the key in the Secure Enclave when the device can. That key is not asked for Face ID on each decision. If the enclave is unavailable, the key is a software key in the iPhone Keychain: not hardware-backed and not biometric. The card on the Mac still works without the phone.

On Windows and Linux, each allow or deny is appended to `audit.jsonl` in the local data directory. The hash of a line is SHA-256 of the previous hash and the canonical JSON of that decision (when, island or phone, request id, allow or deny). Editing a line, reordering lines, or removing a line that a later line still points at fails a check of the file. Cutting off the end of the file leaves the earlier lines consistent, because the tip is not stored anywhere else. The command text is not stored. The same user can still replace the whole file. A tampered or full log is not extended: the failure is shown on the island, not only written to the application log. Appends are one at a time, so an island decision and a phone decision cannot each write a line from the same tip. The Windows and Linux app checks only that file when started with the hidden arguments `audit verify`, and names the line number of one changed or removed row.

On the Mac, each allow or deny is appended to `audit.jsonl` in Application Support. Approving a plan is stored as allow, and rejecting a plan is stored as deny. Ask is not a decision and is not logged. If the last line is not a decision, the Mac logs that break and does not append, and Android refuses the append, instead of starting a new chain from a zero hash. On Android, the phone appends its own decision to `audit.jsonl` in the app's private files. The id is the approval id when the desktop sent one, and the request fingerprint when it did not. The hash of a line is SHA-256 of the previous hash and the canonical JSON of that decision (when, island or phone, that id, allow or deny). Editing a line, reordering lines, or removing a line that a later line still points at fails a check of the file. Cutting off the end of the file leaves the earlier lines consistent, because the tip is not stored anywhere else. The command text is not stored. The same user can still replace the whole file.

Windows and Linux can give each phone its own pairing code. Revoking that code closes a connection that used it and rejects the code on the next hello. Pair again still replaces only the shared code, so a phone that has its own code stays, and a phone that only has the shared code is not logged out by someone else's revoke. The Android app generates a P-256 key, sends the public point with hello, and stores the device code the desktop returns in place of the shared code. The private key sits with the pairing, encrypted by the Android Keystore. It is not a hardware-backed key, and it is not a biometric key. Once any phone has enrolled a key, a decision on the shared code is accepted only with a signature from an enrolled, non-revoked key, checked by `jicho-core` over the approval id, nonce, decision, device id and the SHA-256 of the command. The signature names that device id; it is not selected by the shared code. A device list that cannot be read is refused, not treated as a phone with no key. A phone whose own code has no key yet, and a computer where no key has been enrolled, still use the fingerprint check. The engine is asked at write risk, so an exec-or-higher rule is not claimed. The iPhone path is the signature described above, not a pass through `jicho-core`. A phone that does not send a key can still be given its own code from Settings. The shared code still works for connecting.

"Local network" is still any private, loopback, or link-local address, which includes café and hotel Wi-Fi. The token and the pinned certificate are what stop a stranger there. A tighter "this SSID only" switch is not in this tree yet.

### Relays

The Android link relay (`android/relay`) requires `ACCESS_KEY`, compares it in constant time, fails closed when the secret is unset, and has a rate-limit binding. Frames are end-to-end encrypted. The relay cannot read them. `android/RELAY_THREAT_CHECK.md` is the line-by-line check of that relay.

The Live Activity relay (`relay/`) only forwards a fixed set of state fields to APNs. It now requires the same kind of `ACCESS_KEY` (`Authorization: Bearer`), fails closed when the secret is missing or shorter than 16 characters, and limits each address to 30 pushes a minute (an in-isolate window plus the `LIVE_ACTIVITY_LIMIT` binding). The Mac sends the key from the Keychain (`phone-live-relay-key`), not from UserDefaults. `GET /` is only a health check.

### Updates

On the Mac, a downloaded app must have the right bundle id and version, and it must satisfy the code requirement of the team that signed the copy that is running. Gatekeeper (`spctl`) has to accept it. An unsigned build cannot update itself.

On Windows and Linux, GitHub's `sha256:` digest is still checked, and it is not enough. The updater also requires a prehashed minisign signature (`ED`) against the public key compiled in from `windows/src-tauri/update.pub`. Legacy raw signatures are rejected. The trusted comment is signed. If it names a file, the name must be the installer. No key was generated in git: `update.pub` is a placeholder, and install is refused until the owner replaces it. The steps are `docs/UPDATE_SIGNING.md`. Authenticode is not set up. Windows will still show SmartScreen until the owner signs the installer with their own certificate.

The Mac "open the release" action opens that Mac release's page, or the release list. It does not open GitHub's `/releases/latest`, which follows whichever release was published last.

#### Shared rules crate

`windows/core` (`jicho-core`) holds a session-phase reducer and an approval engine that accepts a remote allow only with a P-256 signature, once, and treats expiry as deferred. The Windows and Linux hook adds `v: 2` only when `JICHOBOT_HOOK_V2=1`. The app steps those lines through the reducer and stores the phase on the pill. A line with no version is not rewritten, and the pill's existing state is not driven by that phase. The island shows that phase beside a running session, and lists the agent sessions when more than one is open. Android does not call the crate. On Windows and Linux a signed phone decision is checked by that engine, as the phone section says, and only at write risk. A Windows or Linux phone that has not enrolled a key still uses the fingerprint. The iPhone decision is the signature in the phone section.

### Same-user spoofing

Any process running as the same user can connect to the socket or pipe and send a card. The peer check stops other users. It does not stop another program the user ran. The card should be read as "a process of yours asked". Showing the caller's executable and pid on the card is not done yet.

## Reporting

Please open a private security report through GitHub's security advisories for this repository, or email the maintainer listed in the README. Do not file a public issue for a vulnerability that is still unfixed.

## Out of scope here

Apple signing, notarization, CloudKit, APNs credentials, and TestFlight are the owner's account setup. They are not in this repository. OAuth client secrets for calendars are not stored here either.

Hook line and reply details: [HOOK_PROTOCOL_V2.md](docs/HOOK_PROTOCOL_V2.md).
Phone approval fields, signatures and audit records: [APPROVALS_V2.md](docs/APPROVALS_V2.md).
Implemented and planned controls by threat: [THREAT_MODEL.md](docs/THREAT_MODEL.md).
