"""Static regression contracts for the Windows KSE release trust scripts."""

from collections import Counter
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / "scripts" / "kse_trust_policy.ps1"
INSTALLER = ROOT / "scripts" / "install_kse_supervisor.ps1"
ROTATOR = ROOT / "scripts" / "rotate_kse_trust_anchor.ps1"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _assert_single_script_structure(source: str) -> None:
    assert len(re.findall(r"(?m)^\[CmdletBinding\(\)\]", source)) == 1
    assert len(re.findall(r"(?m)^param\(", source)) == 1
    functions = re.findall(r"(?m)^function\s+([A-Za-z][A-Za-z0-9_-]*)\s*\{", source)
    counts = Counter(name.casefold() for name in functions)
    assert functions, "PowerShell script must declare its helper functions"
    assert all(count == 1 for count in counts.values())
    assert " }).Count -gt 0)" not in source
    assert not re.search(r"(?m)^\s*\)\s*\{\s*$", source)


def test_trust_policy_helper_is_single_and_strict():
    helper = _read(HELPER)
    functions = re.findall(r"(?m)^function\\s+([A-Za-z][A-Za-z0-9_-]*)\\s*\\{", helper)
    counts = Counter(name.casefold() for name in functions)
    assert functions
    assert all(count == 1 for count in counts.values())
    assert "Assert-KseExactJsonFields" in helper
    assert "Assert-KseRecoveryTrustPolicy" in helper
    assert "Test-KseCanonicalSemVer" in helper
    assert "Assert-KsePolicySupervisorCompatibility" in helper
    assert "Assert-KseTrustPolicyRotationIsMonotonic" in helper
    assert "65536" in helper
    assert "SHA256" in helper
    assert "revoked_key_ids" in helper


def test_installer_uses_the_same_owner_pinned_policy_contract():
    installer = _read(INSTALLER)
    _assert_single_script_structure(installer)
    assert ". $TrustPolicyHelper" in installer
    assert "Assert-KseRecoveryTrustPolicy" in installer
    assert "Assert-KsePolicySupervisorCompatibility" in installer
    assert "RecoveryTrustPolicySha256" in installer
    assert "recovery-trust-policy.json" in installer
    assert "recovery-manifest.sha256" in installer
    assert "(A;;GA;;;BA)" in installer
    assert "0x00120089" in installer


def test_rotation_is_monotonic_terminal_phase_gated_and_restorable():
    rotator = _read(ROTATOR)
    _assert_single_script_structure(rotator)
    assert "Assert-KseTrustPolicyRotationIsMonotonic" in rotator
    assert "Assert-KsePolicySupervisorCompatibility" in rotator
    assert "Assert-SupervisorRotationSafe -Health $healthBefore" in rotator
    assert rotator.index("Assert-SupervisorRotationSafe -Health $healthBefore") < rotator.index(
        "Stop-Service -Name $ServiceName -Force"
    )
    assert "Set-TrustPolicyBytes $currentPolicy.Bytes" in rotator
    assert "Set-TrustAnchorBytes $oldDigest" in rotator
    assert "Assert-SupervisorRotationSafe -Health $restoredHealth" in rotator


def test_installer_and_rotator_share_one_validator_file():
    installer = _read(INSTALLER)
    rotator = _read(ROTATOR)
    assert "kse_trust_policy.ps1" in installer
    assert "kse_trust_policy.ps1" in rotator
    assert len(re.findall(r"(?m)^function\s+Assert-KseRecoveryTrustPolicy\b", _read(HELPER))) == 1
    assert "function Assert-KseRecoveryTrustPolicy" not in installer
    assert "function Assert-KseRecoveryTrustPolicy" not in rotator
