"""Fixture tests for scripts/check_dependency_direction.py (OPT-009)."""
import copy
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import check_dependency_direction as chk  # noqa: E402

RULES = {
    "cargo": {
        "layers": {"kernel": ["core"], "domain": ["chat"], "application": ["app"], "adapter": ["prov"], "composition": ["host"]},
        "allowed_dependency_layers": {
            "kernel": ["kernel"], "domain": ["kernel", "domain"],
            "application": ["kernel", "domain", "application"],
            "adapter": ["kernel", "domain", "adapter"],
            "composition": ["kernel", "domain", "application", "adapter", "composition"],
        },
        "forbidden_external_by_layer": {"kernel": ["rusqlite"], "domain": ["rusqlite"], "application": ["rusqlite"]},
        "edge_exceptions": [], "external_exceptions": [],
    },
    "ui": {
        "roots": ["ui/src", "ui/packages"], "ignore_dirs": ["node_modules"],
        "extensions": [".js", ".jsx", ".ts", ".tsx"], "test_file_pattern": "\\.test\\.[jt]sx?$",
        "native_specifier_patterns": ["^@tauri-apps/", "^node:"], "native_token_patterns": ["__TAURI__"],
        "native_allowed_path_prefixes": ["ui/src/platform/", "ui/src/bridge/tauri-ipc.js"],
        "path_import_rules": [
            {"name": "tauri-ipc-only-via-call", "target": "ui/src/bridge/tauri-ipc.js", "allowed_importers": ["ui/src/bridge/call.js"]},
            {"name": "packages-never-import-app", "importer_prefix": "ui/packages/", "forbidden_target_prefix": "ui/src/"},
        ],
        "native_exceptions": [], "cycle_exceptions": [],
    },
}


def pkg(name, deps=(), kinds=None):
    kinds = kinds or {}
    return {"name": name, "manifest_path": f"/w/{name}/Cargo.toml",
            "dependencies": [{"name": d, "kind": kinds.get(d)} for d in deps]}


def cargo(packages, rules=RULES):
    return chk.check_cargo({"packages": packages}, rules)


class CargoTests(unittest.TestCase):
    def test_clean_graph_passes(self):
        self.assertEqual(cargo([pkg("core"), pkg("chat", ["core"]), pkg("app", ["chat"]), pkg("prov", ["chat"]), pkg("host", ["app", "prov"])]), [])

    def test_inward_violation_fails(self):
        errs = cargo([pkg("core", ["chat"]), pkg("chat"), pkg("app"), pkg("prov"), pkg("host")])
        self.assertTrue(any("forbidden edge: core (kernel) -> chat" in e for e in errs))

    def test_domain_must_not_depend_on_adapter_or_host(self):
        errs = cargo([pkg("core"), pkg("chat", ["prov", "host"]), pkg("app"), pkg("prov"), pkg("host")])
        self.assertEqual(sum("forbidden edge" in e for e in errs), 2)

    def test_cycle_fails(self):
        r = copy.deepcopy(RULES)
        r["cargo"]["layers"]["domain"] = ["chat", "chat2"]
        errs = cargo([pkg("core"), pkg("chat", ["chat2"]), pkg("chat2", ["chat"]), pkg("app"), pkg("prov"), pkg("host")], r)
        self.assertTrue(any(e.startswith("dependency cycle") for e in errs))

    def test_forbidden_external_and_dev_exemption(self):
        errs = cargo([pkg("core", ["rusqlite"]), pkg("chat", ["rusqlite"], {"rusqlite": "dev"}), pkg("app"), pkg("prov"), pkg("host")])
        self.assertEqual([e for e in errs if "forbidden external" in e], ["forbidden external dependency: core (kernel) -> rusqlite"])

    def test_unowned_duplicate_and_stale(self):
        dup = pkg("core"); dup2 = pkg("core")
        errs = cargo([dup, dup2, pkg("chat"), pkg("app"), pkg("prov"), pkg("host"), pkg("rogue")])
        self.assertTrue(any("duplicate ownership: package name 'core'" in e for e in errs))
        self.assertTrue(any("unowned crate: 'rogue'" in e for e in errs))

    def test_exception_must_match_and_have_reason(self):
        r = copy.deepcopy(RULES)
        r["cargo"]["external_exceptions"] = [{"crate": "core", "dependency": "rusqlite", "reason": "legacy", "task": "OPT-007"}]
        ok = cargo([pkg("core", ["rusqlite"]), pkg("chat"), pkg("app"), pkg("prov"), pkg("host")], r)
        self.assertEqual(ok, [])
        stale = cargo([pkg("core"), pkg("chat"), pkg("app"), pkg("prov"), pkg("host")], r)
        self.assertTrue(any("stale exception" in e for e in stale))
        r["cargo"]["external_exceptions"][0].pop("reason")
        bad = cargo([pkg("core", ["rusqlite"]), pkg("chat"), pkg("app"), pkg("prov"), pkg("host")], r)
        self.assertTrue(any("without reason/task" in e for e in bad))


