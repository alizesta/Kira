//! OPT-009 mechanical dependency-direction check (Cargo workspace + UI import graph).
//! Rules live in `scripts/dependency_rules.json`; exceptions must be narrow, reasoned
//! and non-stale (an exception that no longer matches a violation is itself an error).
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

type Graph = BTreeMap<String, BTreeSet<String>>;

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// One sorted node list per strongly connected component that contains a cycle.
pub fn cycles(graph: &Graph) -> Vec<Vec<String>> {
    struct State<'a> {
        graph: &'a Graph,
        index: BTreeMap<String, usize>,
        low: BTreeMap<String, usize>,
        on: BTreeSet<String>,
        stack: Vec<String>,
        out: Vec<Vec<String>>,
        counter: usize,
    }
    fn visit(st: &mut State, node: &str) {
        st.index.insert(node.to_owned(), st.counter);
        st.low.insert(node.to_owned(), st.counter);
        st.counter += 1;
        st.stack.push(node.to_owned());
        st.on.insert(node.to_owned());
        let nexts: Vec<String> = st.graph.get(node).map(|s| s.iter().cloned().collect()).unwrap_or_default();
        for next in &nexts {
            if !st.index.contains_key(next) {
                visit(st, next);
                let low = st.low[node].min(st.low[next]);
                st.low.insert(node.to_owned(), low);
            } else if st.on.contains(next) {
                let low = st.low[node].min(st.index[next]);
                st.low.insert(node.to_owned(), low);
            }
        }
        if st.low[node] == st.index[node] {
            let mut comp = Vec::new();
            while let Some(n) = st.stack.pop() {
                st.on.remove(&n);
                let done = n == node;
                comp.push(n);
                if done {
                    break;
                }
            }
            let self_loop = st.graph.get(node).is_some_and(|s| s.contains(node));
            if comp.len() > 1 || self_loop {
                comp.sort();
                st.out.push(comp);
            }
        }
    }
    let mut st = State {
        graph, index: BTreeMap::new(), low: BTreeMap::new(), on: BTreeSet::new(),
        stack: Vec::new(), out: Vec::new(), counter: 0,
    };
    for node in graph.keys() {
        if !st.index.contains_key(node) {
            visit(&mut st, node);
        }
    }
    st.out.sort();
    st.out
}

fn missing_reason(exceptions: &[Value], errors: &mut Vec<String>) {
    for e in exceptions {
        if str_of(e, "reason").is_empty() || str_of(e, "task").is_empty() {
            errors.push(format!("exception without reason/task: {e}"));
        }
    }
}

