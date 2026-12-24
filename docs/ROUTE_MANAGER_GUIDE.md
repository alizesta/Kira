# Provider and Route Manager Guide

This guide describes the current Rust/Tauri route boundary. Provider availability is determined by the registered driver and current policy, not by a name appearing in Settings.

## 1. Ownership

- Host owns the persisted user provider/project registry.
- Built-in routes are read-only.
- Provider credentials belong to the Settings/Secrets vault; route metadata must not contain key material.
- Application route policy selects eligible routes. The Gateway owns execution, retry, cooldown and streaming.
- User-added provider/route records are metadata only until a compatible driver is registered; they must not automatically widen network access.

## 2. Route selection

A Route identifies a model/provider combination. Selection considers:
- Network policy: `local_only` or explicitly permitted `cloud_permitted`.
- Role allowlists and role-specific preferences.
- Manual route selection and failover setting.
- Modality support, including actual Vision capability and permission.
- Provider availability, model eligibility and cooldown state.

A disabled, unconfigured, unsupported or policy-denied route is skipped. Failover is bounded and preserves request identity. Provider errors are typed; permanent key/model errors must not be retried as transient network failures. No failover should replay visible partial output or ambiguous side effects.

## 3. Gemini model catalogue and Chat selection

- The catalogue discovers provider-reported model IDs, methods and capabilities. Discovery alone does not establish Free/Paid eligibility; eligibility is a separate policy classification.
- The UI periodically enables newly discovered, present Free models. Paid models are not changed by this process. This is a convenience preference update, not a guarantee of quota, availability or successful inference.
- The Chat picker exposes present Free Gemini models whose workload is Chat and whose methods support `generateContent`. It does not expose Live, image or TTS workloads as Chat models.
- A manually selected model is recorded as a priority preference and is placed ahead of automatic candidates by the route planner where eligible. Auto clears that manual preference.
- Thinking-effort levels are model-family-specific. Unsupported/unknown models, Live models, image models and TTS models expose no effort control. The UI must not send an unsupported level.
- Provider project/key quota is shared at the project level. A second key in the same exhausted project is not a fresh quota pool.
- The explicit Check All action remains a user-triggered catalogue refresh. It is distinct from the UI's periodic Free-model enablement.

## 4. Gemini Live startup

The current Host startup path resolves a startup-only model chain:

1. `gemini-4-live` — primary.
2. `gemini-live-1` — first fallback if the previous handshake cannot connect.
3. `gemini-3.8-live` — second fallback.
4. An explicitly configured additional fallback is appended if it is not already in the chain.

Legacy requested primary values `gemini-live-1` and `gemini-3.8-live` are normalized to `gemini-4-live`. An explicitly selected non-legacy Live model is preserved without the implicit chain. The complete startup chain shares a 75-second budget; fallback is for session creation only. An established WebSocket session and its automatic reconnects keep the same model.

Do not infer that a model is currently available or that its Free quota is guaranteed. Confirm the selected model and provider response in the current runtime diagnostics.

## 5. Provider registry and credentials

The Host registry persists user-defined provider and route metadata atomically. Built-in routes cannot be overwritten. Custom endpoints are validated: remote endpoints require HTTPS; plain HTTP is limited to loopback; credentials, query strings, fragments and control characters are rejected.

A corrupt registry must be preserved and reported. Do not silently replace it with an empty registry and later overwrite the original data.

- Keys are stored separately in the OS vault, keyed by validated provider identity.
- UI submits a provider ID for connection testing; it does not submit an arbitrary URL or receive a key back.
- Host uses the same guarded network policy as normal provider execution.
- Results are status-only: credential availability, provider validation and HTTP status. No key, URL, header or response body is returned.
- 2xx means accepted; 429 means rate-limited, not invalid credentials; 401/403 means provider rejection; transport/other failures mean unreachable.

See [Settings and Secrets Architecture](SETTINGS_SECRETS_ARCHITECTURE.md).

## 6. User workflow

1. Add/select a provider supported by a registered driver.
2. Enter or replace its credential through the protected Settings field.
3. Run Check All when a fresh catalogue is needed; do not treat discovery as proof of route availability.
4. Review eligibility, methods, workload and actual capabilities.
5. Enable a supported route and set role preference or manual selection as required.
6. Keep cloud routes disabled unless cloud use is explicitly permitted.
7. Review the actual route/model used after failover; a preferred route is not proof it was selected.

## 7. فارسی

کاتالوگ فقط مدل‌های گزارش‌شده از Provider را کشف می‌کند؛ کشف مدل به‌تنهایی Free بودن یا در دسترس بودن آن را ثابت نمی‌کند. مدل‌های Free واجد شرایط به‌صورت خودکار فعال می‌شوند و مدل‌های Paid دست‌کاری نمی‌شوند. انتخاب دستی مدل Chat در کنار Composer انجام می‌شود و سطح Effort فقط برای مدل‌های پشتیبانی‌کننده فعال است.

مدل اصلی شروع Gemini Live برابر `gemini-4-live` است و در صورت شکست Handshake به‌ترتیب `gemini-live-1` و `gemini-3.8-live` امتحان می‌شوند. این fallback فقط هنگام شروع نشست است؛ نشست برقرارشده وسط کار مدل عوض نمی‌کند. کلیدها جدا از Registry و در Vault نگه‌داری می‌شوند.
