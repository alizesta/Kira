# Cross-domain contract (v1)

This contract is the only shared data vocabulary between the Rust emotion engine, Rust long-term-memory engine, and the Initiative application. It contains DTOs only; it imports no domain implementation.

## Data flows and ownership

| Flow | DTO | Producer / owner | Consumer | Fields and rules |
|---|---|---|---|---|
| Emotion → long-term memory, per message | `MessageAffect` | Emotion runtime owns classification-derived state labels, confidence and observation time; the chat persistence layer owns the stable `message_id` | Memory summary/ingestion | Character scope, message ID, timestamp, labels (≤16), confidence [0,1]. Memory may use labels as summary context but cannot reinterpret or mutate the source emotion state. |
| Emotion → Initiative | `EmotionProjection` | Emotion runtime owns dominant state, intensity, energy and last interaction time | Initiative policy | Read-only projection scoped to one character and an explicit observation time. Initiative cannot write emotion fields through this DTO. |
| Long-term memory → Initiative | `MemoryCandidate` | Memory engine owns candidate ID, kind, text, creation time and relevance score | Initiative policy | Candidate belongs to exactly one character. Initiative may select/exclude a candidate but cannot edit or persist it through this DTO. |
| Application → Initiative | `InitiativeContext` | Application composition layer owns evaluation time and joins same-character emotion projection with memory candidates | Initiative policy | All nested DTOs must use the same character ID and cannot be timestamped after evaluation time. |

All DTOs carry `contract_version = 1`, reject unknown JSON fields, validate finite non-negative timestamps and validate character scope. A version change requires an explicit migration or compatibility adapter; do not silently reinterpret old fields.

## Naming boundary

The existing emotion-aggregate records named `EmotionalMemory` are not records from the long-term-memory engine. Proposed terminology: rename those records to **AffectiveTrace** (interaction / character-emotion trace); reserve **LongTermMemory** for facts, moments, summaries and voice samples managed by `kira-memory-engine`. **Decision: rename deferred.** Keep the existing `EmotionalMemory` Rust type names and persisted JSON keys unchanged for this migration. A future rename must be a separate, owner-approved compatibility task with an explicit read-old/write-new migration; no implicit schema or serialized-key change is authorized here.

## Event and idempotency rules

1. Every mutation is scoped by a validated `CharacterId`; a producer must never infer or omit the character scope.
2. Every state-changing event carries an explicit, finite, non-negative event time. Consumers reject future/invalid values according to their domain clock policy; they do not substitute wall-clock time silently.
3. IDs are stable across retries. Emotion uses `event_id` because one logical transition can be delivered independently of its source chat row. Long-term memory uses `message_id` because ingestion is idempotent per durable chat message. These keys are intentionally not merged: one message may produce multiple distinct emotion events, and not every emotion event represents a chat message.
4. A duplicate key within its owning domain is a no-op. The key must be checked in the same transaction as the mutation/ledger update.
5. Invalid, stale, future, foreign-character or malformed input is rejected before mutation. Rejection leaves all state unchanged.
6. Cross-domain DTOs are immutable projections; consumers cannot write back into the producer's state. Any write is a new domain-owned command/event with its own stable ID.
7. A partial failure across domains is not treated as an atomic cross-database transaction. Producers persist their own event first; consumers use the stable ID for retry-safe delivery and record their own processing watermark.

## Implementation boundary

Shared definitions live in `kira-core::contracts`. Neither domain may import the other's modules. Python may orchestrate providers, chat-history reads and scheduling, but must pass these versioned DTO shapes at the boundary rather than inventing per-call dictionaries. The Python Initiative bridge is being migrated incrementally; legacy field names are retained until all consumers are switched.
