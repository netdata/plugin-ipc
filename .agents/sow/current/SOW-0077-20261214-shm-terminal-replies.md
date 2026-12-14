# SOW-0077 - Preserve published replies when SHM peers close

## Status

Status: in-progress

Sub-state: Reproduced on merged main. The review tests and tracking remain separate from the SHM implementation.

## Requirements

### Purpose

Preserve a reply already published by the server before reporting a disconnected session.

### User Request

Review [the post-merge feedback](https://github.com/netdata/plugin-ipc/pull/21#issuecomment-7703114000),
fix the shared-memory race in a separate draft PR and include the remaining coverage and tracking in a second commit.

### Assistant Understanding

The data slot and session liveness signal are independent. Terminal dispatch can publish a final reply and
immediately close the session. A client checking liveness after an idle wait can miss the publication.
This predates the new method. The method and its regular CI matrix have separate ownership in SOW-0075 and SOW-0076.

### Acceptance Criteria

- In C, Rust and Go, a client that observes a closed peer after an idle slice checks the expected response
  once without waiting. Preserve existing error mapping and report disconnect if nothing was published.
- Preserve the operation deadline, abort behavior, readiness checks and ordinary receive cost.
- Exercise the pending abort state in Go, retry boundaries in C and Rust including an older method,
  and invalid ownership envelopes on both sides of the C service. Correct the #21 change and performance record.

## Analysis

The Linux Go reproduction used a scheduling barrier between a real SHM idle timeout and the session probe.
The server sent LIMIT_EXCEEDED, BAD_ENVELOPE or INTERNAL_ERROR and exited before the probe.
Every call attempt returned disconnected. Reading the same slot after the error recovered the matching
message ID and expected terminal status in all three cases. This can prevent overflow growth or replace
a protocol error with a peer failure.

## Pre-Implementation Gate

Status: ready

Problem / root-cause model:

- No synchronization makes the timeout plus session probe atomic. Observe the response sequence again
  after the peer is known gone. A zero timeout means an indefinite wait on POSIX.

Evidence reviewed:

- netdata/plugin-ipc @ 49430fcd11f60e17676cb36d9c2b061524100f44.
  docs/level2-typed-api.md:265-289,626-631, SHM transport specs, the six receive loops,
  server send and teardown, test fixtures and review comment. Checked current and pending SOWs and platform scope.
  The lookup resend storage work in #19 and the paused scale work do not fix this ordering.
- netdata/netdata @ 6cb82e0f0e766a2f459547d69cfc4926a5d196f9.
  src/go/pkg/ownership/ownership.go:174-186 configures baseline only.

Affected contracts and surfaces:

- POSIX and Windows SHM clients in C, Rust and Go. Keep shared wire, baseline sessions,
  protocol statuses, retries and deadlines unchanged. A server has no pending client result to recover.

Existing patterns to reuse:

- Use existing sequence acquisition, slot validation, copy and consumption logic.
  Windows transports already check the slot after observing the shared close flag.
  Reuse service fixtures, test timings and session exit synchronization.

Risk and blast radius:

- A second blocking read, consuming stale bytes or dropping a real error could change retry behavior.
  Keep the final check off the success path. The relevant branches in netipc_service_{posix,win}_client_call.c:122-132,
  client_call.rs:497-551 and client_{unix,windows}.go:290-296 run only on a slice timeout.
  Review any changes to common copy paths for steady-state impact. Batch any necessary benchmark work
  with the pre-vendoring floor run recorded for #21. This task does not vendor the library.

Sensitive data handling plan:

- Use synthetic requests, relative paths and aggregate outcomes in the SOW, specs, docs, instructions,
  skills and comments. Keep raw logs and machine-specific details outside the checkout.

Implementation plan:

1. Correct all six idle-slice disconnect branches and cover published and empty cases deterministically.
2. In a separate commit add the other #21 review tests and correct its tracking.

Validation plan:

- Recheck the Linux failure, run affected builds and correctness suites across C, Rust and Go,
  baseline and SHM interop, formatting and SOW audit. Check native platform coverage in CI.
  Request independent review of the final interaction across client and transport layers.

Artifact impact plan:

- AGENTS.md and runtime skills retain their workflow. This is contract compliance. The existing protocol
  and platform specs, integration guidance and operator commands already describe the expected behavior.
  Check any exposed transport helpers against those surfaces at close.
- Complete this SOW in the requested second commit. Update only the affected historical statements in SOW-0075.

Open decisions:

- All scope decisions resolved. No change to wire compatibility or user-facing failure policy.

## Implications And Decisions

On 2026-12-14 the user approved (1) a separate tested draft PR for the nonblocking final check and
(2) a second commit for all four coverage and tracking items. Keep the separately rebased CI PR independent.

## Plan

Keep the two work items separate and commit any verified review correction independently. Retain the successful baseline behavior and the closed, empty-slot result.

## Execution Log

### 2026-12-14

- Confirmed all three terminal statuses were still present after the Go Linux client reported disconnection.
- Added one final read on a closed-peer observation after an idle receive. The normal wait does not
  repeat. Corrupt and oversized slots keep their existing errors. The service uses private C and Rust
  helpers and the Go transport methods ShmTryReceive and WinShmTryReceive.
- C tests release the handler between the idle wait and the peer probe, wait for the session to close,
  and stop the server so recovery cannot hide the error. The crash test also synchronizes this boundary.
  Go tests exercise a real service attempt with the same ordering. Rust tests use a controlled liveness
  probe and real shared memory. No new sleeps or polling loops are needed.
- The user approved removing only this run's Debian directory and disposable local builds and overlay
  after validation, retaining the logs and leaving prior caches and the HA lab intact.

- Independent review of da10b8c found two gaps. The client could accept a reply
  after cancellation or expiry during the idle slice, and the SHM specs described
  an unconditional disconnect. Reproduced late success on Linux with a handler
  that returned during shutdown. Added the control checks to all six paths.
  The abort and expiry regressions then returned the expected errors. Clarified
  both transport specs. This correction precedes the remaining #21 tests.

## Validation

- Linux amd64. All three Go status cases failed with disconnected before the repair and passed afterward.
  The empty follow-up read returned disconnected. CTest passed 20/20 including C robustness.
  Go race and vet passed. Rust 1.91 and stable passed 451 library tests each, formatting and the stable
  Clippy correctness and suspicious-code gates. An extra all-warnings-as-errors check rejected unrelated
  style lints in existing code. Windows Rust all-targets cross-check passed.
- Real service exchanges on Linux with the #23 runner at ad8201b passed 27/27 each on baseline and SHM.
  The runner is external to this change.
- macOS arm64 passed 25/25 CTests, Rust tests, Go race tests, UDS, service, cache and codec interop.
  Windows and FreeBSD Go packages cross-compiled. Windows CI covers native C and Go and cross-language interop. The Windows Rust unit cases were compile-checked only.
  No native FreeBSD host was available.
- Reviewed all six client probes and both server teardown paths. The final receive is confined to the
  idle and disconnected case. C uses inline copy and consumption helpers. Rust specializes the two paths.
  Go checks waiting policy outside the spin loops. Include the receive paths in the benchmark floor
  checks before vendoring. No performance result is claimed here.
- The separate test and tracking commit and independent review remain in scope.

Sensitive data gate:

- Checked the staged changes. Only synthetic tests and aggregate results are recorded.

## Outcome

The first commit covers the race on both transports in all three languages.

## Lessons Extracted

Readiness and peer closure are separate observations. Synchronizing the server at the idle boundary
tests the ordering without relying on scheduling luck.

## Followup

The remaining review items belong to the second commit requested by the user.

## Regression Log

No regressions recorded.
