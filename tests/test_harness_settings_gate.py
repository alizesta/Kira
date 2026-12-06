"""HNS-141: protected settings are refused without approval."""
import pytest
from kira import settings_store as ss
from kira.harness.settings_policy import is_protected_setting


def test_protected_key_needs_approval(monkeypatch):
    from kira.settings_catalog import SETTING_SPECS
    spec = next(s for s in SETTING_SPECS if not s.sensitive)
    monkeypatch.setattr(ss, "__name__", ss.__name__)
    import kira.harness.settings_policy as sp
    monkeypatch.setattr(sp, "is_protected_setting", lambda k: True)
    store = ss.SettingsStore.__new__(ss.SettingsStore)
    store._require_spec = lambda k: (spec, k)
    with pytest.raises(ss.SettingsStoreError):
        store.set(spec.key, None)


def test_catalog_has_no_unapproved_protected_ordinary_keys():
    from kira.settings_catalog import SETTING_SPECS
    assert not [s.key for s in SETTING_SPECS if is_protected_setting(s.key) and not s.sensitive]
