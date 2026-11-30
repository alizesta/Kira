"""Regression tests for the dependency resolver and install lifecycle."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest import mock

import install_deps
from kira.dependency_health import only_intentionally_omitted_dependencies


class DependencyInstallationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.requirements = self.root / "requirements-test.txt"
        self.requirements.write_text("alpha>=1\nbeta<3\n", encoding="utf-8")
        self.constraints = self.root / "constraints-test.txt"
        self.constraints.write_text("alpha==1.2\n", encoding="utf-8")
        self.site_packages = self.root / "site-packages"
        self.scripts = self.root / "Scripts"
        self.site_packages.mkdir()
        self.scripts.mkdir()
        (self.site_packages / "existing.dist-info").mkdir()
        (self.site_packages / "existing.dist-info" / "METADATA").write_text(
            "Name: existing\nVersion: 1.0\n", encoding="utf-8"
        )
        (self.scripts / "existing.exe").write_bytes(b"old-script")

    def patched_environment(self):
        return mock.patch(
            "install_deps._environment_paths",
            return_value=[self.site_packages, self.scripts],
        )

    def make_runner(self, results=None):
        calls = []
        outcomes = list(results or [(0, "ok"), (0, "installed"), (0, "No broken requirements found.")])

        def runner(command):
            calls.append(list(command))
            return outcomes.pop(0)

        return calls, runner


    def test_generated_lock_is_preferred_and_hashes_are_enforced(self):
        project_root = self.root / "project"
        lock_file = (
            project_root / "dependency-locks" / "windows-x86_64" / "python312" / "core.txt"
        )
        lock_file.parent.mkdir(parents=True)
        lock_file.write_text(
            "alpha==1.2 --hash=sha256:0123456789abcdef\n"
            "beta==2.0 --hash=sha256:abcdef0123456789\n",
            encoding="utf-8",
        )
        calls, runner = self.make_runner()
        output = []
        with self.patched_environment(), mock.patch(
            "install_deps._find_dependency_lock", return_value=lock_file
        ):
            result = install_deps.install(
                self.requirements,
                runner=runner,
                out=output.append,
                constraints=[self.constraints],
                project_root=project_root,
            )

        self.assertEqual(result, 0)
        self.assertEqual(len(calls), 3)
        self.assertIn("--require-hashes", calls[0])
        self.assertIn("--require-hashes", calls[1])
        self.assertIn(str(lock_file), calls[0])
        self.assertIn(str(lock_file), calls[1])
        self.assertNotIn("--constraint", calls[0])
        self.assertTrue(any("hash-locked" in line for line in output))


    def test_kitten_engine_lock_keeps_no_deps_install_contract(self):
        project_root = self.root / "project"
        engine_requirements = self.root / "requirements-voice-kitten-engine.txt"
        engine_requirements.write_text("kittenml>=0.9.8,<1\n", encoding="utf-8")
        lock_file = (
            project_root
            / "dependency-locks"
            / "windows-x86_64"
            / "python312"
            / "voice-kitten-engine.txt"
        )
        lock_file.parent.mkdir(parents=True)
        lock_file.write_text(
            "kittenml==0.9.8 --hash=sha256:0123456789abcdef\n",
            encoding="utf-8",
        )
        calls, runner = self.make_runner()
        with self.patched_environment(), mock.patch(
            "install_deps._find_dependency_lock", return_value=lock_file
        ):
            result = install_deps.install(
                engine_requirements,
                runner=runner,
                out=lambda _message: None,
                project_root=project_root,
            )

        self.assertEqual(result, 0)
        self.assertIn("--no-deps", calls[0])
        self.assertIn("--no-deps", calls[1])
        self.assertIn("--require-hashes", calls[0])
        self.assertIn("--require-hashes", calls[1])

    def test_lock_selection_is_limited_to_supported_windows_targets(self):
        project_root = self.root / "project"
        requirements = self.root / "requirements.txt"
        requirements.write_text("alpha>=1\n", encoding="utf-8")
        expected = (
            project_root / "dependency-locks" / "windows-x86_64" / "python311" / "core.txt"
        )
        expected.parent.mkdir(parents=True)
        expected.write_text("alpha==1.2\n", encoding="utf-8")

        selected = install_deps._find_dependency_lock(
            requirements,
            root=project_root,
            python_version=(3, 11),
            platform_name="Windows",
            machine="AMD64",
        )
        unsupported_platform = install_deps._find_dependency_lock(
            requirements,
            root=project_root,
            python_version=(3, 11),
            platform_name="Linux",
            machine="x86_64",
        )
        unsupported_python = install_deps._find_dependency_lock(
            requirements,
            root=project_root,
            python_version=(3, 10),
            platform_name="Windows",
            machine="AMD64",
        )

        self.assertEqual(selected, expected)
        self.assertIsNone(unsupported_platform)
        self.assertIsNone(unsupported_python)

    def test_optional_fallback_is_constrained_by_the_existing_core_lock(self):
        optional_requirements = self.root / "requirements-ocr.txt"
        optional_requirements.write_text("Pillow>=10,<13\n", encoding="utf-8")
        project_root = self.root / "project"
        core_lock = (
            project_root / "dependency-locks" / "windows-x86_64" / "python312" / "core.txt"
        )
        core_constraints = core_lock.parent / "core-constraints.txt"
        core_constraints.parent.mkdir(parents=True)
        core_lock.write_text("requests==2.32.5\n", encoding="utf-8")
        core_constraints.write_text("requests==2.32.5\n", encoding="utf-8")
        calls, runner = self.make_runner()
        lookup = mock.patch(
            "install_deps._find_dependency_lock",
            side_effect=lambda requirement, root=None: (
                core_lock if Path(requirement).name == "requirements.txt" else None
            ),
        )
        with self.patched_environment(), lookup:
            result = install_deps.install(
                optional_requirements, runner=runner, out=lambda _message: None,
                project_root=project_root,
            )
        self.assertEqual(result, 0)
        self.assertEqual(len(calls), 3)
        self.assertIn(str(core_constraints), calls[0])
        self.assertIn(str(core_constraints), calls[1])

    def test_preflight_install_and_pip_check_share_the_same_constraints(self):
        calls, runner = self.make_runner()
        output = []
        with self.patched_environment():
            result = install_deps.install(
                self.requirements,
                runner=runner,
                out=output.append,
                constraints=[self.constraints],
            )

        self.assertEqual(result, 0)
        self.assertEqual(len(calls), 3)
        self.assertIn("--dry-run", calls[0])
        self.assertIn("--report", calls[0])
        self.assertIn("-r", calls[0])
        self.assertIn(str(self.requirements), calls[0])
        self.assertIn("--constraint", calls[0])
        self.assertIn(str(self.constraints), calls[0])
        self.assertNotIn("--upgrade", calls[0])
        self.assertNotIn("--upgrade", calls[1])
        self.assertEqual(calls[2][-1], "check")
        self.assertTrue(any("installed and verified" in line for line in output))

    def test_resolution_failure_stops_before_mutating_the_environment(self):
        calls, runner = self.make_runner([(1, "ResolutionImpossible: conflicting dependencies")])
        output = []
        with self.patched_environment():
            result = install_deps.install(
                self.requirements, runner=runner, out=output.append,
                constraints=[self.constraints],
            )
        self.assertEqual(result, 1)
        self.assertEqual(len(calls), 1)
        self.assertIn("--dry-run", calls[0])
        self.assertTrue(any("No package installation was attempted" in line for line in output))

    def test_upgrade_is_opt_in_and_applies_to_preflight_and_install(self):
        calls, runner = self.make_runner()
        with self.patched_environment():
            result = install_deps.install(
                self.requirements, runner=runner, out=lambda _message: None,
                constraints=[self.constraints], upgrade=True,
            )
        self.assertEqual(result, 0)
        self.assertIn("--upgrade", calls[0])
        self.assertIn("--upgrade", calls[1])

    def test_missing_constraint_stops_before_pip_is_invoked(self):
        calls, runner = self.make_runner()
        output = []
        missing = self.root / "missing-constraints.txt"
        with self.patched_environment():
            result = install_deps.install(
                self.requirements, runner=runner, out=output.append,
                constraints=[missing],
            )
        self.assertEqual(result, 1)
        self.assertEqual(calls, [])
        self.assertTrue(any("Constraint file does not exist" in line for line in output))

    def test_pip_check_allows_only_the_known_kittenml_onnx_omissions(self):
        expected = "\n".join((
            "kittenml 0.9.8 requires diffusers, which is not installed.",
            "kittenml 0.9.8 requires torchaudio>=2.6, which is not installed.",
            "kittenml 0.9.8 requires kitten-text-processing>=0.1.0, which is not installed.",
        ))
        self.assertTrue(only_intentionally_omitted_dependencies(expected))
        self.assertFalse(only_intentionally_omitted_dependencies(
            expected + "\nqwen-asr 0.0.6 has requirement transformers==4.57.6, but you have transformers 4.57.0."
        ))
        self.assertFalse(only_intentionally_omitted_dependencies(
            "kittenml 0.9.8 requires unknown-extra, which is not installed."
        ))

    def test_installer_does_not_rollback_for_only_known_kittenml_onnx_omissions(self):
        expected = "kittenml 0.9.8 requires torchaudio>=2.6, which is not installed."
        calls, runner = self.make_runner([(0, "resolved"), (0, "installed"), (1, expected)])
        output = []
        with self.patched_environment():
            result = install_deps.install(
                self.requirements, runner=runner, out=output.append,
                constraints=[self.constraints],
            )
        self.assertEqual(result, 0)
        self.assertTrue(any("ONNX runtime separately" in line for line in output))

    def test_post_install_pip_check_failure_is_not_reported_as_success(self):
        calls, runner = self.make_runner([
            (0, "resolved"), (0, "installed"),
            (1, "alpha 1.2 has requirement beta<2, but beta 2.5 is installed"),
        ])
        output = []
        with self.patched_environment():
            result = install_deps.install(
                self.requirements, runner=runner, out=output.append,
                constraints=[self.constraints],
            )
        self.assertEqual(result, 1)
        self.assertEqual(len(calls), 3)
        self.assertTrue(any("pip check found" in line for line in output))
        self.assertFalse(any("installed and verified" in line for line in output))

    def test_mid_install_failure_restores_packages_and_scripts(self):
        calls = []
        output = []

        def runner(command):
            calls.append(list(command))
            if "--dry-run" in command:
                return 0, "resolved"
            if "install" in command:
                (self.site_packages / "partially-installed.dist-info").mkdir()
                (self.scripts / "new-command.exe").write_bytes(b"partial")
                (self.site_packages / "existing.dist-info" / "METADATA").write_text(
                    "corrupted", encoding="utf-8"
                )
                return 1, "wheel installation failed halfway"
            return 0, "not expected"

        with self.patched_environment():
            result = install_deps.install(
                self.requirements, runner=runner, out=output.append,
                constraints=[self.constraints],
            )

        self.assertEqual(result, 1)
        self.assertEqual(len(calls), 2)
        self.assertFalse((self.site_packages / "partially-installed.dist-info").exists())
        self.assertFalse((self.scripts / "new-command.exe").exists())
        self.assertEqual(
            (self.site_packages / "existing.dist-info" / "METADATA").read_text(encoding="utf-8"),
            "Name: existing\nVersion: 1.0\n",
        )
        self.assertEqual((self.scripts / "existing.exe").read_bytes(), b"old-script")
        self.assertTrue(any("Rollback completed" in line for line in output))

    def test_rollback_preserves_the_running_python_executable_in_scripts(self):
        backup = self.root / "scripts-backup"
        backup.mkdir()
        (backup / "python.exe").write_bytes(b"backup-python")
        (backup / "pip.exe").write_bytes(b"backup-pip")
        (self.scripts / "python.exe").write_bytes(b"active-python")
        (self.scripts / "pip.exe").write_bytes(b"broken-pip")
        (self.scripts / "partial.exe").write_bytes(b"partial")

        with mock.patch.object(install_deps.sys, "executable", str(self.scripts / "python.exe")):
            install_deps._restore_environment([(self.scripts, backup)])

        self.assertEqual((self.scripts / "python.exe").read_bytes(), b"active-python")
        self.assertEqual((self.scripts / "pip.exe").read_bytes(), b"backup-pip")
        self.assertFalse((self.scripts / "partial.exe").exists())

    def test_snapshot_failure_prevents_the_mutating_install(self):
        calls, runner = self.make_runner()
        output = []
        with self.patched_environment(), mock.patch(
            "install_deps.shutil.copytree", side_effect=OSError("disk full")
        ):
            result = install_deps.install(
                self.requirements, runner=runner, out=output.append,
                constraints=[self.constraints],
            )
        self.assertEqual(result, 1)
        self.assertEqual(len(calls), 1)
        self.assertIn("--dry-run", calls[0])
        self.assertTrue(any("installation was not attempted" in line for line in output))


if __name__ == "__main__":
    unittest.main()
