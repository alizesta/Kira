# Kira Core operational readiness audit (AND-040)

Audit snapshot: 2026-12-05, branch feature/android-harness. This is a source/configuration review only. No production or staging service, real secret, database volume, TLS endpoint or operator account was accessed.

## Current disposition

**Not production-ready.** Core source and the OpenAPI v1 contract are present on the active Android branch, and Android has an explicit Connected-mode client path. The server README still describes the service as an initial implementation that is not deployed publicly. No production URL, live deployment, backup evidence, monitoring configuration, incident runbook or production secret manager was found.

Do not configure Android against a guessed hostname. Connected-mode source integration is not evidence of a working production service.

## Deployment and persistence

| Area | Source-verified state | Operational gap |
|---|---|---|
| API runtime | FastAPI/Uvicorn, Python 3.12 image | No deployment evidence or pinned image digest |
| Database | SQLAlchemy; PostgreSQL 17 in Compose; SQLite is the development default | No production instance or migration rehearsal |
| Schema lifecycle | Base.metadata.create_all runs during module import | No Alembic/versioned migration system; create_all is not a safe schema upgrade mechanism |
| Persistence | Compose named PostgreSQL volume; database is not published to host | No scheduled backup, retention policy, restore drill or recovery objective |
| Network exposure | Compose publishes API only on 127.0.0.1:8080; DB has no host port | External TLS reverse proxy and its timeouts/body limits/network policy are not supplied |
| Secrets | .env.example defines DB password, token-signing secret and Fernet encryption key | No production secret manager, rotation drill, key escrow/recovery or real deployment values |
| Health | /v1/health remains liveness-only; /v1/health/ready now probes DB and returns 503 on failure | Readiness has source tests but has not been executed against PostgreSQL or in Docker |
| Container identity | Docker image now creates and runs as a non-root kira user | Image build and runtime permissions remain unverified |
| Build context | Root .dockerignore now excludes .env files, signing material, local DBs, local.properties and generated artifacts | Verify actual build context and image layers before publishing |

The Compose database uses a persistent named volume and an internal healthcheck. The API container inherits a Docker HEALTHCHECK that calls /v1/health/ready. This improves process/database observability but is not a backup, monitoring or deployment system.

## Authentication and authorization

- Registration and login use PBKDF2-HMAC-SHA256 with 310,000 iterations and per-password random salt.
- Access tokens are HMAC-SHA256 signed; default access lifetime is 900 seconds. Refresh tokens are opaque random values stored as SHA-256 hashes, with a default 30-day lifetime.
- Refresh rotation revokes the old row and commits before issuing the replacement token in a separate transaction. Concurrent refresh/replay is not protected by an atomic compare-and-swap or row-lock contract.
- Authenticated data queries are generally account-scoped. Chat validates account ownership and conversation/character consistency.
- No application-level rate limiter, IP/account login throttling, lockout, email verification, password reset, account recovery or Google OAuth is implemented.
- Token TTL values are parsed directly from environment variables; a bounded startup configuration validator is absent.

## Provider credentials and cryptographic keys

Provider API keys are encrypted at rest with Fernet using KIRA_ENCRYPTION_KEY. Settings read paths return configured/not-configured metadata rather than plaintext keys. Production key custody, rotation, recovery and database-backup compatibility are not demonstrated. Losing the Fernet key makes stored provider credentials unrecoverable; rotating it requires a planned re-encryption or explicit credential re-entry procedure.

KIRA_TOKEN_SECRET signs access tokens and history cursors. Rotating it invalidates active access tokens and outstanding cursors. Rotation must be coordinated with client reauthentication and pagination restart behavior.

## API contract and reliability

| Area | Verified behavior | Gap |
|---|---|---|
| Contract | OpenAPI v1.0.0 in shared/contracts/kira-core-api-v1.yaml | No generated-client conformance run against a live server |
| History | Signed HMAC keyset cursors bound to account and resource; page caps 200 conversations / 500 messages | Existing tests cover pagination/cursor behavior only |
| Chat idempotency | Android writes a stable outbox request ID and sends Idempotency-Key/client_request_id | Server ChatRequest does not declare client_request_id or device_id and does not implement durable deduplication; header/extra fields are ignored by default Pydantic behavior |
| Chat execution | Complete-response POST; Core calls HybridRouter directly | No canonical Harness Run state machine, ToolRegistry/Skills approval lifecycle or Supervisor recovery; no SSE streaming |
| Attachments | Non-empty attachment IDs return HTTP 501 | Shared attachment storage, scanning, ownership and retention are absent |
| Screen context | Request model has approved_screen_context | Current chat handler does not consume it |
| Rate limiting | Contract documents 429 | No application rate-limit implementation found |
| Refresh replay | Old token is revoked before replacement issue | Separate commits permit concurrent refresh race |
| Snapshot/import | Account snapshot and import paths exist | Snapshot/import size controls and adversarial restore validation need production limits and tests |

A client request header alone does not provide exactly-once processing. Android correctly treats uncertain Connected sends as uncertain and does not automatically replay them; do not advertise exactly-once chat until the server has atomic idempotency reservation, durable response replay and crash-recovery tests.

## Observability, abuse and incident response

No structured redacted logging policy, request correlation IDs, metrics, distributed tracing, alert rules, abuse dashboards, on-call ownership or incident response procedure was found in the reviewed server configuration. Avoid logging passwords, access/refresh tokens, provider keys, message content or prompts. Production needs at least request/error/latency metrics, database health and capacity alerts, provider failure/rate-limit telemetry, authentication-abuse signals and a tested secret-rotation incident procedure.

## Tests and evidence

The server test tree contains signed history pagination tests and the new readiness endpoint tests. No auth abuse, refresh concurrency/replay, credential encryption/key rotation, migration upgrade, backup/restore, rate-limit, idempotency concurrency/crash, request-size or production TLS tests were found in the reviewed tree.

The readiness test is authored but not run. No Docker build, PostgreSQL Compose startup, schema migration, live API call, APK build, device test, production deployment or GitHub Actions run is claimed.

## Go-live blockers

1. Add a versioned database migration system; test upgrade and recovery from every supported schema. Do not rely on create_all for production upgrades.
2. Establish PostgreSQL backups, retention, restore rehearsal and explicit RPO/RTO.
3. Deploy behind a maintained TLS reverse proxy with strict host, proxy-header, request-size, timeout and network policies. Verify HTTPS from both clients.
4. Move DB/token/Fernet secrets into a production secret manager; document rotation and recovery. Keep secrets out of images and logs.
5. Add account/IP-scoped rate limits for registration, login, refresh, chat and expensive provider calls; make 429 behavior match OpenAPI.
6. Make refresh rotation atomic and test concurrent replay.
7. Implement server-side chat idempotency and reconciliation or keep the client explicitly non-retrying and transitional.
8. Add structured redacted logs, metrics, alerts, request IDs, operational ownership and incident/restore runbooks.
9. Add DB readiness/health integration tests, auth/security tests, migration tests, backup/restore tests and live staging compatibility tests.
10. Pin Python dependencies and the base image by digest; generate dependency/license/SBOM evidence and verify Docker image contents.

## Android Connected-mode boundary

Android uses an HTTPS-only Core transport, Keystore-backed session storage, explicit account identity, and separate account/device/character scopes. Connected mode is selected explicitly; transport failure does not silently switch to Device mode. The Connected chat route is transitional and does not provide full Windows Harness parity. Server deployment and end-to-end client compatibility remain unverified.

**Disposition:** source integration and initial container hardening are present; production Core is not ready. AND-040 implementation documentation is complete, but phase-gate evidence and backend operational work remain open.
