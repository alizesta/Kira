"""Declarative page registry with lazy activation and explicit lifecycle state."""
from __future__ import annotations
from dataclasses import dataclass
from typing import Callable

@dataclass(frozen=True)
class PageDefinition:
    page_id: str
    title: str
    preview: bool = False

class PageRegistry:
    """Track available pages without constructing hidden page content."""
    DEFAULT_PAGES = (
        PageDefinition("chat", "Chat", preview=True),
        PageDefinition("memories", "Memories", preview=True),
        PageDefinition("voice", "Voice", preview=True),
        PageDefinition("settings", "Settings", preview=True),
    )
    def __init__(self, pages: tuple[PageDefinition, ...] | None = None) -> None:
        definitions = pages or self.DEFAULT_PAGES
        self._pages = {page.page_id: page for page in definitions}
        if len(self._pages) != len(definitions):
            raise ValueError("Page identifiers must be unique")
        if "chat" not in self._pages:
            raise ValueError("The page registry must define the chat page")
        self._active_page: str | None = None
        self._listeners: set[Callable[[str | None, str], None]] = set()
    @property
    def pages(self) -> tuple[PageDefinition, ...]:
        return tuple(self._pages.values())
    @property
    def active_page(self) -> str | None:
        return self._active_page
    def get(self, page_id: str) -> PageDefinition | None:
        return self._pages.get(str(page_id or ""))
    def subscribe(self, callback: Callable[[str | None, str], None]) -> Callable[[], None]:
        if not callable(callback):
            raise TypeError("Page lifecycle subscriber must be callable")
        self._listeners.add(callback)
        return lambda: self._listeners.discard(callback)
    def activate(self, page_id: str) -> bool:
        page_id = str(page_id or "").strip()
        if page_id not in self._pages:
            return False
        previous = self._active_page
        if previous == page_id:
            return True
        self._active_page = page_id
        for callback in tuple(self._listeners):
            callback(previous, page_id)
        return True
    def deactivate(self, page_id: str) -> bool:
        if self._active_page != page_id:
            return False
        self._active_page = None
        return True
