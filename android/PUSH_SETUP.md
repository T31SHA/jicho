# Android push setup

Install a UnifiedPush distributor on the phone, such as ntfy from F-Droid or Google Play. If several distributors are installed, the operating system lets the user select one when JichoBot registers. Push remains unavailable until a distributor is installed and the phone is paired with a relay.

There is no Firebase project or `google-services.json`. The relay needs only the `PUSH_SEAL_KEY` Wrangler secret. Do not put this key in the Android app.

## Sealed approval delivery

The distributor returns an HTTPS endpoint to the app. The app stores it in its Keystore-encrypted preferences and registers it with the relay. When an approval is waiting, the relay seals the compact `{t:"approval.v2", id, c}` envelope for this phone using `PUSH_SEAL_KEY` and POSTs only ciphertext to the endpoint. The distributor forwards the bytes to the app. The app opens the sealed body with its enrolled per-device secret before showing the notification; it drops messages if that secret or enrollment is unavailable.

Endpoint URLs are capability credentials and must not be logged or exposed. Cloudflare Workers cannot resolve DNS, so private-address checks on hostnames are best-effort and DNS rebinding cannot be checked; the relay rejects unsafe schemes, userinfo, fragments, known private names, and private IP literals.

The connector is `org.unifiedpush.android:connector:3.3.6`. On this worktree there is no Android SDK, so Kotlin compilation and device verification are unavailable.
