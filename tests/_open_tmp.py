"""Temp folder the path rules accept: Windows %TEMP% lies inside AppData, which PathPolicy rightly blocks."""
import os
import shutil
import tempfile
from pathlib import Path

import pytest


@pytest.fixture()
def open_tmp(tmp_path):
    if os.name != "nt":
        yield tmp_path
        return
    folder = Path(tempfile.mkdtemp(prefix="kira_test_", dir=Path.home()))
    try:
        yield folder
    finally:
        shutil.rmtree(folder, ignore_errors=True)
