import re, pathlib
p = pathlib.Path("PROJECT_TRACKER.md")
s = p.read_text(encoding="utf-8")

RULES = """## Status semantics

`[ ]` open · `[~]` claimed (owner + date) · `[!]` blocked (reason + next step) · `[a]` owner-waived, not verified · `[x]` done: implemented, tests actually run, evidence recorded.

## Non-negotiable engineering rules

- Read [AGENTS.md](AGENTS.md) first.
- **Claim before work:** mark the task `[~]` with name and date and push only that change. Never take another agent's task. Tick it here when done; no separate handoff file.

1. Work on `new-main`, never `main`; check HEAD before writing and preserve concurrent work.
2. No GitHub Actions unless the owner asks; report what could not be run.
3. Keep behavior and user data; no destructive migration without tested backup and rollback.
4. One composition root, Runtime, command registry, event authority and owner per store; no duplicates or dead paths.
5. Domain code stays free of React, Tauri, OS, database and SDK details; UI holds no domain policy or credentials.
6. Thin native commands, least privilege, validation at the Core boundary.
7. Typed errors; no production `unwrap()`/`expect()` or silent fallbacks.
8. Long operations are cancellable, deadline-bound and size-bounded.
9. Profile before optimizing. Add crates or processes only with evidence.
10. Record tests run, limitations and rollback for each task.

"""

a = s.index("## Status semantics"); b = s.index("## 10/10 acceptance scorecard")
old_rules = s[a:b]
s = s[:a] + RULES + s[b:]

# split into blocks at every ## / ### heading
blocks = re.split(r"(?m)^(?=#{2,3} )", s)
keep, arch, done = [], ["## Previous rules (full text)\n\n" + old_rules], []
TASK = re.compile(r"(?m)^- \[x\] .*\n(?:[ \t]+.*\n)*")
for blk in blocks:
    head = blk.split("\n", 1)[0]
    if re.match(r"### 20\d\d-", head) or head.startswith(("## Triage", "## Historical status")):
        arch.append(blk); continue
    found = TASK.findall(blk)
    if found:
        for t in found:
            m = re.search(r"(OPT|SEC|KRP)-\d+", t)
            if m: done.append(m[0])
        arch.append(head + "\n\n" + "".join(found) + "\n")
        blk = TASK.sub("", blk)
        if not re.search(r"(?m)^- \[.\] ", blk):
            arch.append(blk); continue
    keep.append(blk)
assert done, "no completed tasks found"
s = "".join(keep)
s = "\n".join(l for l in s.split("\n") if not ((m := re.match(r"\|\s*\d+\s*\|\s*((?:OPT|SEC)-\d+)\s*\|", l)) and m[1] in done))
name = "docs/PROJECT_TRACKER_COMPLETED_2026-12-16.md"
note = f"> Completed tasks and past execution log: [{name}]({name}). Done IDs: {', '.join(sorted(set(done)))}.\n\n"
s = s.replace("## Status semantics", note + "## Status semantics", 1)
s = re.sub(r"(?m)^## Execution log\s*$", "## Execution log\n\nAdd short entries here; move them to docs when the task is done.", s)
s = re.sub(r"\n{3,}", "\n\n", s)
out = pathlib.Path(name); assert not out.exists()
out.write_text("# Completed tasks and execution log (moved 2026-12-16)\n\n" + "".join(arch).replace("](docs/", "]("), encoding="utf-8")
p.write_text(s, encoding="utf-8")
assert not re.search(r"(?m)^- \[x\] ", s)
