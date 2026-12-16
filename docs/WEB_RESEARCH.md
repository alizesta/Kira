# Web Research and Safe Fetch Reference

This reference describes the Rust research prototype boundary. The current workspace marks Safe Fetch/Research as opt-in and not yet integrated into a production Host use case. Do not advertise the complete user-facing Research workflow as enabled until the active tracker confirms that integration. It does not claim that historical Python web-search commands remain available.

## 1. Architecture and ownership

- Application owns character/session-scoped research state, budgets, cache freshness, provenance, stable citations and cancellation.
- The Rust research domain provides URL policy, DNS/peer validation, bounded fetch algorithms, content extraction, dates, ranking and provenance.
- Host owns concrete network transport and durable SQLite repository adapters.
- The research core does not open sockets itself; network access is supplied through explicit transport ports.
- Search-provider integration is separate from the safe-fetch core. Do not assume a specific search backend or token-free search path unless the active code registers it.

## 2. Research session

A session is scoped to a character and application session. It preserves progress across pause/resume and prevents one character's research from leaking into another.

Default bounded budget:
- 8 searches, 10 pages, 90 seconds and 9,000 report characters.
- A call may reduce the configured budget but cannot increase it.
- Session retention is 24 hours; cached searches and pages have shorter freshness windows.
- Persistence is bounded; active and stored session counts and serialized bytes have hard limits.

A budget exhaustion, cancellation or recoverable failure pauses the session with its partial state. It must not silently report a complete research result.

## 3. Safe URL and network policy

Only HTTP/HTTPS URLs without embedded credentials or credential-like query parameters are eligible. Local/single-label hosts and private, loopback, link-local, reserved or otherwise disallowed addresses are rejected.

- Allowed ports: 80, 443, 8080 and 8443.
- Redirects are manual, bounded (maximum four) and revalidated at every hop.
- DNS results are checked before connecting; the transport must use the validated peer addresses.
- Connect timeout is bounded; total fetch deadline is 40 seconds.
- Response size is bounded (default 3 MB).
- Cookies, Authorization headers, ambient proxy behavior and arbitrary caller-supplied headers are not implicitly forwarded.
- Images are refused unless the caller explicitly opts in.

These controls protect against SSRF, DNS rebinding, redirects to private networks and unbounded response bodies. A network error is not automatically a security incident; report the typed reason.

## 4. Extraction, provenance and ranking

- HTML extraction returns title, publisher, author, dates, canonical URL, text and links.
- Extracted page text is untrusted data. It must pass through the application injection scrubber before reaching a model.
- Provenance permits opening only user-provided URLs or URLs obtained within the same research session.
- Ranking and deduplication are deterministic local heuristics based on source category, relevance and freshness. A credibility score is not a truth verdict.
- Citations must refer to content actually fetched; do not fabricate publication dates, quotations or source independence.

## 5. Persistence and recovery

The Host SQLite adapter stores bounded, character/session-scoped research state transactionally. Running sessions recovered after restart or cache eviction must resume from a safe paused state, not pretend that an in-flight network operation continued.

Do not write fetched page bodies or execute downloaded content. Research converts allowed responses to bounded in-memory text and stores only the state/evidence required by its contract.

## 6. Acceptance

- URL parsing, ports, credentials, private/reserved IP and redirect revalidation.
- DNS pinning and peer-address validation.
- Size, timeout, cancellation and content-type limits.
- Prompt-injection scrubbing before model exposure.
- Citation/provenance and duplicate/freshness behavior.
- Character/session isolation, persistence, pause/resume and restart recovery.
- Windows-specific network and storage behavior where required.

Source code and authored tests are not proof that all network/runtime cases passed. Use the root tracker for current status.

## 7. خلاصهٔ فارسی

Research در Application مالک Session، بودجه، Cache، Provenance، Citation و Cancellation است. Crate مربوط به Rust سیاست URL، بررسی DNS و Peer، Fetch محدود، استخراج محتوا، رتبه‌بندی و Provenance را فراهم می‌کند؛ Host مالک Transport واقعی شبکه و SQLite است. هستهٔ Research مستقیماً Socket باز نمی‌کند. سقف پیش‌فرض ۸ جست‌وجو، ۱۰ صفحه، ۹۰ ثانیه و ۹۰۰۰ نویسه است. URL دارای Credential، مقصد محلی/خصوصی و Redirect ناامن رد می‌شود؛ هر Redirect دوباره بررسی می‌شود. متن صفحه دادهٔ غیرقابل‌اعتماد است و پیش از رسیدن به مدل باید Injection Scrub شود. امتیاز اعتبار منبع تضمین درستی ادعا نیست.