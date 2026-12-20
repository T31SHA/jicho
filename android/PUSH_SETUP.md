# Android push setup

Install a UnifiedPush distributor on the phone, such as ntfy from F-Droid or Google Play. If several distributors are installed, the operating system lets the user select one when JichoBot registers. Push remains unavailable until a distributor is installed and the phone is paired with a relay.

There is no Firebase project or `google-services.json`. The relay needs only the `PUSH_SEAL_KEY` Wrangler secret. Do not put this key in the Android app.

## Sealed approval delivery

The distributor returns an HTTPS endpoint to the app. The app stores it in Keystore-encrypted preferences and registers it with the relay. When an approval is waiting, the relay seals the compact `{t:"approval.v2", id, c}` envelope for this phone using `PUSH_SEAL_KEY` and POSTs only ciphertext to the endpoint. The distributor forwards the bytes to the app. The app opens the body with its enrolled per-device `k_dev` before showing a notification; it drops messages when enrollment or the secret is unavailable.

Endpoint URLs are capability credentials and must not be logged or exposed. Cloudflare Workers cannot resolve DNS, so private-address checks on hostnames are best-effort and DNS rebinding cannot be checked; the relay rejects unsafe schemes, userinfo, fragments, known private names, and private IP literals.

The Android app uses `org.unifiedpush.android:connector:3.3.6`; no Firebase, Google Play Services, or `google-services.json` is used. Once v2 enrollment finishes, it registers the UnifiedPush endpoint with the relay. Endpoint rotation re-registers it; unpair unregisters it best-effort. Incoming sealed payloads are opened with the enrolled device key and rejected on any parse, authentication, or expiry error before notification content is built.

Live link approvals continue to work independently of push. Push currently opens the app on notification tap; actionable Allow and Deny actions, and the approval.v2 biometric decision sheet, still need app integration. Android SDK and device verification are still required.
