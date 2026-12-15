# SOW-0076 - Ownership interoperability in regular CI

## Status

Status: completed

Sub-state: Validated locally on the separate CI branch based on #21.

## Requirements

### Purpose

Exercise collection ownership across C, Rust and Go on every regular service test run.

### User Request

Start the CI improvement while #21 is under review. Keep it separate from that PR.

### Assistant Understanding

The six-item request and empty probe already have typed clients and servers. All three
languages are built in regular CI. Local C and Rust builds can omit Go.

### Acceptance Criteria

- Every regular service matrix runs the nine ownership pairs alongside both snapshot cases.
- A failed ownership exchange or missing Go fixture fails the GitHub Actions run.
- Existing extended suites and optional local Go support remain available.

## Analysis

The lookup-scale runners invoke ownership only in extended tests. The default runners invoke
snapshot modes only. The existing fixtures already support both protocols on both platforms.

## Pre-Implementation Gate

Status: ready

- Cause and evidence. At 0b8406b, tests/test_lookup_scale{,_win}_interop.sh select
  ownership while CMakeLists.txt:695-713,801-819,1134-1176 gates those runners on
  NETIPC_EXTENDED_TESTS. tests/run-linux-target.sh:239, the macOS workflow and the
  Windows runtime test filter already select the regular service runners.
- Checked the collection ownership codec spec, Level 2 testing requirements, platform
  scope, C/Rust/Go fixture modes and all current and open SOWs. SOW-0075 supplies
  the fixtures. Its extended matrix stays intact. The paused lookup scale work and
  the open coverage, benchmarking and storage tasks are independent.
- Scope and reuse. Use the existing service runners, nine directed pairs, READY signal,
  client verdict and SHM wrappers. Exercise ownership without the slow snapshot delay.
  Require the Go executable on GitHub Actions. Keep local optional Go support.
- Risk. Incorrect mode selection could repeat snapshots or miss pairs. Check real
  ownership exchanges, error propagation, profile selection and local skip behavior.
  Only tests change. No code on the established-session path changes, so benchmarks
  would not measure this change.
- Implementation. Update the POSIX and Windows service test commands and labels.
  Keep existing build targets, workflow filters and extended tests.
- Validation. Exercise baseline and SHM with real binaries, check Bash portability,
  run negative controls, inspect all workflow paths and audit the SOW. Report host
  limitations separately.
- Artifact impact. Existing commands, cadence, library behavior, integration guidance
  and vendoring procedure stay the same. No change expected to AGENTS.md, project
  skills, specs, operator docs or output skills. Close this SOW with the tests.
- Sources. Only this checkout and its fixtures were needed.
- Open decisions. None.

Sensitive data handling plan:

- Use synthetic fixtures only. Keep raw logs out of the repository. Record only
  relative paths, counts and outcomes in tracking, docs, specs, skills, instructions
  and comments.

## Implications And Decisions

The requested separation keeps #21 unchanged. This branch depends on its fixture modes.

## Plan

1. Reuse the regular service matrices for the ownership request and probe.
2. Check both profiles and the failure paths before committing the test change.

## Execution Log

### 2026-12-14

- Reviewed the test selection and all three implementations of the fixture.
- Added ownership mode selection to both service runners. Scoped the 300 ms delay
  to the existing slow snapshot pass. The ownership pass has no artificial delay.
- Checked all service test selectors and both SHM wrappers. The regular jobs already
  select the changed scripts. The lookup-scale runner still works independently.

## Validation

- Linux x86_64. Built all three service fixtures with the default CMake configuration.
  CTest ran test_service_interop and test_service_shm_interop. Each passed all 27
  cases including nine ownership exchanges. ShellCheck passed at CI error severity.
- macOS arm64. Default CTest passed 25/25. The system Bash 3.2 service run passed
  27/27. Rust 1.91 tests, Go tests and standalone UDS, cache and codec interop passed.
- Failure control. In a disposable build, forced only the Go ownership client to
  exit 7. The old runner passed 18/18. Both updated runners exited 1 with exactly
  the three Go-client ownership pairs failing and the other 24 passing.
- Fixture availability. Both runners rejected a missing Go executable under
  GITHUB_ACTIONS=true. Without that setting the POSIX runner passed all 12 C/Rust
  cases and reported the 15 unavailable Go cases as skipped.
- Platform limits. The Windows runner passed 27/27 against Linux fixtures under
  both profile settings. This verifies shell dispatch only. Native Windows and
  FreeBSD hosts were unavailable. Hosted CI was not triggered.
- Self-review and same-failure scan. Traced the six-item exchange and zero-item
  probe through the C, Rust and Go entry points, the Linux target driver, Windows
  CTest selection, macOS workflow and SHM wrappers. All use the regular paths.
  The codec matrix already compares ownership bytes separately. No production,
  workflow or build target changes were necessary.

Sensitive data gate:

- Reviewed the diff. Only synthetic case counts and repository-relative references
  appear here. No credentials, personal data or raw logs are included.

### Artifact maintenance

- AGENTS.md and runtime skills retain the same correctness commands and vendoring
  process. The platform scope, protocol and API specs are unchanged.
- Operator docs and the integrator skill have no new commands or behavior to describe.
- SOW-0076 is independent of the method implementation in SOW-0075. Its completion
  is recorded with the service runner changes.

## Outcome

Regular service CI exercises the typed ownership method on all nine directed pairs.

## Lessons Extracted

An ownership codec match alone cannot detect a failing typed client. The negative
control demonstrates why the default service matrix needs the exchange too.

## Followup

All planned runner changes and local checks are covered above.

## Regression Log

No regressions recorded.
