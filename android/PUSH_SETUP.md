# Android push setup

Push requires a Firebase project with Firebase Cloud Messaging enabled. Register an Android app whose package name is the `applicationId` in `app/build.gradle.kts` (`org.jichobot.android`), download its `google-services.json`, and place it at `android/app/google-services.json`. That file is gitignored.

Configure the link relay with the FCM service-account JSON as the Wrangler secret `FCM_SERVICE_ACCOUNT` (run `npx wrangler secret put FCM_SERVICE_ACCOUNT` from the relay project and provide the JSON when prompted). Generate the independent 32-byte relay sealing key with:

```sh
openssl rand -base64 32
```

Store the output as Wrangler secret `PUSH_SEAL_KEY` with `npx wrangler secret put PUSH_SEAL_KEY`. Never put either relay secret or the Firebase service-account file in the repository or Android app. The Android client uses only its Firebase app configuration; it must not contain server credentials.

Verify with `cd android && ./gradlew :app:assembleDebug` and `./gradlew :app:testDebugUnitTest`. With no `google-services.json`, the Google Services plugin is not applied, `BuildConfig.PUSH_ENABLED` is false, and Firebase auto-init is disabled. The Firebase messaging dependency remains available, but push stays off.

Actionable push is not yet activated by this Android slice: the current persisted link is v1 and does not carry the v2 `K_dev` or per-device push room/device binding. The messaging service therefore drops messages and does not register a token until that pairing state is implemented.
