"""Explicit host facade for Kode.

The coding workspace predates the controller split and talks to "the window". MainWindow is
now an empty Qt host, so this adapter exposes exactly the surface Kode uses
and routes each name to the state, view or controller that owns it today.
"""
from __future__ import annotations

from html.parser import HTMLParser

from PySide6.QtCore import QObject, Signal


_STATE = frozenset({"sessions", "cur", "front", "_closing"})
_VIEWS = frozenset({"status", "gen_stop_btn", "kode_activity"})
_SESSION = frozenset({"busy", "_voice_next"})
_CONTROLLERS = {
    "_as": "session",
    "accent": "session",
    "add_chat": "session",
    "set_status": "session",
    "save_message": "runtime",
    "finish_request": "runtime",
    "_send_next_pending": "runtime",
    "submit": "chat",
}


class _PlainTextExtractor(HTMLParser):
    """Convert Kode's locally generated rich output into safe plain text."""

    _BLOCKS = {"address", "article", "blockquote", "br", "div", "h1", "h2", "h3",
               "h4", "hr", "li", "ol", "p", "pre", "section", "table", "tr", "ul"}

    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.parts: list[str] = []

    def handle_starttag(self, tag: str, attrs) -> None:
        if tag.lower() in self._BLOCKS and self.parts and not self.parts[-1].endswith("\n"):
            self.parts.append("\n")

    def handle_endtag(self, tag: str) -> None:
        if tag.lower() in self._BLOCKS and self.parts and not self.parts[-1].endswith("\n"):
            self.parts.append("\n")

    def handle_data(self, data: str) -> None:
        self.parts.append(data)

    def text(self) -> str:
        value = "".join(self.parts)
        lines = [line.rstrip() for line in value.splitlines()]
        return "\n".join(lines).strip()


class CodeChatHost(QObject):
    """Expose the legacy Kode workflow to approved controllers and the WebShell event hub."""

    web_output = Signal(str, str)

    def __init__(self, context, widget_parent) -> None:
        super().__init__(widget_parent)
        # QObject's wrapped instance rejects object.__setattr__. Store these private
        # Python-side references directly, bypassing the legacy proxy __setattr__.
        self.__dict__["_context"] = context
        self.__dict__["_widget_parent"] = widget_parent

    @property
    def widget(self):
        return self._widget_parent

    @property
    def settings(self):
        return self._context.services.settings

    @property
    def tool_agent(self):
        # Kode must use the same command guard as the regular chat path.
        return self._context.services.tool_agent

    def add_chat(self, kind: str, text: str):
        result = self._context.require_peer("session").add_chat(kind, text)
        # The incoming user turn is already rendered optimistically by ChatWorkspace.
        if str(kind) != "user":
            self.web_output.emit(str(kind), str(text or ""))
        return result

    def publish_code_output(self, kind: str, markup: str) -> None:
        parser = _PlainTextExtractor()
        try:
            parser.feed(str(markup or ""))
            parser.close()
            rendered = parser.text()
        except (ValueError, AssertionError):
            rendered = str(markup or "")[:12000]
        if rendered:
            self.web_output.emit(str(kind), rendered[:12000])

    def __getattr__(self, name: str):
        ctx = self._context
        if name in _STATE:
            return getattr(ctx.state, name)
        if name in _VIEWS:
            return getattr(ctx.views, name)
        if name in _SESSION:
            return getattr(ctx.session, name)
        if name == "chat":
            return ctx.session.view
        feature = _CONTROLLERS.get(name)
        if feature is not None:
            return getattr(ctx.require_peer(feature), name)
        raise AttributeError(f"CodeChat host has no member {name!r}")

    def __setattr__(self, name: str, value) -> None:
        ctx = self._context
        if name in _STATE:
            setattr(ctx.state, name, value)
        elif name in _VIEWS:
            setattr(ctx.views, name, value)
        elif name in _SESSION:
            setattr(ctx.session, name, value)
        else:
            raise AttributeError(f"CodeChat host cannot set {name!r}")
