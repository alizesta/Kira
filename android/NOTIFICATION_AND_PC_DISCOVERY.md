# Android notification and PC discovery capabilities (AND-031)

## Notification access

- The listener is registered behind Android's protected `BIND_NOTIFICATION_LISTENER_SERVICE` permission. The app requests no broad notification/storage permission and does not post notifications.
- The feature is default-off. The user must both grant Notification Access in Android Settings and explicitly enable the in-app switch. Turning the switch off immediately disables processing; revoking system access is also respected by Android.
- The adapter reads only title and body text. It never accesses notification actions, content intents, `PendingIntent`, `RemoteInput`, or reply controls.
- A conservative filter rejects English/Persian authentication, password, financial, medical and recovery terms, email addresses, phone numbers and long numeric tokens. Persian and Arabic-Indic digits are normalized for numeric checks.
- Accepted summaries are emitted through a no-replay in-memory flow and shown only while the settings screen is actively collecting. No notification text is written to SQLite/files/logs, retained for later replay, or forwarded to Core/chat. No action can be executed from notification text.
- Some sensitive messages may not be recognized by heuristic filtering. The capability remains opt-in and must not be treated as a secure source for secrets or as an authorization signal.

## PC discovery

- Discovery is started only by an explicit user action and stopped when the user stops it or leaves Settings.
- Android NSD searches for `_kira-pc._tcp.`. Only private/link-local unicast addresses, protocol version `1`, `pairing_required=true`, a valid 64-hex-character `tls_sha256` fingerprint, a bounded port and bounded service metadata are surfaced.
- mDNS/TXT data is untrusted and spoofable. The displayed TLS fingerprint is informational and must be compared out-of-band with the PC's local display. Discovery does not open a socket, send credentials, pair, or issue control commands.
- Candidates are not authenticated sessions. The UI explicitly labels them unverified and keeps all control traffic disabled.

## Required desktop counterpart before authenticated pairing

The active Android branch does not contain a desktop PC discovery/pairing service or a stable local PC API contract. A secure follow-up must be implemented on the desktop side before Android can complete authenticated discovery:
1. Advertise the service and TLS SHA-256 certificate fingerprint using the exact TXT contract above.
2. Expose a narrowly scoped HTTPS pairing endpoint with a short-lived, one-time pairing code shown locally on the PC.
3. Require Android to pin the out-of-band verified certificate fingerprint before sending the one-time code.
4. Exchange the code for a scoped, revocable device credential; never accept unauthenticated LAN control.
5. Bind the credential to the user's account/device and store it using Android Keystore. Define revocation, expiry, replay protection and audit behavior.

Until that counterpart and its contract exist, this task is intentionally not marked complete. No unauthenticated LAN control or speculative endpoint has been added.

## Verification

Focused JUnit tests cover sensitive notification filtering (including Persian text/digits), numeric/email/phone rejection, fingerprint format and local-address policy. They are authored but not run. No Android Gradle build, emulator, physical-device Notification Access flow, NSD discovery session, desktop pairing or live LAN test has been performed.
