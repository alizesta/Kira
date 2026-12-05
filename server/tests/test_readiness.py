"""Readiness endpoint contract tests using an isolated fake DB session."""

import unittest
from unittest.mock import Mock, patch

from fastapi import HTTPException

from kira_core.app import readiness


class CoreReadinessTests(unittest.TestCase):
    def test_ready_when_database_probe_succeeds(self):
        session = Mock()
        with patch("kira_core.app.SessionLocal", return_value=session):
            result = readiness()
        self.assertEqual(result, {
            "status": "ready",
            "api_version": "1.0.0",
            "database": "ready",
        })
        session.execute.assert_called_once()
        session.close.assert_called_once()

    def test_unavailable_when_database_probe_fails(self):
        session = Mock()
        session.execute.side_effect = RuntimeError("private database detail")
        with patch("kira_core.app.SessionLocal", return_value=session):
            with self.assertRaises(HTTPException) as error:
                readiness()
        self.assertEqual(error.exception.status_code, 503)
        self.assertEqual(error.exception.detail, "Core database is unavailable.")
        session.close.assert_called_once()


if __name__ == "__main__":
    unittest.main()
