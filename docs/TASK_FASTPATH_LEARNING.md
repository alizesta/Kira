# Task: fast-path learning, ask first (approved by owner, not implemented)

Goal: a phrase that went to the model and ended in one action runs locally next time.

- Trigger: a model turn in `rust/kira_host/src/chat/worker.rs` whose only tool exchange is one
  successful `desktop_key_combo`.
- Ask the owner through the existing turn approver ("learn this phrase?"). Standing access must
  NOT auto-answer this question.
- Store through character Memory, like the desktop app alias notes (`chat/memory.rs`,
  `chat/desktop_alias.rs`), with its own note prefix. No new store (AGENTS.md section 3).
- Replay: exact normalized phrase only; conflicting notes resolve to nothing; the replayed call
  still goes through the normal authorizer.
- Never learn `desktop_type_text`, app close, coordinates or multi-step turns.
- Tests: stored only on yes; conflict is ignored; replay does not call the model.
