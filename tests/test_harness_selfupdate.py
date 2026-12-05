import pytest

from kira.tools.registry import ToolError
from kira.tools.selfgithub import SelfGitHubTools


@pytest.mark.parametrize("path", ["kira/harness/runtime.py", "kira/harness/dispatcher.py", "start_kira_harness.bat"])
def test_harness_is_not_self_editable(path):
    with pytest.raises(ToolError):
        SelfGitHubTools._path({"path": path}, True)
    assert SelfGitHubTools._path({"path": path}, False) == path


def test_broken_config_is_rejected_before_commit():
    import pytest
    from kira.tools.registry import ToolError
    from kira.tools.selfgithub import SelfGitHubTools

    for path, bad, good in (("a.json", "{", "{}"), ("a.toml", "[x", "[x]")):
        with pytest.raises(ToolError):
            SelfGitHubTools._check_content(path, bad)
        SelfGitHubTools._check_content(path, good)
