"""HNS-108: Kode never writes through a link that reaches outside its working copy."""
import os
from types import SimpleNamespace

import pytest

from kira.auto_agent import KodeAutonomousEngine as Engine


@pytest.mark.parametrize("link", [os.link, os.symlink])
def test_linked_file_is_not_writable(tmp_path, link):
    work = tmp_path / "work"
    work.mkdir()
    outside = tmp_path / "outside.txt"
    outside.write_text("x")
    link(outside, work / "a.txt")
    with pytest.raises(ValueError):
        Engine._writable_path(SimpleNamespace(work=work), "a.txt")


def test_plain_file_is_writable(tmp_path):
    (tmp_path / "a.txt").write_text("x")
    assert Engine._writable_path(SimpleNamespace(work=tmp_path), "a.txt") == (tmp_path / "a.txt").resolve()
