"""HNS-175: file postconditions are checked on disk, and a tool that lied is not reported as done."""
import pytest
from types import SimpleNamespace

pytest.importorskip("kira_harness_core")

from tests._open_tmp import open_tmp  # noqa: F401
from kira.harness.dispatcher import Dispatcher
from kira.harness.verifiers import file_verifiers
from kira.tools.access import PathPolicy
from kira.tools.registry import ACTION, OK, ToolResult


@pytest.fixture()
def env(open_tmp):
    docs = open_tmp / "docs"
    docs.mkdir()
    policy = PathPolicy({"tools_allowed_paths": [str(docs)]}, open_tmp / "data", open_tmp / "program")
    return docs, policy, file_verifiers(policy)


def test_checks_look_at_the_disk(env):
    docs, _, v = env
    folder, note, gone = docs / "new", docs / "n.txt", docs / "gone.txt"
    assert not v["make_folder"]({"path": str(folder)}, None)
    folder.mkdir()
    assert v["make_folder"]({"path": str(folder)}, None)
    assert not v["create_file"]({"path": str(note), "content": "hi"}, None)
    note.write_text("hi")
    assert v["create_file"]({"path": str(note), "content": "hi"}, None)
    note.write_text("")
    assert not v["write_file"]({"path": str(note), "content": "hi"}, None)      # claimed content, empty file
    assert v["write_file"]({"path": str(note), "content": ""}, None)
    assert v["delete_file"]({"path": str(gone)}, None) and not v["delete_file"]({"path": str(note)}, None)
    assert v["move_file"]({"source": str(gone)}, None) and not v["move_file"]({"source": str(note)}, None)
    assert v["rename_item"]({"path": str(gone)}, None) and v["delete_folder"]({"path": str(docs / "x")}, None)


def test_unresolvable_or_outside_paths_never_verify(env, open_tmp):
    _, _, v = env
    outside = open_tmp / "outside.txt"
    outside.write_text("x")
    assert not v["create_file"]({"path": str(outside), "content": "x"}, None)
    assert not v["delete_file"]({"path": ""}, None) and not v["make_folder"]({}, None)


def test_dispatcher_does_not_report_a_lying_tool_as_done(env):
    docs, policy, v = env
    target = docs / "ghost.txt"
    registry = SimpleNamespace(access=None, execute=lambda name, args, confirmed=False: ToolResult(name, OK, "ساخته شد", args, level=ACTION))
    d = Dispatcher(registry, v)
    result = d.execute("create_file", {"path": str(target), "content": "hi"})
    assert result.status == "error" and "تأیید نشد" in result.text
    target.write_text("hi")
    assert d.execute("create_file", {"path": str(target), "content": "hi"}).status == "denied"   # no blind repeat after the failure


def test_append_and_copy_are_checked_on_disk(env):
    docs, _, v = env
    note = docs / "n.txt"
    note.write_text("hello\n", encoding="utf-8")
    assert not v["append_text"]({"path": str(note), "content": "world"}, None)
    note.write_text("hello\nworld\n", encoding="utf-8")
    assert v["append_text"]({"path": str(note), "content": "world"}, None)
    dest = docs / "dest"
    dest.mkdir()
    args = {"source": str(note), "destination_folder": str(dest)}
    assert not v["copy_item"](args, None)
    (dest / "n.txt").write_text("x")
    assert v["copy_item"](args, None)
    assert not v["copy_item"]({**args, "source": str(docs / "missing.txt")}, None)
