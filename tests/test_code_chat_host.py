from __future__ import annotations

from types import SimpleNamespace

from PySide6.QtCore import QObject

from kira.ui.components.code_chat_host import CodeChatHost


class _SessionController:
    def __init__(self):
        self.rows = []

    def add_chat(self, kind, text):
        self.rows.append((kind, text))
        return len(self.rows)


class _Context:
    def __init__(self):
        self.session = _SessionController()
        self.services = SimpleNamespace(settings={}, tool_agent=object())
        self.state = SimpleNamespace(sessions={}, cur=None, front=None, _closing=False)
        self.views = SimpleNamespace(status=None, gen_stop_btn=None, kode_activity=None)

    def require_peer(self, name):
        assert name == "session"
        return self.session


def test_kode_host_forwards_safe_plain_output_to_webshell() -> None:
    context = _Context()
    parent = QObject()
    host = CodeChatHost(context, parent)
    assert host.widget is parent
    assert host.settings is context.services.settings
    host.cur = "active-session"
    assert context.state.cur == "active-session"
    received = []
    host.web_output.connect(lambda role, text: received.append((role, text)))

    host.add_chat("system", "Choose a project folder.")
    host.publish_code_output(
        "assistant",
        "<section><strong>Patch prepared</strong><br><pre>def answer():\n    return 42</pre></section>",
    )

    assert context.session.rows == [("system", "Choose a project folder.")]
    assert received[0] == ("system", "Choose a project folder.")
    assert received[1][0] == "assistant"
    assert "Patch prepared" in received[1][1]
    assert "def answer():" in received[1][1]
    assert "<section>" not in received[1][1]
