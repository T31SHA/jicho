# Threat model

This table separates controls present in the current tree from planned work. A same-user process can still send a fake local hook card; OS peer checks only separate other users.

| Threat | Implemented today | Planned |
|---|---|---|
| Approval channel: spoofed card from a same-UID process | Windows named pipe and Linux socket check the connecting user. V2 source metadata is optional and supplied by the relay, not independently verified by the app. | Show and verify the caller's executable and pid before presenting the card. |
| Phone decision: replay or reuse | Decisions match the still-pending fingerprint/request; signed decisions also bind id, nonce and input digest. Requests resolve once and expire. | Decision vectors at `windows/core/tests/vectors/decision_v2.json`. |
| Stolen phone | Per-device codes can be revoked; enrolled decisions require a signature. Android key storage is not biometric. Windows/Linux approval requests currently use Write risk. | Biometric-backed signing for higher risk approvals is not implemented in the Windows/Linux phone path. |
| Leaked QR: pairing hijack | Pairing uses a local TLS link and secret code; per-phone codes and key enrollment are supported. | Limit pairing to the current Wi-Fi network; local-network addresses still include café and hotel Wi-Fi. |
| Relay abuse and metadata | The Android relay uses an access key, rate limit and end-to-end encrypted frames. The Live Activity relay uses bearer-key checks and rate limits. | None stated in current code. |
| API keys exfiltration | Secrets are held in the OS keystore. The Tauri webview can check presence of known keys, not read their values. Network calls go to configured services. | None stated in current code. |
| PC control prompt injection | Phone text is passed as one argv item; leading `-` is refused and default permission mode is pinned. | None stated in current code. |
| Updates supply chain | macOS validates bundle identity, version, signing requirement and Gatekeeper. Windows/Linux check digest and minisign signature against a compiled public key. | Replace placeholder Windows/Linux update key and configure Authenticode signing. |
| Hook config clobbering user settings | Hook command paths are quoted; repository rules require backup, merge and user confirmation before changing `~/.claude/settings.json`. | Installer changes must preserve that confirmation flow. |

References: [pipe](../windows/src-tauri/src/pipe.rs), [hook v2 ingest](../windows/core/src/ingest.rs), [phone approvals](../windows/src-tauri/src/phone_link/), [Android relay check](../android/RELAY_THREAT_CHECK.md), [update signing](UPDATE_SIGNING.md), and [security overview](../SECURITY.md).
