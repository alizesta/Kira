"""Application-service facade for the typed settings catalogue and store."""
from __future__ import annotations

from collections.abc import MutableMapping
from typing import Any, Callable

from ..settings_store import SettingsStore


class SettingsApplicationService:
    """Expose validated settings operations without leaking mutable Core state."""

    def __init__(
        self,
        settings: MutableMapping[str, Any],
        *,
        save_callback: Callable[[dict[str, Any]], Any] | None = None,
        changed_callback: Callable[[str, str | None, str], Any] | None = None,
    ) -> None:
        self.store = SettingsStore(
            settings,
            save=save_callback,
            on_changed=changed_callback,
        )

    @property
    def settings_keys(self) -> tuple[str, ...]:
        return tuple(item["key"] for item in self.store.catalog() if not item["sensitive"])

    def subscribe_changes(self, callback: Callable[[str, str | None, str], Any]) -> Callable[[], None]:
        return self.store.subscribe_changes(callback)

    def catalog(self) -> list[dict[str, Any]]:
        return self.store.catalog()

    def search(self, query: str, *, limit: int = 50) -> list[dict[str, Any]]:
        return self.store.search(query, limit=limit)

    def read(self, keys: list[str], character_id: str | None = None) -> dict[str, Any]:
        return self.store.get_many(keys, character_id=character_id)

    def write(self, key: str, value: Any, character_id: str | None = None) -> dict[str, Any]:
        return self.store.set(key, value, character_id=character_id)

    def write_secret(self, secret_key: str, provider_id: str | None, value: str) -> dict[str, Any]:
        return self.store.set_secret(secret_key, value, provider_id=provider_id)

    def reset(
        self,
        *,
        key: str | None = None,
        group: str | None = None,
        character_id: str | None = None,
    ) -> dict[str, Any]:
        return self.store.reset(key=key, group=group, character_id=character_id)

    def persist_external_mutation(self) -> None:
        """Save mutations performed by existing Core services on the shared settings mapping."""
        self.store.persist_external_mutation()

    def export(self) -> dict[str, Any]:
        return self.store.export()
