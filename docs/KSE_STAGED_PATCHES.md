# KSE-05.2 — Staged Patch Generation & Integrity

**Status:** Implementation slice — owner verification pending  
**Module:** `kira/kse/staged_patch.py`  
**Depends on:** KSE-05.1, KSE-04, KSE-12

## Responsibility and trust boundary

`StagedPatchService` turns a validated `SelfChangePlan` and an exact map of replacement text into a reviewable unified diff, a versioned `PatchManifest`, and a staged copy of changed files. It does not edit the live repository, run Git commands, invoke tests, execute generated code, grant capabilities, approve commits, or update the installed Kira copy.

The caller must supply a dedicated Git worktree provisioned by KSE-04. The service rejects a staging root inside the live repository, a missing Git worktree marker, a mismatched staging/base revision, symbolic links and junctions in touched paths, and source files whose SHA-256 no longer matches the KSE-02 snapshot. The staging worktree must be created and protected by the supervisor; the `staging_revision` value must come from that trusted boundary, not from model output.

The patch payload is restricted to the exact path/operation allowlist in the plan. A patch may contain a subset of planned paths, but every supplied path must match one authorized operation exactly. ADD requires an absent source path; MODIFY and DELETE require a tracked source file and its direct evidence. RENAME is not supported by this slice.

## Validation and integrity

- Relative POSIX paths only; traversal, absolute paths, drive prefixes, backslashes, case collisions, private/sensitive paths, Git metadata and Windows reserved names are rejected.
- Only bounded UTF-8 text files are accepted. Binary files, NUL bytes, UTF-8 BOM, mixed line endings, oversized files/patches and introduced trailing whitespace are rejected.
- Python files are parsed with `ast`; JSON and TOML are parsed with the standard library. Other text formats receive encoding/whitespace and unified-diff round-trip checks only; this is not a compiler or full syntax validation.
- Each per-file diff receives SHA-256. Base/new blob identifiers use Git's SHA-1 blob-object format. The overall patch digest covers canonical manifest metadata and the complete unified diff.
- The generated unified diff is replayed by a bounded internal verifier against the pinned source lines; the resulting lines must exactly equal the proposed replacement. Artifact verification also checks that the preview, export file, manifest, and staged file copies still match the recorded paths and hashes.
- The manifest keeps `head_revision` equal to `base_revision` because a staged patch is not a Git commit. KSE-12 must replace it with the actual commit revision at delivery.
- Artifacts are created exclusively beneath `.kse/staged-patches/<patch_id>/` inside the supplied staging worktree, using exclusive file creation. The service refuses to overwrite an existing artifact.

## Example

```python
artifact = StagedPatchService().prepare_patch(
    plan,
    index_snapshot,
    {"kira/services/example.py": updated_source},
    repository_root=repository_root,
    staging_worktree=supervisor_worktree,
    current_revision=current_revision,
    staging_revision=supervisor_worktree_revision,
)
# Present artifact.diff_preview and artifact.manifest for owner review.
# Do not execute or commit the patch from this service.
```

`verify_artifact(artifact)` recomputes per-file and aggregate digests before an artifact is handed to the review/export layer.

## Deliberate limitations

KSE-05.2 is a patch-preparation boundary, not a complete Git worktree manager. It does not create or clean up worktrees, verify the Git HEAD itself, run `git apply --check`, invoke language compilers, validate dependency changes, or commit to GitHub. KSE-04 must provision an isolated, clean worktree and provide its trusted base revision; KSE-12 owns GitHub commit delivery. A mismatch or missing trusted worktree fails closed. No code execution is enabled by this module.
