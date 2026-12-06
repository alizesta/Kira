"""Validated, character-aware settings access for application services."""
from __future__ import annotations

import math
from collections.abc import Callable, Mapping, MutableMapping
from copy import deepcopy
from numbers import Real
from typing import Any

from .settings_catalog import (
    SETTING_GROUPS,
    SETTING_SPECS,
    SettingSpec,
    exportable_settings,
    resolve_setting_spec,
)
from .settings_schema import DEFAULTS


class SettingsStoreError(ValueError):
    """A settings request is unknown, invalid or outside its declared scope."""


def _read_path(source: Mapping[str, Any], key: str, default: Any = None) -> Any:
    current: Any = source
    for part in key.split("."):
        if not isinstance(current, Mapping) or part not in current:
            return deepcopy(default)
        current = current[part]
    return deepcopy(current)


def _write_path(target: MutableMapping[str, Any], key: str, value: Any) -> None:
    parts = key.split(".")
    current: MutableMapping[str, Any] = target
    for part in parts[:-1]:
        child = current.get(part)
        if not isinstance(child, MutableMapping):
            raise SettingsStoreError(f"Setting path is not writable: {key}")
        current = child
    current[parts[-1]] = deepcopy(value)


def _matches_type(value: Any, value_type: str) -> bool:
    if value_type == "boolean":
        return isinstance(value, bool)
    if value_type == "integer":
        return isinstance(value, int) and not isinstance(value, bool)
    if value_type == "number":
        return isinstance(value, Real) and not isinstance(value, bool) and math.isfinite(float(value))
    if value_type == "string":
        return isinstance(value, str)
    if value_type == "array":
        return isinstance(value, list)
    if value_type == "object":
        return isinstance(value, Mapping)
    return True


