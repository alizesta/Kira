# Kira Core backend and deployment audit

> Historical audit snapshot from 2026-12-04. Its statement that the backend source was absent from the active branch is superseded: server/ and shared/contracts/ are now source-integrated on feature/android-harness. Current deployment readiness and remaining blockers are tracked in [CORE_OPERATIONAL_READINESS.md](CORE_OPERATIONAL_READINESS.md).

**Audit date:** 2026-12-04  
**Reference branch:** `feature/android-ai-assistant` (legacy source); backend implementation and cursor pagination are now source-integrated into `feature/android-harness`  
**Reference commit:** `28bf4fa19bf45436578132acb05faa24471b2620`  
**Backend source:** `server/kira_core/app.py` (blob `cd652b699ab43f0a10c83362b76de6c731e44519`)  
**OpenAPI reference:** `shared/contracts/kira-core-api-v1.yaml` (blob `shared/contracts/kira-core-api-v1.yaml — blob `34711a45c7dc5591f233162add8e481e10b745b0``)  
**Target branch:** `feature/android-harness`, based on `new-main` `61b1a4205ebd03b2e003948592a4274bf82aadc2`

This is a source/configuration audit of the legacy Core implementation. No service was started, no database was migrated, no credentials were used, and no deployment/runtime security claim is made.

## 1. Branch and deployment status

- The legacy reference branch contains `server/` and `shared/contracts/`.
- The active Android branch is based on current `new-main`, whose tree does **not** contain `server/` or `shared/contracts/`. The backend and API contract are therefore not yet present in the active implementation baseline.
- The legacy README explicitly describes Core as an initial implementation and **not a deployed public service**. No production URL, deployment evidence, monitoring, backups, incident recovery or operational runbook was found in the audited paths.
- Do not configure Android Connected mode against a guessed hostname. The Android client must receive an explicitly configured HTTPS Core URL after the backend has been brought into the active product baseline and deployed.

## 2. Existing backend implementation

### Runtime and persistence
- FastAPI application in one large module (`server/kira_core/app.py`), with SQLAlchemy ORM models and route handlers in the same file.
- Models cover accounts, refresh sessions, account settings, encrypted provider credentials, conversations, messages, character profiles, character memory, devices and import batches.
- PostgreSQL is configured by Docker Compose for the production container; local development defaults to SQLite.
- Startup calls `Base.metadata.create_all(bind=engine)`. No Alembic or other versioned migration system is present in the audited server tree. This is a production data-evolution blocker: `create_all` does not safely migrate changed existing tables.
- The Compose database uses a persistent named volume and is not published to the host. The API host port is bound to `127.0.0.1:8080`.
- The Docker image uses Python 3.12 slim and installs bounded server dependencies from `server/requirements.txt`.

### Authentication and authorization
- Email/password registration and login are implemented; registration requires 12–256 characters for the password.
- Password hashes use PBKDF2-HMAC-SHA256 with 310,000 iterations and per-password random salt.
- Access tokens are HMAC-SHA256 JWT-like tokens; default access TTL is 900 seconds. Refresh tokens are random opaque values; only SHA-256 hashes are stored, with a default 30-day TTL.
- Refresh rotates by revoking the prior row and issuing a new token pair. The current implementation performs revocation and replacement in separate commits and has no explicit row-lock/atomic compare-and-swap protection against concurrent refresh replay.
- Authenticated endpoints resolve the account from the bearer token. Conversation, message, profile, memory, settings and credential queries are generally scoped by account ID; chat also checks that the conversation character matches the request character.
- No login/register throttling, account lockout, password reset, email verification or Google OAuth is implemented. Google Sign-In is explicitly deferred in the README.
- Token-secret configuration is checked for a minimum length of 32 characters, but access/refresh TTL configuration is converted directly to integers without a documented bounded configuration-validation layer.

### Provider credential protection
- Provider credentials are encrypted with Fernet using `KIRA_ENCRYPTION_KEY` before database storage.
- Settings/snapshot read paths return configured/not-configured metadata, not the API key.
- Decryption occurs in memory for request routing; credential decryption failure returns a service error rather than silently routing with a blank secret.
- Encryption-key loss/rotation requires a documented re-entry or re-encryption process; the README warns about backing up the key.
- This is a useful foundation, but production key management, rotation drills, secret-manager integration and backup/restore evidence are absent.

