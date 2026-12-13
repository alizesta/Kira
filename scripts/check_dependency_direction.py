#!/usr/bin/env python3
"""OPT-009: mechanical dependency-direction check (Cargo workspace + UI import graph).

Exit 0 = clean, 1 = violations, 2 = the check could not run (never a silent pass).
Rules live in scripts/dependency_rules.json; exceptions must be narrow, reasoned and
non-stale (an exception that no longer matches a violation is itself an error).
"""
import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent


def _cycles(graph):
    """Return one sorted node list per strongly connected component with a cycle."""
    index, low, on, stack, out = {}, {}, set(), [], []
    counter = [0]

    def visit(node):
        index[node] = low[node] = counter[0]
        counter[0] += 1
        stack.append(node)
        on.add(node)
        for nxt in graph.get(node, ()):
            if nxt not in index:
                visit(nxt)
                low[node] = min(low[node], low[nxt])
            elif nxt in on:
                low[node] = min(low[node], index[nxt])
        if low[node] == index[node]:
            comp = []
            while True:
                n = stack.pop()
                on.discard(n)
                comp.append(n)
                if n == node:
                    break
            if len(comp) > 1 or node in graph.get(node, ()):
                out.append(sorted(comp))

    sys.setrecursionlimit(10000)
    for n in sorted(graph):
        if n not in index:
            visit(n)
    return sorted(out)


def check_cargo(metadata, rules):
    cfg = rules["cargo"]
    errors = []
    layer_of = {c: layer for layer, crates in cfg["layers"].items() for c in crates}
    pkgs = metadata["packages"]
    names = [p["name"] for p in pkgs]
    dirs = [str(Path(p["manifest_path"]).parent) for p in pkgs]
    for name in sorted({n for n in names if names.count(n) > 1}):
        errors.append(f"duplicate ownership: package name '{name}' declared more than once")
    for d in sorted({x for x in dirs if dirs.count(x) > 1}):
        errors.append(f"duplicate ownership: manifest directory '{d}' declared more than once")
    workspace = set(names)
    for n in sorted(workspace - set(layer_of)):
        errors.append(f"unowned crate: '{n}' has no layer in dependency_rules.json")
    for n in sorted(set(layer_of) - workspace):
        errors.append(f"stale rule: layer lists '{n}', which is not a workspace package")

    graph, used_edge, used_ext = {n: set() for n in workspace}, set(), set()
    edge_ok = {(e["from"], e["to"]) for e in cfg["edge_exceptions"]}
    ext_ok = {(e["crate"], e["dependency"]) for e in cfg["external_exceptions"]}
    for e in cfg["edge_exceptions"] + cfg["external_exceptions"]:
        if not e.get("reason") or not e.get("task"):
            errors.append(f"exception without reason/task: {e}")
    for p in pkgs:
        src = p["name"]
        src_layer = layer_of.get(src)
        for dep in p["dependencies"]:
            dn = dep["name"]
            kind = dep.get("kind") or "normal"
            if dn in workspace:
                graph[src].add(dn)
                dst_layer = layer_of.get(dn)
                if src_layer and dst_layer and dst_layer not in cfg["allowed_dependency_layers"][src_layer]:
                    if (src, dn) in edge_ok:
                        used_edge.add((src, dn))
                    elif kind != "dev":
                        errors.append(f"forbidden edge: {src} ({src_layer}) -> {dn} ({dst_layer}) [{kind}]")
            elif kind != "dev":
                banned = cfg["forbidden_external_by_layer"].get(src_layer, [])
                if dn in banned:
                    if (src, dn) in ext_ok:
                        used_ext.add((src, dn))
                    else:
                        errors.append(f"forbidden external dependency: {src} ({src_layer}) -> {dn}")
    for s, d in sorted(edge_ok - used_edge):
        errors.append(f"stale exception: edge {s} -> {d} no longer violates a rule")
    for s, d in sorted(ext_ok - used_ext):
        errors.append(f"stale exception: external {s} -> {d} no longer violates a rule")
    for comp in _cycles(graph):
        errors.append("dependency cycle: " + " <-> ".join(comp))
    return errors


