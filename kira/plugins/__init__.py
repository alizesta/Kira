"""Kira's self-written read-only tools: one module per tool in this folder.

A module defines:

    PLUGIN = {
        "name": "plugin_example",            # must start with plugin_
        "description": "one short line",
        "params": [("days", "integer", "1 = today", False, 1)],  # name, type, help, required, default
        "run": run,                          # run(args: dict) -> str
    }

Plugins must only read. They are not sandboxed: the owner reviews the full diff
before every commit.
"""
