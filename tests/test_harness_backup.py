import sqlite3
import tempfile
import unittest
from pathlib import Path

from kira.harness import backup as b


def make(path, value):
    with sqlite3.connect(path) as c:
        c.execute("create table if not exists runs(id text)")
        c.execute("delete from runs")
        c.execute("insert into runs values (?)", (value,))
    c.close()


def read(path):
    with sqlite3.connect(path) as c:
        v = c.execute("select id from runs").fetchone()[0]
    c.close()
    return v


class BackupTests(unittest.TestCase):
    def test_backup_restore_roundtrip_and_damaged_copy_kept(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
            db = Path(d) / "runs.db"
            make(db, "good")
            snap = b.backup(db, Path(d) / "bk")
            self.assertTrue(b.verify(snap))
            make(db, "bad")
            b.restore(snap, db)
            self.assertEqual(read(db), "good")
            self.assertTrue((Path(d) / "runs.db.damaged").exists())

    def test_corrupt_backup_is_never_restored(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
            db = Path(d) / "runs.db"
            make(db, "keep")
            bad = Path(d) / "x.bak"
            bad.write_bytes(b"not a database" * 100)
            with self.assertRaises(ValueError):
                b.restore(bad, db)
            self.assertEqual(read(db), "keep")

    def test_only_recent_backups_are_kept(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
            db = Path(d) / "runs.db"
            make(db, "v")
            for _ in range(b.KEEP + 3):
                b.backup(db, Path(d) / "bk")
            self.assertEqual(len(list((Path(d) / "bk").glob("*.bak"))), b.KEEP)


if __name__ == "__main__":
    unittest.main()
