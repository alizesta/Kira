from kira.ui.page_registry import PageDefinition, PageRegistry

def test_registry_starts_without_eager_page_activation():
    registry=PageRegistry()
    assert registry.active_page is None
    assert registry.get("chat").preview is False
    assert registry.get("memories").preview is False
    assert registry.get("settings").preview is False

def test_registry_notifies_page_transition_in_order():
    registry=PageRegistry(); events=[]
    registry.subscribe(lambda previous,current:events.append((previous,current)))
    assert registry.activate("chat") is True
    assert registry.activate("voice") is True
    assert events==[(None,"chat"),("chat","voice")]
    assert registry.active_page=="voice"

def test_registry_rejects_unknown_routes_and_ignores_duplicate_activation():
    registry=PageRegistry()
    assert registry.activate("missing") is False
    assert registry.activate("chat") is True
    assert registry.activate("chat") is True
    assert registry.active_page=="chat"

def test_registry_deactivation_only_affects_active_page():
    registry=PageRegistry(); registry.activate("chat")
    assert registry.deactivate("voice") is False
    assert registry.deactivate("chat") is True
    assert registry.active_page is None

def test_registry_rejects_duplicate_page_ids():
    try: PageRegistry((PageDefinition("chat","Chat"),PageDefinition("chat","Again")))
    except ValueError as exc: assert "unique" in str(exc)
    else: raise AssertionError("duplicate page ids must be rejected")
