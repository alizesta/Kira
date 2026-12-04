import json
from pathlib import Path


SCHEMA_ROOT = Path(__file__).parents[2] / "kira" / "kse" / "schemas" / "v1"


def test_trusted_release_schemas_are_closed_and_bind_policy_identity():
    schema = json.loads((SCHEMA_ROOT / "evidence.schema.json").read_text(encoding="utf-8"))
    definitions = schema["$defs"]

    policy = definitions["RecoveryTrustPolicy"]
    envelope = definitions["SignedRecoveryManifest"]
    provenance = definitions["ReleaseProvenance"]

    assert policy["additionalProperties"] is False
    assert envelope["additionalProperties"] is False
    assert provenance["additionalProperties"] is False
    assert policy["required"] == [
        "schema_version",
        "policy_id",
        "minimum_supervisor_version",
        "channel_floors",
        "keys",
        "revoked_key_ids",
    ]
    assert set(envelope["required"]) >= {
        "key_id", "channel", "release_version", "sequence", "bundle_id",
        "source_commit", "manifest_sha256", "trust_policy_sha256",
        "platform", "architecture", "issued_at_unix", "expires_at_unix",
        "signature_hex",
    }


def test_trusted_release_channels_and_ed25519_sizes_are_explicit():
    schema = json.loads((SCHEMA_ROOT / "evidence.schema.json").read_text(encoding="utf-8"))
    definitions = schema["$defs"]

    assert definitions["ReleaseChannel"]["enum"] == ["stable", "preview", "recovery"]
    key = definitions["TrustedReleaseKey"]["properties"]
    assert key["public_key_hex"]["pattern"] == "^[a-fA-F0-9]{64}$"
    assert definitions["SignedRecoveryManifest"]["properties"]["signature_hex"]["pattern"] == (
        "^[a-fA-F0-9]{128}$"
    )
    assert definitions["SignedRecoveryManifest"]["properties"]["sequence"]["minimum"] == 1
    assert definitions["RecoveryChannelFloor"]["properties"]["minimum_release_version"]["pattern"]
    assert "minimum_release_version" in definitions["RecoveryChannelFloor"]["required"]
    assert len(definitions["RecoveryTrustPolicy"]["allOf"]) == 3


def test_existing_release_zip_manifest_is_not_declared_a_signed_recovery_artifact():
    source = Path(__file__).parents[2] / "scripts" / "release_manifest.py"
    text = source.read_text(encoding="utf-8")
    assert "manifest.signature.json" not in text
