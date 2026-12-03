from __future__ import annotations

import json
from copy import deepcopy

import pytest

from kira.app.settings_application import SettingsApplicationService
from kira.settings_schema import DEFAULTS
from kira.settings_store import SettingsStoreError


def _settings():
    return deepcopy(DEFAULTS)


def test_catalog_is_derived_from_canonical_schema_and_marks_sensitive_values():
    service = SettingsApplicationService(_settings())
    catalog = {item["key"]: item for item in service.catalog()}

    assert catalog["appearance.glow"]["group"] == "appearance"
    assert catalog["temperature"]["max"] == 2.0
    assert catalog["providers.groq.api_key"]["sensitive"] is True
    assert catalog["providers.groq.api_key"]["default"] == ""
    assert catalog["character_notes"]["scope"] == "character"


def test_character_scoped_values_are_isolated():
    service = SettingsApplicationService(_settings())

    service.write("character_notes", "Kira note", "kira")
    service.write("character_notes", "Ren note", "ren")

    assert service.read(["character_notes"], "kira")["character_notes"] == "Kira note"
    assert service.read(["character_notes"], "ren")["character_notes"] == "Ren note"
    with pytest.raises(SettingsStoreError):
        service.read(["character_notes"])


def test_setting_validation_rejects_bad_types_ranges_and_choices():
    service = SettingsApplicationService(_settings())

    with pytest.raises(SettingsStoreError):
        service.write("appearance.glow", 120)
    with pytest.raises(SettingsStoreError):
        service.write("temperature", "hot")
    with pytest.raises(SettingsStoreError):
        service.write("network_policy", "public")


def test_secret_writes_are_separate_and_export_omits_credentials():
    settings = _settings()
    service = SettingsApplicationService(settings)
    service.write_secret("provider_api_key", "groq", "groq-secret")
    service.write_secret("tavily_api_key", None, "tavily-secret")

    exported = json.dumps(service.export())
    assert "groq-secret" not in exported
    assert "tavily-secret" not in exported
    assert '"api_key"' not in exported
    assert "tavily_api_key" not in exported
    assert service.read(["providers.groq.api_key"])["providers.groq.api_key"] == {"configured": True}


def test_glass_tier_and_accessibility_settings_are_validated():
    service = SettingsApplicationService(_settings())

    result = service.write("appearance.glass_tier", "refraction")
    assert result["apply_mode"] == "live"
    assert service.read(["appearance.glass_tier"])["appearance.glass_tier"] == "refraction"
    service.write("ui_font_scale", 125)
    assert service.read(["ui_font_scale"])["ui_font_scale"] == 125
    with pytest.raises(SettingsStoreError):
        service.write("appearance.glass_tier", "blur")
    with pytest.raises(SettingsStoreError):
        service.write("ui_font_scale", 200)


def test_reset_group_and_apply_mode():
    settings = _settings()
    service = SettingsApplicationService(settings)
    service.write("appearance.glow", 12)
    result = service.reset(group="appearance")

    assert settings["appearance"]["glow"] == DEFAULTS["appearance"]["glow"]
    assert "appearance.glow" in result["reset"]
    assert service.catalog()
