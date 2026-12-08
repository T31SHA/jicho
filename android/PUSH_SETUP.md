# Android push setup

Push requires a Firebase project with Firebase Cloud Messaging enabled. Register an Android app whose package name is the `applicationId` in `app/build.gradle.kts` (`org.jichobot.android`), download its `google-services.json`, and place it at `android/app/google-services.json`. That file is gitignored.

Configure the link relay with the FCM service-account JSON as the Wrangler secret `FCM_SERVICE_ACCOUNT` (run `npx wrangler secret put FCM_SERVICE_ACCOUNT` from the relay project and provide the JSON when prompted). Generate the independent 32-byte relay sealing key with:

```sh
openssl rand -base64 32
```

Store the output as Wrangler secret `PUSH_SEAL_KEY` with `npx wrangler secret put PUSH_SEAL_KEY`. Never put either relay secret or the Firebase service-account file in the repository or Android app. The Android client uses only its Firebase app configuration; it must not contain server credentials.

After a v2 pairing is accepted on both screens, the phone stores `K_dev` only in an AES-GCM blob protected by a non-exportable Android Keystore key. When `BuildConfig.PUSH_ENABLED` is true, the app enables Firebase Messaging auto-init and registers its FCM token with the configured link relay for the paired room and device id. Unpair removes that registration best-effort and clears the encrypted enrollment record.

FCM carries only the authenticated encrypted approval envelope. The phone decrypts it locally with `K_dev`, checks the approval expiry and recent-id cache, then displays Allow and Deny actions that open the approval UI. A notification action never signs or sends a decision by itself; the app requires its normal approval flow and key authentication. No command plaintext, FCM service account, or relay sealing key belongs in the Android app.

With no `google-services.json`, the Google Services plugin is not applied, `BuildConfig.PUSH_ENABLED` is false, and Firebase auto-init remains disabled. Push then stays off; live link approvals continue to work.