_IMPORT_RES = [
    re.compile(r"""(?:^|[;\s}])(?:import|export)\s+(?:(type)\s+)?(?:[^'"()]*?\s+from\s+)?['"]([^'"]+)['"]"""),
    re.compile(r"""\bimport\s*\(\s*['"]([^'"]+)['"]\s*\)"""),
    re.compile(r"""\brequire\s*\(\s*['"]([^'"]+)['"]\s*\)"""),
]


def _specifiers(text):
    """Return (specifier, type_only). Type-only imports are erased at build time."""
    found = []
    for m in _IMPORT_RES[0].finditer(text):
        found.append((m.group(2), bool(m.group(1))))
    for rx in _IMPORT_RES[1:]:
        found += [(m.group(1), False) for m in rx.finditer(text)]
    return found


def _resolve(importer, spec, files):
    base = Path(os.path.normpath(importer.parent / spec))
    cands = [base]
    for ext in (".js", ".jsx", ".mjs", ".ts", ".tsx"):
        cands.append(Path(str(base) + ext))
        cands.append(base / f"index{ext}")
    for c in cands:
        if c in files:
            return c
    return None


def check_ui(root, rules):
    cfg = rules["ui"]
    root = Path(root)
    exts = set(cfg["extensions"])
    ignore = set(cfg["ignore_dirs"])
    test_rx = re.compile(cfg["test_file_pattern"])
    spec_rx = [re.compile(p) for p in cfg["native_specifier_patterns"]]
    token_rx = [re.compile(p) for p in cfg["native_token_patterns"]]
    allowed = tuple(cfg["native_allowed_path_prefixes"])
    errors, files = [], {}
    for r in cfg["roots"]:
        base = root / r
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*")):
            if path.is_file() and path.suffix in exts and not (set(path.relative_to(root).parts) & ignore):
                files[path.relative_to(root)] = path
    if not files:
        return ["no UI sources found under configured roots"]
    rel = lambda p: p.as_posix()
    graph = {rel(p): set() for p in files}
    native_ok = {(e["path"], e["token"]) for e in cfg["native_exceptions"]}
    for e in cfg["native_exceptions"]:
        if not e.get("reason") or not e.get("task"):
            errors.append(f"exception without reason/task: {e}")
    used = set()
    fileset = set(files)
    # Resolve bare imports against the actual workspace package manifests. The
    # package.json graph alone misses source imports whose dependency declaration
    # was accidentally removed (or whose dependency exists only at the root).
    pkg_names, package_dirs = {}, {}
    for pj in sorted((root / "ui").glob("**/package.json")):
        if set(pj.relative_to(root).parts) & ignore:
            continue
        data = json.loads(pj.read_text(encoding="utf-8"))
        name = data.get("name")
        if name:
            pkg_names[name] = data
            package_dirs[pj.parent.relative_to(root)] = name

    def package_owner(relpath):
        parts = relpath.parts
        matches = [(len(directory.parts), name) for directory, name in package_dirs.items()
                   if parts[:len(directory.parts)] == directory.parts]
        return max(matches)[1] if matches else None

    for relp, full in sorted(files.items()):
        rp = rel(relp)
        text = full.read_text(encoding="utf-8", errors="replace")
        is_test = bool(test_rx.search(rp))
        specs = _specifiers(text)
        owner = package_owner(relp)
        if owner:
            manifest = pkg_names[owner]
            declared = set(manifest.get("dependencies", {})) | set(manifest.get("peerDependencies", {})) | set(manifest.get("optionalDependencies", {}))
            if is_test:
                declared |= set(manifest.get("devDependencies", {}))
            for spec, _ in specs:
                if spec.startswith((".", "/", "#")):
                    continue
                package_name = "/".join(spec.split("/")[:2]) if spec.startswith("@") else spec.split("/")[0]
                if package_name in pkg_names and package_name != owner and package_name not in declared:
                    errors.append(f"undeclared workspace dependency: {rp} imports {package_name}, but {owner} does not declare it")
        hits = []
        for s, _ in specs:
            if any(rx.search(s) for rx in spec_rx):
                hits.append(s)
        for rx in token_rx:
            if rx.search(text):
                hits.append(rx.pattern)
        for h in sorted(set(hits)):
            if rp.startswith(allowed) or is_test:
                continue
            if (rp, h) in native_ok:
                used.add((rp, h))
            else:
                errors.append(f"unsupported platform import: {rp} uses '{h}' outside the platform adapter")
        for s, type_only in specs:
            if s.startswith(".") and not type_only:
                target = _resolve(relp, s, fileset)
                if target is None:
                    continue
                tp = rel(target)
                graph[rp].add(tp)
                for rule in cfg["path_import_rules"]:
                    if "target" in rule and tp == rule["target"] and rp not in rule["allowed_importers"]:
                        errors.append(f"{rule['name']}: {rp} imports {tp}")
                    if "importer_prefix" in rule and rp.startswith(rule["importer_prefix"]) and tp.startswith(rule["forbidden_target_prefix"]):
                        errors.append(f"{rule['name']}: {rp} imports {tp}")
    for p, t in sorted(native_ok - used):
        errors.append(f"stale exception: {p} no longer uses '{t}' outside the platform adapter")
    cyc_ok = {tuple(c) for c in cfg["cycle_exceptions"]}
    for comp in _cycles(graph):
        if tuple(comp) not in cyc_ok:
            errors.append("import cycle: " + " <-> ".join(comp))
    # package-level graph from package.json
    pkg_graph, pkg_names = {}, {}
    for pj in sorted((root / "ui").glob("**/package.json")):
        if set(pj.relative_to(root).parts) & ignore:
            continue
        data = json.loads(pj.read_text(encoding="utf-8"))
        if data.get("name"):
            pkg_names[data["name"]] = data
    for name, data in pkg_names.items():
        deps = {**data.get("dependencies", {}), **data.get("peerDependencies", {})}
        pkg_graph[name] = {d for d in deps if d in pkg_names and d != name}
    for comp in _cycles(pkg_graph):
        errors.append("package cycle: " + " <-> ".join(comp))
    return errors