class UiTests(unittest.TestCase):
    def make(self, files, pkgs=None):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        for rel, text in files.items():
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text, encoding="utf-8")
        for rel, data in (pkgs or {}).items():
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(json.dumps(data), encoding="utf-8")
        return root

    def test_clean_ui_passes(self):
        root = self.make({
            "ui/src/pages/A.jsx": 'import { call } from "../bridge/call.js";\n',
            "ui/src/bridge/call.js": 'export * from "./tauri-ipc.js";\n',
            "ui/src/bridge/tauri-ipc.js": 'import { invoke } from "@tauri-apps/api/core";\n',
        })
        self.assertEqual(chk.check_ui(root, RULES), [])

    def test_native_import_outside_adapter_fails(self):
        root = self.make({"ui/src/pages/A.jsx": 'import { invoke } from "@tauri-apps/api/core";\nconst w = window.__TAURI__;\n',
                          "ui/src/bridge/call.js": ""})
        errs = chk.check_ui(root, RULES)
        self.assertEqual(sum("unsupported platform import" in e for e in errs), 2)

    def test_tauri_ipc_direct_import_and_package_to_app_fail(self):
        root = self.make({
            "ui/src/pages/A.jsx": 'import x from "../bridge/tauri-ipc.js";\n',
            "ui/src/bridge/call.js": "", "ui/src/bridge/tauri-ipc.js": "",
            "ui/src/shared.js": "export const a = 1;\n",
            "ui/packages/p/src/i.js": 'import { a } from "../../../src/shared.js";\n',
        })
        errs = chk.check_ui(root, RULES)
        self.assertTrue(any(e.startswith("tauri-ipc-only-via-call") for e in errs))
        self.assertTrue(any(e.startswith("packages-never-import-app") for e in errs))

    def test_runtime_cycle_fails_but_type_only_import_is_ignored(self):
        root = self.make({"ui/src/a.js": 'import { b } from "./b.js";\n', "ui/src/b.js": 'import { a } from "./a.js";\n'})
        self.assertTrue(any(e.startswith("import cycle") for e in chk.check_ui(root, RULES)))
        root = self.make({"ui/src/a.ts": 'import { b } from "./b";\n', "ui/src/b.ts": 'import type { A } from "./a";\n'})
        self.assertEqual(chk.check_ui(root, RULES), [])

    def test_dynamic_import_is_seen_and_package_cycle_fails(self):
        root = self.make({"ui/src/a.js": 'const m = import("./b.js");\n', "ui/src/b.js": 'const n = import("./a.js");\n'},
                         {"ui/packages/x/package.json": {"name": "@k/x", "dependencies": {"@k/y": "1"}},
                          "ui/packages/y/package.json": {"name": "@k/y", "dependencies": {"@k/x": "1"}}})
        errs = chk.check_ui(root, RULES)
        self.assertTrue(any(e.startswith("import cycle") for e in errs))
        self.assertTrue(any(e.startswith("package cycle") for e in errs))

    def test_bare_workspace_import_must_be_declared_by_owning_package(self):
        files = {
            "ui/src/app.js": 'import { value } from "@workspace/feature";\\n',
            "ui/packages/feature/src/index.js": "export const value = 1;\\n",
        }
        packages = {
            "ui/package.json": {"name": "@workspace/app", "dependencies": {}},
            "ui/packages/feature/package.json": {"name": "@workspace/feature"},
        }
        root = self.make(files, packages)
        errs = chk.check_ui(root, RULES)
        self.assertTrue(any("undeclared workspace dependency" in e and "@workspace/feature" in e for e in errs))

        packages["ui/package.json"]["dependencies"]["@workspace/feature"] = "workspace:*"
        root = self.make(files, packages)
        self.assertEqual(chk.check_ui(root, RULES), [])

    def test_test_file_can_use_workspace_dev_dependency(self):
        files = {"ui/src/app.test.js": 'import { value } from "@workspace/feature";\\n'}
        packages = {
            "ui/package.json": {"name": "@workspace/app", "devDependencies": {"@workspace/feature": "workspace:*"}},
            "ui/packages/feature/package.json": {"name": "@workspace/feature"},
        }
        root = self.make(files, packages)
        self.assertEqual(chk.check_ui(root, RULES), [])

    def test_test_files_are_exempt_from_native_rule(self):
        root = self.make({"ui/src/pages/A.test.js": 'import fs from "node:fs";\n', "ui/src/pages/B.jsx": ""})
        self.assertEqual(chk.check_ui(root, RULES), [])


class RepositoryTest(unittest.TestCase):
    def test_actual_repository_passes(self):
        rules = json.loads((chk.REPO / "scripts" / "dependency_rules.json").read_text(encoding="utf-8"))
        errs = chk.check_ui(chk.REPO, rules)
        self.assertEqual(errs, [])


if __name__ == "__main__":
    unittest.main()
