"""HNS-027R: the Rust path rules must agree with the original Python rules, including adversarial names."""
import os
import random

import pytest

from kira.tools import access
from kira.tools.access import PathPolicy, SENSITIVE_NAME_RX

core = pytest.importorskip("kira_harness_core")
if not hasattr(core, "path_blocked"):
    pytest.skip("native core built without path rules", allow_module_level=True)

PIECES = ["pass", "word", "passwd", "api", "key", "private", "seed", "phrase", "recovery", "code", "credential", "secret", "_", "-", " ",
          ".pem", ".kdbx", ".env", ".", "id_rsa", "ID_", "Cookie", "cookies", ".sqlite", "login data", "s", "\u017f", "\u0131", "K", "a", "b",
          "x", "\u0631\u0645\u0632", "\u0639\u0628\u0648\u0631", "\u0648\u0631\u0648\u062f", "\u067e\u0633\u0648\u0631\u062f", "\x1f", "\t", "\u00a0",
          "\n", "\r", "e", "n", "v", "Local State", "wallet.dat", ".npmrc", "\u0130"]


def test_sensitive_name_matches_python_regex():
    rng = random.Random(1234)
    for _ in range(40000):
        name = "".join(rng.choice(PIECES) for _ in range(rng.randint(1, 6)))
        assert core.sensitive_name(name) == bool(SENSITIVE_NAME_RX.search(name)), repr(name)


def test_path_decisions_match_python(tmp_path, monkeypatch):
    docs = tmp_path / "docs"
    for sub in ["a", "secrets", ".ssh/keys", "ok/deep", "id_rsa", "My Passwords"]:
        (docs / sub).mkdir(parents=True, exist_ok=True)
    data = tmp_path / "kira_data"
    data.mkdir()
    policy = PathPolicy({"tools_allowed_paths": [str(docs)]}, data, tmp_path / "program")
    candidates = [docs / "a" / "n.txt", docs / "secrets" / "x", docs / ".ssh" / "keys" / "k", docs / "ok" / "deep" / "f.pem",
                  docs / "id_rsa" / "x", docs / "My Passwords" / "n", data / "db", tmp_path / "outside.txt", docs / "ok" / "api-key.txt"]
    results = []
    for use_native in (True, False):
        monkeypatch.setattr(access, "_core", (lambda: core) if use_native else (lambda: None))
        row = []
        for path in candidates:
            row.append((policy.is_allowed(path), policy._root_of(access._norm(path)), policy.blocked_reason(access._norm(path), policy._root_of(access._norm(path)))))
        results.append(row)
    assert results[0] == results[1]
    assert not any(allowed for allowed, *_ in results[0][1:8]) and results[0][0][0] is True


def test_inside_agrees_for_siblings_and_prefixes():
    for path, root in [("/a/b/c", "/a/b"), ("/a/bc", "/a/b"), ("/a/b", "/a/b"), ("/a", "/a/b"), ("/", "/"), ("/a/b/c", "/")]:
        assert core.path_inside(path, root) == (os.path.commonpath([path, root]) == root), (path, root)