/// Checks a `cargo metadata --no-deps` document against the cargo rules.
pub fn check_cargo(metadata: &Value, rules: &Value) -> Vec<String> {
    let cfg = &rules["cargo"];
    let mut errors = Vec::new();
    let mut layer_of: BTreeMap<String, String> = BTreeMap::new();
    if let Some(layers) = cfg["layers"].as_object() {
        for (layer, crates) in layers {
            for c in strings(crates) {
                layer_of.insert(c, layer.clone());
            }
        }
    }
    let pkgs = metadata["packages"].as_array().cloned().unwrap_or_default();
    let names: Vec<String> = pkgs.iter().map(|p| str_of(p, "name").to_owned()).collect();
    let dirs: Vec<String> = pkgs.iter().map(|p| {
        Path::new(str_of(p, "manifest_path")).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
    }).collect();
    let dup = |items: &[String]| -> BTreeSet<String> {
        items.iter().filter(|x| items.iter().filter(|y| y == x).count() > 1).cloned().collect()
    };
    for n in dup(&names) {
        errors.push(format!("duplicate ownership: package name '{n}' declared more than once"));
    }
    for d in dup(&dirs) {
        errors.push(format!("duplicate ownership: manifest directory '{d}' declared more than once"));
    }
    let workspace: BTreeSet<String> = names.iter().cloned().collect();
    for n in workspace.iter().filter(|n| !layer_of.contains_key(*n)) {
        errors.push(format!("unowned crate: '{n}' has no layer in dependency_rules.json"));
    }
    for n in layer_of.keys().filter(|n| !workspace.contains(*n)) {
        errors.push(format!("stale rule: layer lists '{n}', which is not a workspace package"));
    }
    let mut graph: Graph = workspace.iter().map(|n| (n.clone(), BTreeSet::new())).collect();
    let edge_exceptions = cfg["edge_exceptions"].as_array().cloned().unwrap_or_default();
    let external_exceptions = cfg["external_exceptions"].as_array().cloned().unwrap_or_default();
    let edge_ok: BTreeSet<(String, String)> = edge_exceptions.iter()
        .map(|e| (str_of(e, "from").to_owned(), str_of(e, "to").to_owned())).collect();
    let ext_ok: BTreeSet<(String, String)> = external_exceptions.iter()
        .map(|e| (str_of(e, "crate").to_owned(), str_of(e, "dependency").to_owned())).collect();
    missing_reason(&edge_exceptions, &mut errors);
    missing_reason(&external_exceptions, &mut errors);
    let (mut used_edge, mut used_ext) = (BTreeSet::new(), BTreeSet::new());
    for p in &pkgs {
        let src = str_of(p, "name").to_owned();
        let src_layer = layer_of.get(&src).cloned();
        for dep in p["dependencies"].as_array().cloned().unwrap_or_default() {
            let dn = str_of(&dep, "name").to_owned();
            let kind = dep.get("kind").and_then(Value::as_str).unwrap_or("normal");
            if workspace.contains(&dn) {
                graph.entry(src.clone()).or_default().insert(dn.clone());
                let dst_layer = layer_of.get(&dn);
                if let (Some(sl), Some(dl)) = (&src_layer, dst_layer) {
                    let allowed = strings(&cfg["allowed_dependency_layers"][sl.as_str()]);
                    if !allowed.contains(dl) {
                        if edge_ok.contains(&(src.clone(), dn.clone())) {
                            used_edge.insert((src.clone(), dn.clone()));
                        } else if kind != "dev" {
                            errors.push(format!("forbidden edge: {src} ({sl}) -> {dn} ({dl}) [{kind}]"));
                        }
                    }
                }
            } else if kind != "dev" {
                let banned = src_layer.as_deref()
                    .map(|l| strings(&cfg["forbidden_external_by_layer"][l])).unwrap_or_default();
                if banned.contains(&dn) {
                    if ext_ok.contains(&(src.clone(), dn.clone())) {
                        used_ext.insert((src.clone(), dn.clone()));
                    } else {
                        errors.push(format!(
                            "forbidden external dependency: {src} ({}) -> {dn}",
                            src_layer.as_deref().unwrap_or("")
                        ));
                    }
                }
            }
        }
    }
    for (s, d) in edge_ok.difference(&used_edge) {
        errors.push(format!("stale exception: edge {s} -> {d} no longer violates a rule"));
    }
    for (s, d) in ext_ok.difference(&used_ext) {
        errors.push(format!("stale exception: external {s} -> {d} no longer violates a rule"));
    }
    for comp in cycles(&graph) {
        errors.push(format!("dependency cycle: {}", comp.join(" <-> ")));
    }
    check_rust_sources(&pkgs, &layer_of, cfg, &mut errors);
    errors
}

