# KSE-04 — Recovery Supervisor Security Boundary

## Status

This is an independently buildable Rust prototype, not yet a production recovery boundary. It is intentionally fail-closed. It does not install a Windows service, provision protected storage, launch Kira, activate a build, restore a snapshot, or execute model-generated commands.

## Process and transport

The binary accepts only `serve-stdio` and `--version`. The serving mode requires inherited stdin/stdout pipes and rejects terminal handles. The launcher must create anonymous pipes with non-inheritable handles by default, selectively inherit only the child ends, generate a fresh 256-bit secret per launch, write that secret to the child's stdin before protocol frames, and close the parent's duplicate child ends. Never pass the secret in argv, environment variables, logs, command lines, or Kira-visible files.

IPC v1 uses a four-byte big-endian frame length, a 1 MiB maximum frame, strict JSON structures, a challenge-response handshake, HMAC-SHA-256 message authentication, direction-separated MAC domains, and monotonically increasing sequence numbers. Both receive allocation and JSON serialization are bounded by the frame ceiling; oversized serialized frames are rejected before any bytes are written to the transport. HMAC generation and constant-time tag verification use the locked RustCrypto `hmac` crate version 0.13.0 (MIT OR Apache-2.0), reusing the workspace's existing resolved package rather than introducing a new transitive package. The previous hand-written HMAC implementation was removed. The wire format remains unchanged. The client must authenticate the server hello before sending requests. The server currently enables only `health`.

The Windows build exposes `serve-named-pipe <name> <client-pid> <client-sid>`. It creates a non-inheritable duplex pipe with a protected DACL granting the object owner and SYSTEM full access while the supplied client SID receives an explicit read/write-data and metadata mask (`0x0012019B`) only. The client mask deliberately excludes `FILE_APPEND_DATA`/`FILE_CREATE_PIPE_INSTANCE`, `WRITE_DAC` and `WRITE_OWNER`; the client connects using that same explicit mask instead of `GENERIC_WRITE`. The server reserves the first pipe instance, rejects remote clients, and verifies `GetNamedPipeClientProcessId` against the expected PID before reading the launch secret. After the PID match, it opens that process with `PROCESS_QUERY_LIMITED_INFORMATION`, reads its token with `OpenProcessToken`, and checks the expected account SID with `CheckTokenMembership`; the DACL and PID comparison are therefore backed by an independent process-token SID check. A missing process, inaccessible token, malformed SID or membership mismatch fails the connection closed. The pipe suffix format is `kse-` plus 32 hexadecimal characters.

The Windows-only Rust helper `generate_private_pipe_name` uses `BCryptGenRandom` with the system-preferred RNG to produce the 128-bit suffix. `AuthenticatedPipeClient::connect` verifies the server PID before it generates and transmits a 256-bit one-launch secret, completes IPC v1 challenge-response, and constructs a session that authenticates both directions. Each request is MAC-signed; each response is MAC-verified and checked against sequence, request ID and operation. The same CNG provider supplies the 256-bit key and 256-bit client nonce. The secret is held in a zeroizing `LaunchSecret` and is written only through its transport method.

The server and client pipe handles are opened with `FILE_FLAG_OVERLAPPED`; no overlapped handle is wrapped in `std::fs::File`. The server uses a manual-reset event and `GetOverlappedResultEx` to bound `ConnectNamedPipe` to 10 seconds. Reads and writes use a dedicated `OverlappedPipeStream` that supplies a valid `OVERLAPPED` for every `ReadFile`/`WriteFile` call and applies a 10-second wait to each operation. On timeout it calls `CancelIoEx` and drains completion with `GetOverlappedResult` before releasing the event, buffer or `OVERLAPPED` memory. The client uses the same stream wrapper after checking the supervisor PID. A cumulative 30-second deadline is also applied to each complete framed read/write (including the initial 32-byte launch-secret preamble); every underlying `ReadFile`/`WriteFile` wait is capped by the smaller of 10 seconds or the remaining frame budget. This prevents a peer from extending one frame indefinitely by making intermittent progress.


The PID and SID arguments for server mode must be supplied by a trusted external launcher; the editable Kira process must not be allowed to self-assert these identities in production. The server verifies `GetNamedPipeClientProcessId` against the expected PID, then opens that exact process with `PROCESS_QUERY_LIMITED_INFORMATION`, obtains its primary token with `OpenProcessToken`, and checks the expected account SID with `CheckTokenMembership`; inaccessible or mismatched tokens fail closed. The launcher must still source server/client PIDs and the account SID from trusted process/token handles. The CLI exposes `serve-named-pipe-with-protected-audit`, which opens the protected journal and persists each decision before acknowledgment; the older `serve-named-pipe` mode remains a non-persistent compatibility path. The protected-audit mode still requires a trusted external service launcher to provision the root and supply the actual service identity, client PID and client SID. The connect wait now has a 10-second bound. A same-account process that reaches the pipe first can still cause denial of service, although its mismatched PID/token is rejected before protocol data is read. The new Windows transport is a low-level endpoint primitive, not a Windows service or an integrated launcher. Windows named-pipe ACL, first-instance, remote-client rejection, client PID/token checks and pipe-stream interoperability have not been executed on the target machine.