### Chat execution and product parity
- `POST /v1/chat/messages` is implemented as an async FastAPI endpoint that delegates synchronous work to a threadpool.
- `_core_chat_sync` validates account ownership and character/conversation match, loads up to 30 prior messages, loads account/character memory and profile, builds a prompt, and calls `kira.hybrid_ai.HybridRouter` directly.
- It does **not** execute the complete desktop Harness lifecycle: no canonical Harness Run state machine, ToolRegistry/Skills execution, approval gate, Supervisor recovery lifecycle or equivalent Run event stream is visible in this path.
- The API returns a complete response; no SSE/streaming contract is implemented.
- Attachment IDs currently return HTTP 501 because Core attachment storage is not enabled.
- There is no idempotency key for chat submission. A client retry after an uncertain timeout can create a duplicate turn.
- The request model accepts `approved_screen_context`, but the current chat handler does not use it. The OpenAPI/client also mention `device_id`; the current `ChatRequest` model does not declare it, so the backend does not consume that field.
- This endpoint is a transitional Core chat route, not Harness parity. Android must label it as such and must not imply Skills/tool/approval parity.

## 3. Operational and security gaps

| Area | Verified state | Gap / required follow-up |
|---|---|---|
| Database migrations | SQLAlchemy `create_all` at import/startup | Add versioned, reversible migrations and backup/restore rehearsal before production |
| Rate limiting | No application-level limiter found; OpenAPI mentions 429 | Add account/IP-scoped limits and abuse controls; protect login, registration, refresh, chat and expensive provider calls |
| Health/readiness | `/v1/health` returns static `ok` | Add DB readiness and dependency health semantics; separate liveness from readiness |
| TLS/network exposure | Compose binds host port to loopback; README requires external TLS reverse proxy | No reverse-proxy/TLS deployment config or production hostname is supplied; verify proxy headers, timeouts, body limits and network policy |
| Secrets | `.env.example` uses placeholders; token and Fernet keys required | Production secret manager, rotation/recovery procedure and secret scanning still required |
| Database | PostgreSQL service with persistent volume and healthcheck | No backup schedule, restore test, retention, monitoring or incident runbook evidenced |
| Authentication abuse | Password hashing and refresh revocation exist | No throttling/lockout, email verification, password reset or account recovery |
| Refresh concurrency | Old refresh token revoked then new token issued in separate commits | Make rotation atomic and test simultaneous refresh/replay |
| Chat reliability | Complete-response request and single commit after provider response | Add idempotency, bounded provider timeouts/retries, cancellation and explicit uncertain-outcome handling |
| Observability | No operational logging/metrics/tracing policy evidenced in audited server files | Add redacted structured logs, request IDs, metrics and alerts; never log secrets/prompts unnecessarily |
| API size/pagination | Conversation/message reads now use signed keyset pages (200/500 max) and stable `(created_at, id)` ordering; other snapshot/import paths still need separate size controls | Keep cursor signing secret stable; add global request/body limits and bounded snapshot/import sizes before production |
| CORS | Disabled unless explicit origins are configured; native clients do not require browser CORS | Keep default deny; configure exact origins only if a web client is introduced |
| Attachments | Explicitly unsupported (501) | Do not advertise Core attachment sync until storage/scanning/retention contracts exist |

## 4. Deployment assets inspected

- `server/Dockerfile`: Python 3.12 slim, installs `server/requirements.txt`, copies repository and launches Uvicorn on `0.0.0.0:8080`.
- `server/docker-compose.yml`: PostgreSQL 17 Alpine, persistent named volume, DB healthcheck, Core service, loopback-only host binding.
- `server/.env.example`: placeholder values for PostgreSQL password, `KIRA_TOKEN_SECRET`, `KIRA_ENCRYPTION_KEY`; token TTL defaults; empty CORS origins.
- `server/README_FA.md`: local development and Compose instructions; explicitly requires a TLS reverse proxy before internet exposure and recommends PostgreSQL for deployment.
- `server/requirements.txt`: FastAPI, Uvicorn, SQLAlchemy, psycopg, cryptography, requests and email-validator with bounded major versions.

No actual `.env`, deployed URL, production secret, TLS proxy configuration, monitoring config or backup evidence was found in the audited server paths. No secrets were read or requested.

## 5. AND-002 disposition

**Result:** backend implementation, auth/credential design and deployment gaps audited at source/configuration level.  
**Current disposition:** Core service and contract source are integrated into `feature/android-harness`; production deployment, DB migration strategy, operational hardening and live validation remain outstanding.  
**Connected-mode status:** not production-ready; the current chat route is transitional and not full Harness.  
**Files changed on target branch:** this audit document and Android tracker only.  
**Tests/build/deployment:** not run; no live service or production deployment was verified.  
**Next task:** AND-003 — audit shared contracts and parity against actual backend/client behavior.