class SettingsStore:
    """Single in-memory settings map with canonical validation and persistence hooks."""

    def __init__(
        self,
        settings: MutableMapping[str, Any],
        *,
        save: Callable[[dict[str, Any]], Any] | None = None,
        on_changed: Callable[[str, str | None, str], Any] | None = None,
    ) -> None:
        if not isinstance(settings, MutableMapping):
            raise TypeError("settings must be a mutable mapping")
        self._settings = settings
        self._save = save
        self._on_changed = on_changed
        self._change_listeners: list[Callable[[str, str | None, str], Any]] = []

    def subscribe_changes(
        self,
        callback: Callable[[str, str | None, str], Any],
    ) -> Callable[[], None]:
        """Subscribe to metadata-only setting changes; return an idempotent detach."""
        if not callable(callback):
            raise TypeError("settings change callback must be callable")
        self._change_listeners.append(callback)

        def unsubscribe() -> None:
            try:
                self._change_listeners.remove(callback)
            except ValueError:
                return

        return unsubscribe

    def catalog(self) -> list[dict[str, Any]]:
        return [spec.to_public_dict() for spec in SETTING_SPECS]

    def search(self, query: str, *, limit: int = 50) -> list[dict[str, Any]]:
        if not isinstance(query, str):
            raise SettingsStoreError("Search query must be text.")
        if isinstance(limit, bool) or not isinstance(limit, int) or not 1 <= limit <= 200:
            raise SettingsStoreError("Search limit must be between 1 and 200.")
        needle = " ".join(query.casefold().replace("_", " ").replace(".", " ").split())
        if not needle:
            return self.catalog()[:limit]
        matches = []
        for spec in SETTING_SPECS:
            haystack = " ".join((
                spec.key, spec.group, spec.label_key, spec.help_key,
            )).casefold().replace("_", " ").replace(".", " ")
            if needle in haystack or all(part in haystack for part in needle.split()):
                matches.append(spec.to_public_dict())
            if len(matches) >= limit:
                break
        return matches

    def get(self, key: str, *, character_id: str | None = None) -> Any:
        spec, concrete_key = self._require_spec(key)
        if spec.sensitive:
            return {"configured": self._secret_is_configured(concrete_key)}
        if spec.scope == "character":
            character_id = self._character_id(character_id)
            profiles = self._settings.get(concrete_key)
            if not isinstance(profiles, Mapping):
                return deepcopy(spec.default)
            return deepcopy(profiles.get(character_id, spec.default))
        return _read_path(self._settings, concrete_key, spec.default)

    def get_many(self, keys: list[str], *, character_id: str | None = None) -> dict[str, Any]:
        if not isinstance(keys, list) or len(keys) > 128:
            raise SettingsStoreError("Settings keys must be a list of at most 128 items.")
        return {
            key: self.get(key, character_id=character_id)
            for key in keys
        }

    def set(self, key: str, value: Any, *, character_id: str | None = None, approved: bool = False) -> dict[str, Any]:
        spec, concrete_key = self._require_spec(key)
        from .harness.settings_policy import is_protected_setting
        if is_protected_setting(concrete_key) and not spec.sensitive and not approved:
            raise SettingsStoreError("Protected settings need an approved capability call.")
        if spec.sensitive:
            raise SettingsStoreError("Credentials must be updated through the secret settings operation.")
        validated = self._validate(spec, value)
        if spec.scope == "character":
            character_id = self._character_id(character_id)
            profiles = self._settings.get(concrete_key)
            if not isinstance(profiles, MutableMapping):
                profiles = {}
                self._settings[concrete_key] = profiles
            profiles[character_id] = deepcopy(validated)
        else:
            _write_path(self._settings, concrete_key, validated)
        self._persist()
        self._notify(concrete_key, character_id, spec.apply_mode)
        return {
            "key": concrete_key,
            "value": deepcopy(validated),
            "scope": spec.scope,
            "apply_mode": spec.apply_mode,
        }

    def set_secret(self, secret_key: str, value: str, *, provider_id: str | None = None) -> dict[str, Any]:
        if not isinstance(value, str) or len(value) > 4096:
            raise SettingsStoreError("Secret value must be text of at most 4096 characters.")
        if secret_key == "tavily_api_key":
            target = secret_key
            spec, concrete_key = self._require_spec(target)
            if not spec.sensitive:
                raise SettingsStoreError("Secret setting is not registered.")
            apply_mode = spec.apply_mode
        elif secret_key == "provider_api_key":
            if (
                not isinstance(provider_id, str)
                or not provider_id.strip()
                or provider_id != provider_id.strip()
                or len(provider_id) > 128
            ):
                raise SettingsStoreError("A valid provider ID is required.")
            providers = self._settings.get("providers")
            provider = providers.get(provider_id) if isinstance(providers, Mapping) else None
            if not isinstance(provider, MutableMapping):
                raise SettingsStoreError("The selected provider is not registered.")
            target = f"providers.{provider_id}.api_key"
            resolved = resolve_setting_spec(target)
            if resolved is not None:
                spec, concrete_key = resolved
                if not spec.sensitive:
                    raise SettingsStoreError("Secret setting is not registered.")
                apply_mode = spec.apply_mode
            else:
                # Custom providers are intentionally route-managed rather than
                # part of the fixed catalogue, but their API keys remain secret-only.
                concrete_key = target
                apply_mode = "next_use"
        else:
            raise SettingsStoreError("Unsupported secret setting.")
        _write_path(self._settings, concrete_key, value)
        self._persist()
        self._notify(concrete_key, None, apply_mode)
        return {"key": concrete_key, "configured": bool(value)}

    def reset(self, *, key: str | None = None, group: str | None = None, character_id: str | None = None) -> dict[str, Any]:
        if bool(key) == bool(group):
            raise SettingsStoreError("Specify exactly one setting key or settings group.")
        if group is not None and group not in SETTING_GROUPS:
            raise SettingsStoreError(f"Unknown settings group: {group}")
        if key is not None:
            targets = [self._require_spec(key)]
        else:
            targets = [(spec, spec.key) for spec in SETTING_SPECS if spec.group == group]
        changed: list[str] = []
        for spec, concrete_key in targets:
            if spec.sensitive:
                continue
            if spec.scope == "character":
                cid = self._character_id(character_id)
                profiles = self._settings.get(concrete_key)
                if isinstance(profiles, MutableMapping) and cid in profiles:
                    profiles.pop(cid, None)
                    changed.append(concrete_key)
                continue
            default_value = _read_path(DEFAULTS, concrete_key, spec.default)
            _write_path(self._settings, concrete_key, default_value)
            changed.append(concrete_key)
        if changed:
            self._persist()
            for changed_key in changed:
                resolved_changed = resolve_setting_spec(changed_key)
                apply_mode = resolved_changed[0].apply_mode if resolved_changed else "live"
                self._notify(changed_key, character_id, apply_mode)
        return {"group": group, "key": key, "reset": changed}

    def export(self) -> dict[str, Any]:
        return exportable_settings(dict(self._settings))

    def _require_spec(self, key: str) -> tuple[SettingSpec, str]:
        resolved = resolve_setting_spec(key)
        if resolved is None:
            raise SettingsStoreError(f"Unknown setting: {key}")
        return resolved

    @staticmethod
    def _character_id(value: str | None) -> str:
        if not isinstance(value, str) or not value.strip() or len(value) > 128:
            raise SettingsStoreError("A valid character_id is required for character-scoped settings.")
        return value.strip()

    @staticmethod
    def _validate(spec: SettingSpec, value: Any) -> Any:
        if not _matches_type(value, spec.value_type):
            raise SettingsStoreError(f"Invalid value type for {spec.key}; expected {spec.value_type}.")
        if spec.choices and value not in spec.choices:
            raise SettingsStoreError(f"Value is not an allowed choice for {spec.key}.")
        if spec.minimum is not None and value < spec.minimum:
            raise SettingsStoreError(f"Value is below the minimum for {spec.key}.")
        if spec.maximum is not None and value > spec.maximum:
            raise SettingsStoreError(f"Value is above the maximum for {spec.key}.")
        return deepcopy(value)

    def _secret_is_configured(self, key: str) -> bool:
        value = _read_path(self._settings, key, "")
        return isinstance(value, str) and bool(value)

    def persist_external_mutation(self) -> None:
        """Persist Core service mutations made against this same canonical settings mapping."""
        self._persist()

    def _persist(self) -> None:
        if self._save is not None:
            self._save(dict(self._settings))

    def _notify(self, key: str, character_id: str | None, apply_mode: str) -> None:
        callbacks = ([self._on_changed] if self._on_changed is not None else []) + list(self._change_listeners)
        for callback in callbacks:
            try:
                callback(key, character_id, apply_mode)
            except Exception:
                import logging
                logging.getLogger(__name__).exception("Settings change listener failed")
