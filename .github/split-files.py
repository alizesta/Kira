"""Mechanical split of three oversized files: code is moved, not changed."""
import pathlib, re

def read(p): return pathlib.Path(p).read_text(encoding="utf-8")
def write(p, s):
    pathlib.Path(p).parent.mkdir(exist_ok=True)
    pathlib.Path(p).write_text(s, encoding="utf-8")

def cut(lines, start, end):
    a = next(i for i, l in enumerate(lines) if l.startswith(start))
    b = next(i for i, l in enumerate(lines) if i > a and l.startswith(end))
    # Doc comments and attributes travel with the item below them.
    while lines[a - 1].startswith(("///", "#[")): a -= 1
    while lines[b - 1].startswith(("///", "#[")): b -= 1
    return a, b

def widen(lines):
    """Methods and fields of moved types stay reachable from the parent and its tests."""
    kind, out = None, []
    for l in lines:
        if re.match(r"^impl\b", l) and " for " not in l: kind = "impl"
        elif re.match(r"^(pub(\([a-z]+\))? )?(pub\(super\) )?struct\b", l) and l.endswith("{"): kind = "struct"
        elif l == "}" or re.match(r"^\S", l) and not l.startswith(("#", "//")): kind = None
        if kind == "impl": l = re.sub(r"^    ((?:const |async )?fn )", r"    pub(super) \1", l)
        if kind == "struct": l = re.sub(r"^    ([a-z_]+: )", r"    pub(super) \1", l)
        out.append(l)
    return out

def split_rust(parent, child, start, end, header):
    lines = read(parent).split("\n")
    a, b = cut(lines, start, end)
    body = [re.sub(r"^(async fn|fn|struct|enum|const|static|type|trait)\b", r"pub(super) \1", l) for l in lines[a:b]]
    body = widen(body)
    write(str(pathlib.Path(parent).with_suffix("")) + "/" + child + ".rs",
          header + "\nuse super::*;\n\n" + "\n".join(body).rstrip() + "\n")
    lines[a:b] = ["mod %s;" % child, "#[allow(unused_imports)]", "pub use %s::*;" % child, ""]
    write(parent, "\n".join(lines))

h = "rust/kira_host/src/"
split_rust(h + "chat_tools.rs", "diagnostics", "const DIAGNOSTICS_BACKEND", "mod observation_cancellation_tests",
           "//! Runtime diagnostics tools: Kira's read-only view of her logs, health and telemetry.")
split_rust(h + "settings_runtime.rs", "repository", "fn version_of", "pub struct RetiredLegacySecretStore",
           "//! The settings file on disk: atomic writes, verified backups and pruning.")

ws = "ui/src/chat/ChatWorkspace.jsx"
lines = read(ws).split("\n")
a, b = cut(lines, "const EMOJI_RUN", "export default function ChatWorkspace")
head, body = lines[:a], lines[a:b]
names, out = [], []
for l in body:
    m = re.match(r"^(?:async )?(?:function|const) (\w+)", l)
    if m:
        names.append(m.group(1)); l = "export " + l
    out.append(l)
write("ui/src/chat/message-list.jsx", "// Transcript rendering and attachment helpers for ChatWorkspace.\n" + "\n".join(head).rstrip() + "\n\n" + "\n".join(out).rstrip() + "\n")
rest = "\n".join(head + lines[b:])
used = [n for n in names if re.search(r"\b%s\b" % n, "\n".join(lines[b:]))]
at = rest.index("export default function ChatWorkspace")
rest = rest[:at].rstrip() + '\nimport { %s } from "./message-list.jsx";\n\n' % ", ".join(used) + rest[at:]
write(ws, rest)
