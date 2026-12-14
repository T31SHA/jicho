# Approval protocol v2

`jicho-core` holds one pending approval at a time per id. A request has `id`, a 16-byte random `nonce` encoded as lowercase hex, `input_digest` (lowercase SHA-256 hex of the canonical tool input bytes), `risk`, `created_at` and `expires_at` (Unix seconds). The core API defaults to 600 seconds; callers may set a shorter lifetime. The current phone-link hub uses a 115-second lifetime.

The phone link publishes an approval JSON line with `type: "approval"`, `pillId`, `fingerprint`, `tool`, `command`, `truncated`, `createdAt` (milliseconds), `approvalId`, `nonce`, and `inputDigest`. The phone replies with `type: "decision"`, `fingerprint`, `decision` (`allow` or `deny`), `approvalId`, `nonce`, `inputDigest`, `deviceId`, and `sig` (base64url DER ECDSA signature). The app currently maps signed phone decisions to scope `once`.

The signature is P-256 ECDSA with SHA-256. It signs UTF-8 canonical JSON containing every decision field except `sig`, using the core names `approval_id`, `decision`, `device_id`, `input_digest`, `nonce`, and `scope`. The JSON object is serialized with lexicographically ordered keys and compact serde JSON. The request digest and nonce must match the pending request. A phone fingerprint must also match the card that is still pending.

Risks are `Read`, `Write`, `Exec`, `Network`, `Destructive`, and `Secret`. `Read` and `Write` do not require a biometric key; `Exec` and every higher risk do. Today the Windows/Linux phone hub opens requests at `Write` risk. The enrolled phone keys in this path are explicitly non-biometric, so this path does not claim to authorize exec-or-higher requests. The phone-link fingerprint-only path is allowed only before any key is enrolled; once a key exists, decisions require a signature from an enrolled, non-revoked key. A device-specific pairing code must name its own device key.

An approval request may include `tainted` (default `false`) and `taint_reason` (optional short tool and content excerpt). These fields tell the UI that the session has already ingested remote or downloaded content. In a tainted session, policy escalates an otherwise allowed side-effect request to `ask`; explicit deny rules still win. Remote approvals for tainted sessions require the biometric P key even when the request's ordinary risk would accept a lower key.

Approval ids are single use. A valid decision resolves and removes the pending request. An expired local request becomes `Deferred`; expiry never means allow. An expired remote decision also marks the request `Deferred` and is rejected as `Expired`. Deferred leaves the agent's own prompt in control. Other rejection reasons are:

| Reason | When it fires |
|---|---|
| `UnknownApproval` | No pending request has that id. |
| `NonceMismatch` | The signed nonce differs from the pending nonce. |
| `Expired` | A remote decision arrives at or after expiry. |
| `DigestMismatch` | The signed input digest differs from the pending input. |
| `AlreadyResolved` | The id was already allowed, denied, or deferred. |
| `BadSignature` | Signature verification fails, or the decision is not `allow` or `deny`. |
| `UnknownDevice` | The signing device id is not enrolled. |
| `Revoked` | The signing device was revoked. |
| `WeakKeyForRisk` | A non-biometric key attempts `Exec` or a higher risk. |

## Example

For tool input bytes `echo hi`, the SHA-256 digest is `56a79f3b115448072387c2480044bfa2cf8f90e4f5fddd8c943b4e051b81f80b`. With id `req-1`, nonce bytes all `0x01`, risk `Write`, and creation time `5000`, the request values are:

```json
{"id":"req-1","nonce":"01010101010101010101010101010101","input_digest":"56a79f3b115448072387c2480044bfa2cf8f90e4f5fddd8c943b4e051b81f80b","risk":"Write","created_at":5000,"expires_at":5600}
```

An `allow` decision for device `phone-a` and scope `once` signs exactly these canonical bytes:

```json
{"approval_id":"req-1","decision":"allow","device_id":"phone-a","input_digest":"56a79f3b115448072387c2480044bfa2cf8f90e4f5fddd8c943b4e051b81f80b","nonce":"01010101010101010101010101010101","scope":"once"}
```

No signature is shown here because it depends on the device's private key. Test vectors will live in `windows/core/tests/vectors/decision_v2.json`.

## Audit log

Windows and Linux append allow/deny decisions to `audit.jsonl`. Each record has `approval_id`, `at_ms`, `decision`, `source` (`island` or `phone`), `prev`, and `hash`. `always` is stored as `allow`. The hash is SHA-256 of the previous 32-byte hash followed by compact JSON for `approval_id`, `at_ms`, `decision`, and `source`; the first previous hash is 32 zero bytes. The command is not stored. Appends are serialized and synced. Tampered, malformed, or full logs are not extended; tamper/full errors are shown to the user. Removing a tail cannot be detected because no external tip is stored.

Code references: [core approval engine](../windows/core/src/approvals.rs), [phone server](../windows/src-tauri/src/phone_link/server.rs), [hub](../windows/src-tauri/src/phone_link/hub.rs), [device registry](../windows/src-tauri/src/phone_link/devices.rs), and [audit log](../windows/src-tauri/src/audit.rs).