/// Mechanical source-content guard (BUG-029/042): a layer may not reach around its ports to
/// concrete file, thread, network, Win32 or driver APIs. Exceptions are narrow, reasoned and
/// reported as stale once they no longer match.
fn check_rust_sources(pkgs: &[Value], layer_of: &BTreeMap<String, String>, cfg: &Value, errors: &mut Vec<String>) {
    let rules = &cfg["source_rules"];
    let Some(forbidden_layers) = rules["forbidden_by_layer"].as_object() else { return };
    if forbidden_layers.is_empty() {
        return;
    }
    let roots = strings(&rules["roots"]);
    let extensions = strings(&rules["extensions"]);
    let exceptions = rules["exceptions"].as_array().cloned().unwrap_or_default();
    missing_reason(&exceptions, errors);
    let mut used = BTreeSet::new();
    for p in pkgs {
        let Some(layer) = layer_of.get(str_of(p, "name")).cloned() else { continue };
        let patterns = forbidden_layers
            .get(layer.as_str())
            .map(strings)
            .unwrap_or_default();
        if patterns.is_empty() {
            continue;
        }
        let base = Path::new(str_of(p, "manifest_path"))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        if !base.is_dir() {
            continue;
        }
        let mut source_files = Vec::new();
        for root in &roots {
            let dir = base.join(root);
            if dir.is_dir() {
                walk(&dir, &mut source_files);
            }
        }
        for file in source_files {
            let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            if !extensions.is_empty() && !extensions.contains(&ext) {
                continue;
            }
            let Ok(relative) = file.strip_prefix(&base) else { continue };
            let relative = posix(relative);
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            for (line_index, line) in text.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                for pattern in &patterns {
                    if !line.contains(pattern.as_str()) {
                        continue;
                    }
                    let exception = exceptions.iter().find(|e| {
                        str_of(e, "crate") == str_of(p, "name")
                            && str_of(e, "pattern") == pattern
                            && (str_of(e, "file") == relative
                                || (!str_of(e, "file_prefix").is_empty()
                                    && relative.starts_with(str_of(e, "file_prefix"))))
                    });
                    if let Some(exception) = exception {
                        used.insert((
                            str_of(exception, "crate").to_owned(),
                            str_of(exception, "file").to_owned(),
                            str_of(exception, "file_prefix").to_owned(),
                            str_of(exception, "pattern").to_owned(),
                        ));
                    } else {
                        errors.push(format!(
                            "forbidden source dependency: {} ({}) {}:{} uses '{pattern}'",
                            str_of(p, "name"),
                            layer,
                            relative,
                            line_index + 1
                        ));
                    }
                }
            }
        }
    }
    for exception in &exceptions {
        let key = (
            str_of(exception, "crate").to_owned(),
            str_of(exception, "file").to_owned(),
            str_of(exception, "file_prefix").to_owned(),
            str_of(exception, "pattern").to_owned(),
        );
        if !used.contains(&key) {
            errors.push(format!(
                "stale source exception: {} {} uses '{}'",
                key.0, key.3, key.1
            ));
        }
    }
}