## Capability policy

The current supervisor has no command execution capability. It denies:
- arbitrary process or shell execution;
- deployment activation and recovery restore;
- network egress and secret leases;
- unknown operations.

The read-only sandbox profile is the only profile accepted by policy validation. Resource ceilings are validated, but they are not an OS-enforced quota. Do not treat these validation primitives as a sandbox implementation.

## Staging and path policy

Staging and editable roots must be canonical, disjoint directories. Relative paths reject absolute paths, drive prefixes, backslashes, NUL/control characters, traversal components, Windows-reserved device names (including names with extensions), trailing dots/spaces, and Win32-forbidden filename characters. Files must resolve under the staging root, be regular files, avoid symlink/reparse points, and match optional SHA-256 evidence. Allowlist checks are explicit. Environment filtering copies only requested, syntactically valid, non-sensitive names; it does not inherit the host environment.

Staged file hashing is capped at 64 MiB per file; recovery bundle file hashing is capped at the 1 GiB bundle ceiling. The file length is checked before and after hashing, and a concurrent size change fails closed. These byte ceilings bound this hashing path only; they do not enforce disk quotas, CPU deadlines or OS process limits.

These are defense-in-depth checks, not a race-free filesystem sandbox. A production backend must open handles with Windows reparse-point-safe flags, validate file identities, and perform operations through already-validated handles to close TOCTOU gaps.

## Recovery manifests

Manifest schema v1 records a bundle ID, a full Git commit identifier, creation timestamp, and relative file paths with lengths and SHA-256 digests. The verifier caps manifest size, file count and total bundle size, rejects duplicate paths, and checks each file before reporting a verified bundle.

The manifest digest must come from supervisor-owned storage protected by Windows ACLs and not writable by the Kira agent. This crate accepts that digest as an explicit input; it does not load or protect the trust anchor itself. A digest stored beside a writable manifest is not a trust anchor.

## Crash-loop and deployment state

The policy enters safe mode after the first consecutive startup failure and halts for owner intervention at the configured threshold. Deployment phases are represented as a constrained transition graph. No activation or rollback engine is implemented.

## Required Windows installation plan

1. Install the supervisor binary, policy, trust-anchor database, and recovery bundles under a dedicated Program Files location with owner/SYSTEM write access only; the interactive Kira account receives read/execute only. Provision the audit root with the exact protected service DACL above (substitute the actual service SID); verify every ancestor denies untrusted create/rename/delete rights.
2. Run under a dedicated low-privilege service identity. Do not request administrator elevation from the Kira UI.
3. Use a Windows named pipe with an explicit DACL granting access only to the intended user/service SID. Verify client PID and token SID on connection; reject remote clients.
4. Prefer a service-managed process lifecycle. If a worker backend is later added, use a restricted token plus Job Object limits (kill-on-close, active process limit, memory and CPU controls). AppContainer or a disposable VM may be used for stronger isolation.
5. Keep staging on a dedicated volume or quota-controlled directory. Use handle-based path validation, deny reparse-point traversal, and avoid check-then-open sequences.
6. Persist the last-known-good commit and manifest digest in protected storage. Journal each deployment phase durably; never trust a candidate-supplied rollback path.
7. Test startup crashes, supervisor termination, pipe spoofing, replay, malformed frames, symlink/junction escapes, interrupted activation, corrupted manifests, and recovery from a known-good bundle on supported Windows versions.

## Verification still required

Rust unit tests, Cargo check, Clippy, Windows named-pipe ACL tests, restricted-token and Job Object integration, crash/rollback simulation, service lifecycle tests, and CI have not been run for this prototype. Do not mark KSE-04 accepted until these gates pass and the owner reviews the threat model.


## Decision audit journal primitive

The Rust crate now includes a bounded append-only journal format (record schema 1.1). Each length-prefixed record is monotonically sequenced and contains the previous record's SHA-256 plus its own SHA-256 over the fixed record body. Reopening validates the full chain and rejects truncated, reordered or content-modified records rather than skipping them. This unkeyed hash chain detects accidental corruption and isolated modification; it is not an authenticity mechanism against an attacker able to rewrite the whole journal and recompute hashes. Appends call `sync_data` before returning success. Records contain only request/correlation IDs, operation, outcome and timestamp; request payloads and secret values are not persisted.

