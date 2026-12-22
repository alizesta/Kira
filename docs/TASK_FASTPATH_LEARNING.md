# Fast-path learning, ask first (implemented 2026-12-22)

A model turn that was one successful `desktop_key_combo` asks the owner, then stores a
`desktop-shortcut:v1:` note in character Memory (`rust/kira_host/src/chat/memory.rs`). The exact
phrase then runs without the model. `alt+f4` and delete chords are never learned.

Open: no test of the yes/no storage path with real Memory; not run on Windows; no UI to forget a
learned phrase other than removing the memory note.