fn import_regexes() -> Result<[Regex; 3], String> {
    let build = |p: &str| Regex::new(p).map_err(|e| e.to_string());
    Ok([
        build(r#"(?:^|[;\s}])(?:import|export)\s+(?:(type)\s+)?(?:[^'"()]*?\s+from\s+)?['"]([^'"]+)['"]"#)?,
        build(r#"\bimport\s*\(\s*['"]([^'"]+)['"]\s*\)"#)?,
        build(r#"\brequire\s*\(\s*['"]([^'"]+)['"]\s*\)"#)?,
    ])
}

/// (specifier, type_only). Type-only imports are erased at build time.
fn specifiers(rx: &[Regex; 3], text: &str) -> Vec<(String, bool)> {
    let mut found = Vec::new();
    for m in rx[0].captures_iter(text) {
        found.push((m[2].to_owned(), m.get(1).is_some()));
    }
    for r in &rx[1..] {
        for m in r.captures_iter(text) {
            found.push((m[1].to_owned(), false));
        }
    }
    found
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => { out.pop(); }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn posix(path: &Path) -> String {
    path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

fn resolve(importer: &Path, spec: &str, files: &BTreeSet<String>) -> Option<String> {
    let base = normalize(&importer.parent().unwrap_or(Path::new("")).join(spec));
    let mut candidates = vec![posix(&base)];
    for ext in [".js", ".jsx", ".mjs", ".ts", ".tsx"] {
        candidates.push(format!("{}{ext}", posix(&base)));
        candidates.push(format!("{}/index{ext}", posix(&base)));
    }
    candidates.into_iter().find(|c| files.contains(c))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() { walk(&p, out) } else { out.push(p) }
    }
}

/// Checks the UI source tree under `root` against the ui rules.
pub fn check_ui(root: &Path, rules: &Value) -> Result<Vec<String>, String> {
    let cfg = &rules["ui"];
    let exts = strings(&cfg["extensions"]);
    let ignore: BTreeSet<String> = strings(&cfg["ignore_dirs"]).into_iter().collect();
    let re = |p: &str| Regex::new(p).map_err(|e| e.to_string());
    let test_rx = re(str_of(cfg, "test_file_pattern"))?;
    let spec_rx: Vec<Regex> = strings(&cfg["native_specifier_patterns"]).iter().map(|p| re(p)).collect::<Result<_, _>>()?;
    let token_rx: Vec<Regex> = strings(&cfg["native_token_patterns"]).iter().map(|p| re(p)).collect::<Result<_, _>>()?;
    let allowed = strings(&cfg["native_allowed_path_prefixes"]);
    let imports = import_regexes()?;
    let mut errors = Vec::new();
    let is_ignored = |rel: &Path| rel.components().any(|c| ignore.contains(&*c.as_os_str().to_string_lossy()));

    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    for r in strings(&cfg["roots"]) {
        let base = root.join(&r);
        if !base.is_dir() { continue; }
        let mut all = Vec::new();
        walk(&base, &mut all);
        for path in all {
            let Ok(rel) = path.strip_prefix(root) else { continue };
            let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            if exts.contains(&ext) && !is_ignored(rel) {
                files.insert(posix(rel), path.clone());
            }
        }
    }
    if files.is_empty() {
        return Ok(vec!["no UI sources found under configured roots".to_owned()]);
    }
    let mut graph: Graph = files.keys().map(|k| (k.clone(), BTreeSet::new())).collect();
    let native_exceptions = cfg["native_exceptions"].as_array().cloned().unwrap_or_default();
    let native_ok: BTreeSet<(String, String)> = native_exceptions.iter()
        .map(|e| (str_of(e, "path").to_owned(), str_of(e, "token").to_owned())).collect();
    missing_reason(&native_exceptions, &mut errors);
    let mut used = BTreeSet::new();
    let fileset: BTreeSet<String> = files.keys().cloned().collect();

    let mut pkg_names: BTreeMap<String, Value> = BTreeMap::new();
    let mut package_dirs: Vec<(Vec<String>, String)> = Vec::new();
    let mut manifests = Vec::new();
    walk(&root.join("ui"), &mut manifests);
    for pj in manifests.into_iter().filter(|p| p.file_name().is_some_and(|n| n == "package.json")) {
        let Ok(rel) = pj.strip_prefix(root) else { continue };
        if is_ignored(rel) { continue; }
        let text = std::fs::read_to_string(&pj).map_err(|e| format!("{}: {e}", pj.display()))?;
        let data: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", pj.display()))?;
        if let Some(name) = data.get("name").and_then(Value::as_str) {
            let dir: Vec<String> = rel.parent().unwrap_or(Path::new("")).components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            package_dirs.push((dir, name.to_owned()));
            pkg_names.insert(name.to_owned(), data.clone());
        }
    }
    let package_owner = |rel: &str| -> Option<String> {
        let parts: Vec<&str> = rel.split('/').collect();
        package_dirs.iter()
            .filter(|(dir, _)| parts.len() >= dir.len() && parts.iter().zip(dir).all(|(a, b)| a == b))
            .max_by_key(|(dir, _)| dir.len()).map(|(_, name)| name.clone())
    };
    let keys = |m: &Value, k: &str| -> BTreeSet<String> {
        m.get(k).and_then(Value::as_object).map(|o| o.keys().cloned().collect()).unwrap_or_default()
    };

    for (rp, full) in &files {
        let text = String::from_utf8_lossy(&std::fs::read(full).map_err(|e| format!("{}: {e}", full.display()))?).into_owned();
        let is_test = test_rx.is_match(rp);
        let specs = specifiers(&imports, &text);
        if let Some(owner) = package_owner(rp) {
            let manifest = &pkg_names[&owner];
            let mut declared = keys(manifest, "dependencies");
            declared.extend(keys(manifest, "peerDependencies"));
            declared.extend(keys(manifest, "optionalDependencies"));
            if is_test { declared.extend(keys(manifest, "devDependencies")); }
            for (spec, _) in &specs {
                if spec.starts_with(['.', '/', '#']) { continue; }
                let parts: Vec<&str> = spec.split('/').collect();
                let package_name = if spec.starts_with('@') { parts.iter().take(2).copied().collect::<Vec<_>>().join("/") } else { parts[0].to_owned() };
                if pkg_names.contains_key(&package_name) && package_name != owner && !declared.contains(&package_name) {
                    errors.push(format!("undeclared workspace dependency: {rp} imports {package_name}, but {owner} does not declare it"));
                }
            }
        }
        let mut hits: BTreeSet<String> = BTreeSet::new();
        for (s, _) in &specs {
            if spec_rx.iter().any(|rx| rx.is_match(s)) { hits.insert(s.clone()); }
        }
        for rx in &token_rx {
            if rx.is_match(&text) { hits.insert(rx.as_str().to_owned()); }
        }
        for h in hits {
            if allowed.iter().any(|a| rp.starts_with(a.as_str())) || is_test { continue; }
            if native_ok.contains(&(rp.clone(), h.clone())) {
                used.insert((rp.clone(), h));
            } else {
                errors.push(format!("unsupported platform import: {rp} uses '{h}' outside the platform adapter"));
            }
        }
        for (s, type_only) in &specs {
            if s.starts_with('.') && !type_only {
                let Some(tp) = resolve(Path::new(rp), s, &fileset) else { continue };
                graph.entry(rp.clone()).or_default().insert(tp.clone());
                for rule in cfg["path_import_rules"].as_array().cloned().unwrap_or_default() {
                    let name = str_of(&rule, "name");
                    if let Some(target) = rule.get("target").and_then(Value::as_str) {
                        if tp == target && !strings(&rule["allowed_importers"]).contains(rp) {
                            errors.push(format!("{name}: {rp} imports {tp}"));
                        }
                    }
                    if let Some(prefix) = rule.get("importer_prefix").and_then(Value::as_str) {
                        if rp.starts_with(prefix) && tp.starts_with(str_of(&rule, "forbidden_target_prefix")) {
                            errors.push(format!("{name}: {rp} imports {tp}"));
                        }
                    }
                }
            }
        }
    }
    for (p, t) in native_ok.difference(&used) {
        errors.push(format!("stale exception: {p} no longer uses '{t}' outside the platform adapter"));
    }
    let cyc_ok: BTreeSet<Vec<String>> = cfg["cycle_exceptions"].as_array().cloned().unwrap_or_default()
        .iter().map(strings).collect();
    for comp in cycles(&graph) {
        if !cyc_ok.contains(&comp) {
            errors.push(format!("import cycle: {}", comp.join(" <-> ")));
        }
    }
    let mut pkg_graph: Graph = BTreeMap::new();
    for (name, data) in &pkg_names {
        let mut deps = keys(data, "dependencies");
        deps.extend(keys(data, "peerDependencies"));
        pkg_graph.insert(name.clone(), deps.into_iter().filter(|d| pkg_names.contains_key(d) && d != name).collect());
    }
    for comp in cycles(&pkg_graph) {
        errors.push(format!("package cycle: {}", comp.join(" <-> ")));
    }
    Ok(errors)
}

fn cargo_metadata(repo: &Path) -> Result<Value, String> {
    let out = Command::new("cargo")
        .args(["metadata", "--offline", "--no-deps", "--format-version", "1"])
        .current_dir(repo.join("rust"))
        .output()
        .map_err(|e| format!("cannot read Cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!("cannot read Cargo metadata: {}", String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("cannot parse Cargo metadata: {e}"))
}

/// Runs both checks against a repository checkout.
pub fn run_repository_check(repo: &Path) -> Result<Vec<String>, String> {
    let rules_path = repo.join("scripts").join("dependency_rules.json");
    let rules: Value = serde_json::from_str(
        &std::fs::read_to_string(&rules_path).map_err(|e| format!("{}: {e}", rules_path.display()))?,
    ).map_err(|e| format!("{}: {e}", rules_path.display()))?;
    let mut errors = check_cargo(&cargo_metadata(repo)?, &rules);
    errors.extend(check_ui(repo, &rules)?);
    Ok(errors)
}