The protocol service now exposes `serve_stdio_with_audit_journal`, which accepts this journal and appends each decision before sending the corresponding authenticated response. If append or `sync_data` fails, the session ends without acknowledging that request. The ordinary `serve_stdio` entrypoint remains a compatibility path that returns the audit event in the response but does not persist it.

The journal API accepts an already-open file handle. On Windows, `windows_audit::open_protected_audit_journal(root, service_sid)` now opens the fixed `supervisor-audit.ksej` file under an installer-provisioned directory, applies a protected DACL through the opened file handle, and returns an `AuditJournal` after validating the existing record chain. Before touching the journal, the helper opens the directory itself with `FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT`, rejects a reparse point/non-directory, and reads its DACL from that handle. The DACL must match the exact protected non-inheriting policy `D:P(A;;RC;;;OW)(A;;0x001200A3;;;SERVICE_SID)(A;;GA;;;SY)`: the service SID receives only traversal, listing, file creation, attribute-read, `READ_CONTROL` and `SYNCHRONIZE`; it receives no directory delete, `WRITE_DAC` or `WRITE_OWNER`. Any additional or inherited ACE, missing owner-rights restriction, unprotected DACL or unexpected access mask fails startup closed. The installer must still secure every ancestor against untrusted rename/replacement and provision the root with that exact DACL; this helper does not create or repair the directory. The supplied SID must be a true `S-1-5-80-…` service SID and must be an enabled member of the current process token; the helper checks membership with `OpenProcessToken`/`CheckTokenMembership` before constructing the file DACL. The file receives the service SID's explicit `0x0016019B` data/metadata + `READ_CONTROL` + `WRITE_DAC` + `SYNCHRONIZE` mask and SYSTEM full access. An `OW` Owner Rights ACE grants only `READ_CONTROL`, removing the owner's implicit `WRITE_DAC` ability; the service SID retains `WRITE_DAC` only through its explicit ACE. The helper uses `OPEN_ALWAYS`, `FILE_FLAG_OPEN_REPARSE_POINT` and `FILE_FLAG_WRITE_THROUGH`; it rejects reparse points, directories and files with multiple hard links. The file handle is opened with `FILE_SHARE_READ` only, preventing a second writer and delete/rename while it remains open. `CreateFileW` ignores the supplied security attributes for an existing file, so the helper always reapplies the DACL with `SetSecurityInfo` against the same handle. `serve_named_pipe_with_protected_audit` is the convenience API that opens this journal and routes pipe responses through append-before-ack. The CLI now exposes `serve-named-pipe-with-protected-audit <name> <client-pid> <client-sid> <audit-root> <service-sid>` to call that path. It validates the service SID against the current process token and opens/validates the protected journal before accepting the named-pipe client; any failure stops startup. The older `serve-named-pipe` compatibility mode remains available but does not persist audit records. This CLI mode still requires a trusted external service launcher to generate the pipe name, launch the supervisor under the dedicated service identity, and obtain the expected client PID/SID from trusted process/token handles; it is not itself a Windows service. No Windows ACL, token-membership or file-sharing checks have been executed. Trust-anchor provisioning, audit rotation/compaction, Windows service lifecycle and launcher integration remain pending; privileged operations stay disabled.

## IPC read behavior

The framed reader retries an interrupted first-byte read and distinguishes a clean end-of-stream from a truncated frame prefix. The remaining prefix bytes and payload are still read exactly; incomplete frames fail closed. Authenticated requests remain bounded by the 1 MiB frame ceiling.


## Windows API dependency

The Windows-only named-pipe and protected-audit modules use the workspace-locked Microsoft `windows-sys` crate at version 0.61.2, limited to Foundation, Security, Security/Authorization/Cryptography, Storage/FileSystem, System/IO, System/Pipes and System/Threading bindings. `System/IO` supplies `OVERLAPPED`, `GetOverlappedResultEx` and cancellation APIs; `System/Threading` supplies event creation and process-token lookup for verifying both the connected client SID and the supervisor service SID. The package was already present in `rust/Cargo.lock`; the change adds it as a target-specific direct dependency but does not introduce a new resolved package. Its license is MIT OR Apache-2.0. No runtime service installer, driver or elevated permission is added.


The client permission mask is derived from the pipe data/metadata read and write rights plus `READ_CONTROL` and `SYNCHRONIZE`. It intentionally omits the `FILE_APPEND_DATA` bit (0x4), which aliases `FILE_CREATE_PIPE_INSTANCE` for named-pipe objects. Do not replace this explicit mask with SDDL `GW` or `GENERIC_WRITE` without re-evaluating the pipe-specific access mapping. The `OW` ACE applies to the security descriptor's object owner; service identity and object ownership must be established by the trusted installer/launcher.
