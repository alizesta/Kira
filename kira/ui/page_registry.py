"""Declarative page registry with explicit activation and deactivation lifecycle."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Callable


@dataclass(frozen=True)
class PageDefinition:
    page_id: str
    title: str
    preview: bool = False


PageLifecycleListener = Callable[[str | None, str | None], None]


class PageRegistry:
    """Track page availability without constructing hidden page content."""

    DEFAULT_PAGES = (
        PageDefinition("chat", "Chat", preview=False),
        PageDefinition("memories", "Memories", preview=False),
        PageDefinition("home", "Home", preview=False),
        PageDefinition("gallery", "Gallery", preview=False),
        PageDefinition("voice", "Voice", preview=False),
        PageDefinition("settings", "Settings", preview=False),
    )

    def __init__(self, pages: tuple[PageDefinition, ...] | None = None) -> None:
        definitions = pages or self.DEFAULT_PAGES
        self._pages = {page.page_id: page for page in definitions}
        if len(self._pages) != len(definitions):
            raise ValueError("Page identifiers must be unique")
        if "chat" not in self._pages:
            raise ValueError("The page registry must define the chat page")
        self._active_page: str | None = None
        self._listeners: set[PageLifecycleListener] = set()

    @property
    def pages(self) -> tuple[PageDefinition, ...]:
        return tuple(self._pages.values())

    @property
    def active_page(self) -> str | None:
        return self._active_page

    def get(self, page_id: str) -> PageDefinition | None:
        return self._pages.get(str(page_id or ""))

    def subscribe(self, callback: PageLifecycleListener) -> Callable[[], None]:
        if not callable(callback):
            raise TypeError("Page lifecycle subscriber must be callable")
        self._listeners.add(callback)
        return lambda: self._listeners.discard(callback)

    def _notify(self, previous: str | None, current: str | None) -> None:
        for callback in tuple(self._listeners):
            callback(previous, current)

    def activate(self, page_id: str) -> bool:
        page_id = str(page_id or "").strip()
        if page_id not in self._pages:
            return False
        previous = self._active_page
        if previous == page_id:
            return True
        self._active_page = page_id
        self._notify(previous, page_id)
        return True

    def deactivate(self, page_id: str) -> bool:
        if self._active_page != page_id:
            return False
        self._active_page = None
        self._notify(page_id, None)
        return True
