# Provider and Route Manager Guide

This guide describes the current Rust/Tauri route boundary. Provider availability is determined by the registered driver and current policy, not by a name appearing in the settings UI.

## 1. Ownership

- Host owns the persisted user provider/route registry in providers_user.json.
- Built-in routes are read-only.
- Provider credentials belong to the Settings/Secrets vault; route metadata must not contain key material.
- The Application route policy selects eligible routes. The Gateway owns execution, retry and cooldown behavior.
- User-added provider/route records are metadata only until a compatible driver is registered; they must not automatically widen network access.

## 2. Route selection

A Route identifies a model/provider combination. Selection considers:
- Network policy: local_only is the safe default; cloud_permitted must be explicit.
- Role allowlists and role-specific preferences.
- Manual route selection and failover setting.
- Modality support, including explicit Vision capability and permission.
- Provider availability and cooldown state.

A disabled, unconfigured, unsupported or policy-denied route is skipped. Failover is bounded and preserves request identity. Provider errors are typed; do not retry permanent key/model errors as if they were transient network failures.

### Gemini model catalogue and Live startup (current source audit)

- Settings → Keys Check All uses the explicit Host ListModels refresh path. Discovery records provider-reported IDs, methods and capabilities; it does not infer Free/Paid. Eligibility is a separate curated Free/Paid/Unknown policy with provenance.
- Per-key Google project labels and owner model enable/priority preferences are stored through Host commands and surfaced by the Keys UI. Keys sharing a project share its quota pool.
- The provider key loop is project-aware: transient 409/503 can move to the next key for the same model; 429 excludes the exhausted project rather than treating another key in that project as fresh quota. No retry is allowed after visible partial output or cancellation.
- Current Host Live startup source builds this sequence: `gemini-live-1 → gemini-4-live → gemini-3.8-live`. It is evaluated only while creating a session; an active WebSocket session is not switched to another model mid-session. A configured extra fallback is appended only when it is not already in the chain.
- **Policy inconsistency to resolve:** the capability catalogue classifies Gemini 4 Live and 3.8 Live as `legacy_live` and excludes them from general fallback candidates, while the Live transport still tries them explicitly after Live 1. Also, the current Voice Live workflow contains test filters with the older Live-1-only names; a zero-test filter can exit successfully. Treat the exact Live chain as source behavior, not as fully verified policy, until test filters and the owner's requested chain are aligned.
- The Gateway/Route planner does not yet consume `ProjectCatalog::fallback_candidates` as its sole model-candidate source. Catalogue UI, project labels and provider key rotation exist, but full model-priority/eligibility orchestration is still in progress.


## 3. Provider registry

The Host registry persists user-defined provider and route metadata atomically. Built-in routes cannot be overwritten. Custom endpoints are validated: remote endpoints require HTTPS; plain HTTP is limited to loopback; credentials, query strings, fragments and control characters are rejected.

A corrupt registry must be preserved and reported. Do not silently replace it with an empty registry and later overwrite the original data.

## 4. Credentials and connection tests

- Keys are stored separately in the OS vault, keyed by validated provider identity.
- UI submits a provider ID for connection testing; it does not submit an arbitrary URL or receive a key back.
- Host uses the same guarded network policy as normal provider execution.
- Results are status-only: credential availability, provider validation and HTTP status. No key, URL, header or response body is returned.
- 2xx means accepted; 429 means rate-limited, not invalid credentials; 401/403 means provider rejection; transport/other failures mean unreachable.

See [Settings and Secrets Architecture](SETTINGS_SECRETS_ARCHITECTURE.md).

## 5. User workflow

1. Add/select a provider supported by a registered driver.
2. Enter or replace its credential through the protected Settings field.
3. Run the connection test and read the separate vault/provider status.
4. Enable a supported route and set its role preference or manual selection as required.
5. Keep cloud routes disabled unless cloud use is explicitly permitted.
6. Review the actual route/model used after failover; a preferred route is not proof it was selected.

Do not rely on hard-coded model names or provider lists in this guide; driver support and catalogs change with the code.

## 6. فارسی

Route یک مدل روی یک Provider است، اما وجود رکورد در تنظیمات به معنی پشتیبانی اجرایی نیست. Host مالک Registry و اطلاعات Provider است؛ کلید API جداگانه در Vault نگه‌داری می‌شود. فقط Route دارای Driver ثبت‌شده و مجاز وارد انتخاب خودکار می‌شود. سیاست پیش‌فرض شبکه local_only است و Cloud فقط با مجوز صریح فعال می‌شود. تست اتصال فقط شناسهٔ Provider را می‌گیرد و وضعیت Vault/Provider و HTTP را برمی‌گرداند؛ کلید، URL یا متن پاسخ افشا نمی‌شود. اطلاعات خراب Registry باید حفظ و گزارش شود، نه اینکه بی‌صدا با فایل خالی جایگزین شود.