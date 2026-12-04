# KSE-08.1 — Trusted Release Channels, Signed Manifests & Provenance

**Status:** Implementation complete — owner verification pending  
**Branch:** new-main  
**Verifier:** rust/kse-supervisor/src/recovery.rs  
**Windows trust storage:** rust/kse-supervisor/src/windows_audit.rs  
**Activation:** rust/kse-supervisor/src/windows_deployment.rs  
**Provision/rotation:** scripts/install_kse_supervisor.ps1, scripts/rotate_kse_trust_anchor.ps1  
**Contracts:** kira/kse/models.py, kira/kse/schemas/v1/evidence.schema.json

## Scope and existing updater boundary

This task extends the existing independent Recovery Supervisor and its ProgramData trust anchor; it does not add a second updater or trust store.

There are three distinct update surfaces:

1. The normal source ZIP/release packaging path (`scripts/release_manifest.py` and `scripts/build_release.py`) currently records an allowlisted file inventory and package metadata. It is not a cryptographically signed recovery-install artifact and must not be treated as one.
2. The existing owner-invoked `update_kira.bat` path fetches and fast-forward-merges `origin/new-main` after making a local backup. It does not consume the KSE signed recovery envelope; KSE-08.1 does not claim that this legacy Git update path is cryptographically verified.
3. The protected KSE recovery/deployment path uses `manifest.json` plus a detached Ed25519 `manifest.signature.json` envelope. This is the artifact path covered by the signed-release verifier in this task. Windows staged candidate activation rejects an absent, malformed, expired, revoked, mismatched or invalidly signed envelope before materialization/activation. Integration of normal update planning and staging with this supervisor path remains in KSE-08.2/KSE-08.3.

The verifier relies on the existing ring 0.17.14 dependency already locked in rust/Cargo.lock. No new cryptographic library version or private signing key is added to the repository.

## Trust anchor and policy

The installer provisions two fixed files in the supervisor-protected audit directory:

- recovery-manifest.sha256: despite the legacy filename, this now contains the SHA-256 of the trust-policy bytes, not a per-candidate manifest digest.
- recovery-trust-policy.json: owner-provisioned public-key/channel/revocation policy, bounded to 64 KiB.

Both files receive the exact protected service/administrator/system DACL. The supervisor opens them from the fixed directory through a safe file handle, checks regular-file/no-reparse/single-hardlink/size constraints and validates the exact DACL. The trust policy is not accepted from the staged bundle or Kira IPC.

A v1.0 policy contains exactly:
- policy_id and minimum_supervisor_version;
- a bounded list of Ed25519 public keys (32 raw bytes encoded as 64 hex characters), each with an explicit list of permitted channels;
- exactly one minimum sequence and minimum release-version floor and one minimum release SemVer floor for stable, preview and recovery;
- a bounded revoked key-ID list.

Unknown JSON fields, repeated key IDs/channels/floors/revocations, malformed public keys, empty key lists, unsupported channel values and invalid version floors are rejected.

The legacy trust-anchor filename is intentionally retained for installer compatibility. Its semantics are now the policy digest. The installer supports the old parameter name RecoveryManifestSha256 as an alias for RecoveryTrustPolicySha256, but provisioning also requires the trust-policy file path.

## Signed recovery envelope

The staged bundle contains:
- manifest.json — RecoveryManifest v1.0 with bundle ID, full source commit and file path/length/SHA-256 inventory;
- manifest.signature.json — detached signed envelope;
- payload files named by the manifest.

The signed envelope contains schema_version, key_id, channel, release_version, sequence, bundle_id, source_commit, manifest_sha256, trust_policy_sha256, platform, architecture, minimum_supervisor_version, optional maximum_supervisor_version, issued_at_unix, expires_at_unix and signature_hex.

Ed25519 signs the compact JSON serialization of the following typed payload. Field order and types are part of the v1.0 signature contract; a signing tool must serialize this exact field sequence with compact JSON and UTF-8, not sign a pretty-printed envelope:

1. domain = KIRA-RECOVERY-MANIFEST-ED25519-V1
2. schema_version
3. policy_id (read from the owner-pinned trust policy)
4. key_id
5. channel (lowercase stable, preview or recovery)
6. release_version (canonical numeric MAJOR.MINOR.PATCH; no leading zeroes)
7. sequence (unsigned integer)
8. bundle_id
9. source_commit
10. manifest_sha256
11. trust_policy_sha256
12. platform
13. architecture
14. minimum_supervisor_version
15. maximum_supervisor_version (string or JSON null)
16. issued_at_unix
17. expires_at_unix

The signature field is not itself part of the signed payload. signature_hex is the 64-byte Ed25519 signature represented by 128 hex characters. The verifier recomputes the manifest and policy hashes from the exact bytes; it does not trust envelope-supplied hashes.