def _cargo_metadata(repo):
    try:
        out = subprocess.run(
            ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"],
            cwd=repo / "rust", capture_output=True, text=True, check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError) as exc:
        raise RuntimeError(f"cannot read Cargo metadata: {exc}") from exc
    return json.loads(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--repo", default=str(REPO))
    ap.add_argument("--rules")
    ap.add_argument("--metadata-file", help="use a saved `cargo metadata --no-deps` JSON file")
    ap.add_argument("--skip-cargo", action="store_true")
    ap.add_argument("--skip-ui", action="store_true")
    a = ap.parse_args(argv)
    repo = Path(a.repo)
    rules = json.loads(Path(a.rules or repo / "scripts" / "dependency_rules.json").read_text(encoding="utf-8"))
    errors = []
    try:
        if not a.skip_cargo:
            meta = json.loads(Path(a.metadata_file).read_text()) if a.metadata_file else _cargo_metadata(repo)
            errors += check_cargo(meta, rules)
        if not a.skip_ui:
            errors += check_ui(repo, rules)
    except RuntimeError as exc:
        print(f"dependency-direction: cannot run: {exc}", file=sys.stderr)
        return 2
    for e in errors:
        print(f"VIOLATION: {e}")
    print(f"dependency-direction: {'FAIL' if errors else 'OK'} ({len(errors)} violation(s))")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