## Channel, pinning and downgrade policy

- A signing key is authorized only for the channels explicitly listed in the pinned trust policy. A stable-only key cannot sign preview or recovery releases.
- Every channel has a non-zero minimum sequence and minimum release-version floor and a canonical minimum MAJOR.MINOR.PATCH floor. A release below either floor is rejected.
- Release versions use canonical numeric MAJOR.MINOR.PATCH. The supervisor compatibility minimum/maximum is checked against the installed supervisor version.
- Platform and architecture are signed and must match the running supervisor build.
- The issued time cannot be in the future, the expiry must be later than issue time, and maximum signature validity is 90 days.
- Revoked key IDs are rejected even when their Ed25519 signature is otherwise valid.
- To prevent replay/downgrade to an older still-signed release, the release authority must raise both the channel's owner-pinned minimum_sequence and minimum_release_version floors to the new release before signing/promoting it. The policy bytes and their digest are then rotated together by the administrator-only script. If floors are not advanced, the previous floors remain the acceptance boundary; a signature alone is not a latest-version oracle.
- The installer and rotation script share `scripts/kse_trust_policy.ps1`; neither keeps a second, weaker JSON validator. It checks strict UTF-8, exact object fields, key/channel uniqueness, raw Ed25519 key width, integer sequence floors, canonical numeric MAJOR.MINOR.PATCH values, file-size limits and the SHA-256 of the exact policy bytes. The installer also checks the candidate supervisor version against the policy minimum before creating the service.

The protected trust files use the exact supervisor DACL contract: the service account has read-only access, LocalSystem has full control, and the Administrators group has explicit owner-controlled management access for trust rotation. The rotation script checks the expected current digest, validates both policies and the installed supervisor compatibility, rejects any decrease in channel sequence/version floors or supervisor minimum, and will not silently remove an existing key revocation. It also requires a healthy supervisor and a terminal deployment phase (`EMPTY` or `Reported`) before stopping the service. It then writes and flushes both files while the service is stopped, restarts it and rechecks health. A script-detected failure restores both old byte sequences and verifies the restored service health. A sudden power loss between the two file writes can leave a digest mismatch; the supervisor then fails closed and requires owner recovery rather than accepting a partial policy. A successful automatic recovery is not a replacement for owner verification.
- Key rotation should add and verify the replacement public key before revoking the retired key. Private signing keys must remain outside the repository and off the target application machine.

## Provenance and rollback

After verification, the supervisor retains a ReleaseProvenance record with channel, version, sequence, key ID, bundle/commit identity, manifest/signature/trust-policy digests and issue/expiry times. The immutable version directory stores:
- manifest.json;
- manifest.sha256 (supervisor-owned digest of the exact manifest bytes);
- manifest.signature.json;
- recovery-trust-policy.json snapshot;
- the immutable payload.

The supervisor applies and verifies exact immutable DACLs to all four metadata files and payload. Rollback verification rechecks a new version's signature against the exact immutable policy snapshot that accompanied it, evaluating validity at its signed issuance time. This preserves legitimate rollback after the current policy rotates or a signing key expires/revokes. Versions created before detached signatures existed remain rollback-compatible through their per-version supervisor-owned manifest digest; a partially present signature/policy sidecar pair is rejected.

The trust-policy snapshot is accepted for a version only because that version was originally verified against the owner-pinned policy before materialization and the immutable tree is protected by supervisor-owned ACLs. This historical proof does not authorize a newly staged candidate; all new candidates are checked against the current protected policy.

## Signing boundary

This change implements the verifier, wire contracts, protected policy provisioning/rotation and provenance retention. It does not create or store a production private key and it does not claim that release artifacts are currently being signed in the release pipeline. The release authority must use an offline Ed25519 signer that emits the exact v1.0 payload above, validates its signing key against the intended policy/channel, increments the release sequence and advances the pinned sequence/version floor. No private key, seed, PKCS#8 key or secret belongs in Git, the installer or the installed application.

Until the owner provisions a real trust policy/public key, rotates the trust anchor, and the release authority emits correctly signed envelopes, the signed recovery path remains closed. Existing unsigned source ZIPs are not promoted to signed recovery packages by this task.

## Verification boundary

Source regression tests were added for valid Ed25519 provenance; manifest/signature tampering; revoked keys; unauthorized channels; sequence rollback below the pinned floor; expiry and trust-policy digest mismatch; and canonical version syntax. Tests are authored but not executed. No Cargo test/check/build, Clippy, PowerShell parse/execution, GitHub Actions, Windows service install/rotation, real signing-key ceremony, activation or rollback drill was run for this task.
