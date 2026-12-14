# SOW-0075 - COLLECTION_OWNERSHIP method

## Status

Status: in-progress

Sub-state: Merged in #21 at 49430fcd11f6. Windows MSYS2 runtime and Linux i386 and ARM checks passed.
The pre-vendoring benchmark floor check remains outstanding. The post-merge review is tracked in SOW-0077.

## Requirements

### Purpose

Netdata needs several hosts to be able to collect the same units (for example one SNMP device) while only one host collects each unit at a time. Collecting processes ask a local provider whether this host owns a unit and keep that interest alive. That exchange needs a documented, provider-agnostic NetIPC method with the same codec and typed Level 2 surface in C, Rust and Go.

### User Request

Add a new NetIPC method for collection ownership: a consumer asks whether it owns a unit and renews by asking again; a missed renewal ends the lease on the provider side. Full parity in C, Rust and Go, including typed Level 2 wrappers, with the repository's codec test bar (round trip, rejection, boundary, fuzz, interop).

### Assistant Understanding

Facts:

- NetIPC is request/response only, one method per service endpoint, at-least-once Level 2 calls, no server push and no caller identity in the envelope (`docs/level2-typed-api.md`).
- A new method needs a `docs/codec-<name>.md` contract, codecs in C, Rust and Go, typed Level 2 wrappers, round-trip tests in every language, all-pairs interop, decode fuzzing and 90% codec coverage (`docs/codec.md`, `docs/code-organization.md`, `AGENTS.md`).
- Strict contract matching applies: no compatibility modes; a layout mismatch fails the call.
- The Go session send does not check the negotiated request payload limit; typed callers must make the request fit before sending, as the lookup clients do (`src/go/pkg/netipc/service/raw/lookup_common.go`).

Inferences:

- None.

Unknowns:

- None.

### Acceptance Criteria

- `docs/codec-collection-ownership.md` defines the wire layout, validation, semantics and typed client/server responsibilities.
- C, Rust and Go codecs produce identical bytes for the shared fixture data: `tests/interop_codec.sh` passes with the four ownership files.
- Typed clients and servers interoperate across all nine directed pairs: `tests/test_lookup_scale_interop.sh` passes the `ownership` matrix (baseline and SHM).
- Round-trip, rejection, every-prefix truncation, builder and dispatch tests pass in every language; decode fuzz targets exist and are registered in `tests/run-extended-fuzz.sh`.
- Codec and typed service coverage meet the repository's 90% bar.

## Analysis

Sources checked:

- `docs/codec.md`, `docs/codec-apps-lookup.md`, `docs/level2-typed-api.md`, `docs/code-organization.md`, `AGENTS.md`.
- Apps lookup as the reference method in all three languages, its tests, fuzz targets and interop fixtures.
- `src/go/pkg/netipc/service/raw/client.go` (overflow recovery), `lookup_common.go` (request capacity pre-check), `server.go` (dispatch error to transport status mapping).

Current state:

- Methods 1-5 exist; method code 6 is free.
- Lookup clients split and stitch; ownership does not need that because every item is independent.

Risks:

- A request larger than the configured request limit cannot be sent; callers must split. The typed client returns an overflow error before sending and stays connected.
- Duplicate delivery under at-least-once calls: every item carries the consumer's full current state, so handling it twice is equivalent; a duplicated RENEW after a RELEASE is bounded by one lease (documented).

## Pre-Implementation Gate

Status: ready

Problem / root-cause model:

- No NetIPC method lets a collecting process coordinate unit ownership with a local provider. The method must work without server push or caller identity, so the request carries a consumer identity and acts as the lease heartbeat.

Evidence reviewed:

- The documents and sources listed under Analysis.

Affected contracts and surfaces:

- New method code 6 `COLLECTION_OWNERSHIP`, service name `collection-ownership`.
- New public API in C (`nipc_ownership_*`, typed service functions), Rust and Go (`protocol.Ownership*`, `service/collection_ownership`).
- Interop fixtures and scripts, coverage and fuzz script lists, docs that enumerate services.

Existing patterns to reuse:

- Lookup directory entry shape and checked arithmetic helpers, pooled dispatch scratch (Go), typed facade layout of apps lookup, raw client retry and overflow recovery, interop fixture and matrix scripts.

Risk and blast radius:

- Method 6 adds a wire format without changing existing layouts. The shared
  Level 2 changes also affect existing methods. C, Rust and Go now send
  the eighth overflow retry. Go and Rust close the session after replying
  with BAD_ENVELOPE or INTERNAL_ERROR, as C already does.
- A Go call that observes an already pending abort in the shared retry
  wrapper now disconnects, enters Broken and returns ErrAborted. Increment,
  string reverse and snapshot previously returned ErrAborted while staying
  Ready. The lookup entry points already checked this condition.
- Before vendoring, run the POSIX and Windows benchmark suites on the final
  candidate and check the generated reports against the performance floors.
  Include shared dispatch, envelope validation and the SHM receive paths
  from SOW-0077. The earlier diagnostic runs do not establish floor parity.

Sensitive data handling plan:

- The contract forbids secrets in unit identifiers and labels. Fixtures use synthetic values only. No credentials, host names or customer data in code, docs or this SOW.

Implementation plan:

1. Contract document.
2. Go codec, dispatch, tests and fuzz targets; Go raw client and dispatch; Go typed facade and tests.
3. C codec, dispatch, typed service (POSIX and Windows), tests, fuzz harness, fixtures, CMake.
4. Rust codec, typed service, tests, fixtures.
5. Go fixtures (shared fixture package), interop script registration, coverage and fuzz lists, docs.

Validation plan:

- Go: `go build`, `go vet`, `GOOS=windows go build`, `go test -race`, coverage, bounded fuzz runs of the new targets.
- C: CMake build, protocol and service tests, standalone fuzz harness on 1 MB random data.
- Rust: `cargo test`.
- Interop: `tests/interop_codec.sh`, `tests/test_lookup_scale_interop.sh` (baseline and SHM).
- Windows: CI.

Artifact impact plan:

- AGENTS.md: unaffected; the workflow does not change.
- Runtime project skills: unaffected; method authoring follows the existing docs.
- Specs: `docs/codec-collection-ownership.md` added; `docs/codec.md`, `docs/README.md`, `docs/level2-typed-api.md`, `docs/code-organization.md` list it.
- End-user/operator docs: `README.md` and `docs/netipc-integrator-skill.md` list the service.
- End-user/operator skills: `docs/netipc-integrator-skill.md` updated.
- SOW lifecycle: this SOW moves to `done/` with the final commit of the work.

Open-source reference evidence:

- None: the method is new and follows this repository's own patterns.

Open decisions:

- None; see Implications And Decisions.

### Review gate for PR #21, 2026-12-14

- Scope and evidence. Review daafe65...3479100 against the method 6 contract,
  the Level 1 header and capacity rules, Level 2 retries and session lifecycle,
  the three implementations, all fixture families and GitHub checks. Downstream
  netdata/netdata @ 1b5ddf3fbf981b150c4d86e92736867ae0eb34e9 uses the
  pinned module in src/go/pkg/ownership/{consumer,provider}.go. No pin change.
- Cause. Generic envelope dispatch assumes batching is allowed, and the typed
  codec only sees the inner payload. Public intent checks assume decoded enums.
  Response capacity tests use a server budget that already fits. C promotes
  its initial default into a ceiling. Call preparation can outlive the deadline.
- Plan. Exercise invalid envelopes and enums before changing checks, verify
  terminal client state and real negotiated growth. Keep checks at the layer
  that sees each invariant. Reuse the service retry mechanisms, error mappings,
  test peers and fixtures. Clarify replay semantics without changing wire bytes.
- Blast radius. Preserve valid messages, probes and multi-unit requests. Test
  existing methods on any shared path. The downstream deployment configures
  explicit budgets and uses a single outer item.
- Performance. The method 6 predicate and dispatch run per item or request
  (protocol/collection_ownership.go:115,592 and equivalents). No ownership
  rows exist in tests/run-posix-bench.sh:915-927. Keep shared checks off
  successful benchmark paths where possible and reassess the final diff.
- Validation. Targeted failing then passing cases, CTest, race tests, Rust
  MSRV and stable, interop on baseline and SHM, downstream ownership tests,
  independent follow-up on the changed interactions and upstream CI.
- Artifacts. Apply the gate above to all edits. Record only synthetic cases,
  public revisions and aggregate results. No credentials, personal names or
  workstation details in evidence, docs, skills, instructions or comments.
- Decisions. Ready under the user decisions below. Reuse the Rust server's
  detached handle. Test shared terminal errors and the eighth resend in
  addition to ownership. These changes apply on stop and error paths.
  The lease identity evidence is src/go/plugin/ha/internal/ownersvc/service.go:399
  and src/go/pkg/ownership/consumer_test.go:210-231 at the revision above.

## Implications And Decisions

PR review decisions by the user on 2026-12-14:

1. Close the session after terminal service errors for all Go and Rust methods.
2. Allow all eight overflow retries in the shared C, Rust and Go clients.
3. Expose the existing Rust stop handle through the new ownership facade only.
4. Match the HA provider. Keep a lease holder per consumer, group spelling
   and unit. Route both spellings to the same decision in a single group.
5. Update the human-written PR description with the corrected lease and
   replay semantics, shared changes and validation. Preserve draft status.
6. Include the two Rust transitive patch updates from CI in a separate
   commit. Limit the dependency change to serde_json 1.0.157 and rustix
   1.1.6 with their Cargo checksums. No manifest or dependency additions.

Decided by the user on 2026-12-03:

1. Full parity in C, Rust and Go, including typed Level 2 wrappers.
2. Leases are kept per consumer and unit: the request carries a non-zero random `consumer_id` and items carry an explicit `RELEASE` intent.
3. Each request item carries a `COLLECTING` flag; the contract defines its meaning only, not how a provider uses it.
4. Lease and renewal timing travel in the response (`lease_ms`, `renew_ms`); the values are provider policy.
5. Service `collection-ownership`, method `COLLECTION_OWNERSHIP`, code 6, contract `docs/codec-collection-ownership.md`.

Implementation choices within those decisions:

- One typed call is one logical request and one response. Reconnects may replay the request in full. An oversized request fails with an overflow error before sending.
- Request packing is canonical (items at the first aligned offset, zero padding), so a request that decodes re-encodes to the same bytes; the Go fuzz target checks this.
- Response items are fixed-size with no directory; the builder starts every status as unset and the typed server rejects unset statuses and intent/status mismatches as handler failures.

## Plan

1. Contract and Go (done).
2. C (done).
3. Rust (done).
4. Interop runs, coverage, docs (done locally; Windows, x86_64 and 32-bit in upstream CI).

## Execution Log

### 2026-12-03

- Contract written. Go codec, raw client, typed facade and tests added. A bounded Go fuzz run found that a request with non-zero padding decoded; the contract and decoder now require canonical packing.
- The Go typed client first relied on overflow recovery for oversized requests; the session send does not check the negotiated request limit, so the client now checks request capacity before sending, as the lookup clients do.
- Go interop fixtures share one fixture package; ownership registered in the codec interop file list and in the lookup-scale interop matrix (POSIX and Windows); docs updated.
- C codec, typed service (POSIX and Windows), tests, fuzz harness and fixtures added; Rust codec, typed service, tests, proptests and fixtures added.
- Linux arm64 interop run in a throwaway container: codec interop and the lookup-scale matrix pass, including the nine ownership pairs on baseline and SHM.
- Independent review; findings and dispositions under Validation. Fixed: 32-bit test expectations in all three languages, missing Windows C typed-service tests, C fuzz canonical re-encode check, contract gaps (empty group, item order, trailing bytes, handler header values), method code 6 in the wire envelope table, Go zero-value builder guard, a weak Go facade assertion.

### 2026-12-03 (pull request review and CI)

- Bot review on the pull request: 15 findings, dispositions under Validation. Fixed: the Go and Rust typed clients grew their retained request buffer before checking the configured limit; the C typed client left the session READY when a pending abort ended a call; three contract sentences (status rules for `RELEASE`, duplicate delivery, Level 2 retry); test assertions and fuzz oracle gaps.
- CI: the sanitizer, coverage, aarch64-gnu and CodeQL C jobs failed to link `test_uds` on the runners' newer glibc, which defines `__USE_TIME_BITS64` on 64-bit targets too; the test wrapper for `__sendmsg64` now also requires `__TIMESIZE == 32`, glibc's own redirect condition. `main` fails the same way. Reproduced and verified in an Ubuntu 26.10 container (glibc 2.44). The guard and its comment are byte-identical to the open plugin-ipc#20, so this hunk drops out of the diff once that pull request merges.
- CI: the Go static analysis job installs the latest gosec, which reports G115 on two lines of the ownership codec; both conversions are bounded: one carries the repository's `#nosec G115` reason, the other no longer converts. gosec reports two more G115 lines in `uds_send.go` only when it runs for macOS; for Linux, as in CI, `main` is clean, so that file stays unchanged.

### 2026-12-14 (PR #21 review)

- Independent reviews covered codecs and fixtures, services and lifecycle,
  and the pinned Go HA callers. Reproduced a batch reaching the handler,
  malformed reply headers being accepted, invalid enum pairs passing the
  public helpers and a worker staying alive after a terminal error.
  Validated the outer envelope before dispatch and reply handling. Kept
  unsupported-method handling separate from terminal dispatch failures.
- Confirmed the old 200-item resize tests never reconnected. Changed them
  to negotiate the default and assert one reconnect. The new Go and Rust
  16,384-item calls failed before the eighth resend. All three shared retry
  loops now try the last connection. C also separates the 64 KiB starting
  capacity from the growth ceiling and checks the configured request limit
  before the session limit. Its 8,192-item case failed before this change.
- Checked Unix and Windows worker loops, shared retry and abort paths,
  typed deadline accounting, zero-unit probes and unknown status handling.
  Preserved a single deadline from request preparation through replay.
  Used the existing Rust stop handle on the ownership facade. Added a
  borrowed C item view name without changing the layout.
- All 15 existing review threads were resolved at 3479100. Codacy flagged
  the unchecked Go pool assertion. The private pool only stored one type,
  but a checked assertion also lets an empty pool use the same path.
  No suppression or wire change was needed.
- Synchronized the codec contract, Level 2 guide and integrator guidance
  on separate lease keys, delayed renewals and releases, and shutdown.
  Registered ownership in the default typed CTest selections and extended
  Go fuzz selection. The project workflow and runtime skills are unchanged.

## Validation

### PR review validation, 2026-12-14

- Linux x86_64 CTest passed 32 tests. The full-backing-store fixture
  skipped without its special mount. Both service matrices passed 45/45
  with baseline and SHM selected, including all nine ownership pairings.
  Codec interop matched all four ownership payloads. ASan/UBSan passed
  all seven C suites. Both new Go fuzz targets were listed by extended
  CTest and their seeds ran with the extended tag.
- Rust 1.91.0 and stable 1.100.1 passed formatting and all-target tests
  (449 library tests each, 23 ignored). Stable Clippy passed the CI gates.
  Go race tests and vet passed on Linux and macOS. The macOS C and Go
  build passed 17/17 CTests. Cross-builds covered Windows and FreeBSD Go.
  Windows and Linux 386 protocol and service vet passed. Full Windows
  cross-vet flags pre-existing unsafe pointer uses in the SHM transport.
  Native Windows, 32-bit and macOS Rust execution remain with CI. No
  native FreeBSD runner was available.
- Real use at the Netdata revision above passed `go test -race -count=1`
  for `./pkg/ownership` and `./plugin/ha/...` using a temporary module
  replacement. This includes failover, restart and cross-process tests.
  The downstream dependency files did not change.
- Coverage of ownership files on Linux. C codec 98.4% and service 94.9%.
  Rust LLVM line coverage 99.76% codec, 94.82% typed and 98.46% raw.
  Go statement coverage 93.7% codec, 100% typed and 93.3% raw.
  The C script passed its tests but failed the per-file threshold for
  UDS (84.8%) and SHM (89.8%), identical at 3479100. Total C coverage
  was 92.1% on both revisions. The Go coverage script reported 89.4%
  overall against 89.3% at 3479100. The remaining gap to 90% is tracked
  in SOW-0068. No thresholds changed.
- Steady-state review. The common request and response paths now check
  the method code before checking the ownership envelope (Go raw/server.go:335
  and raw/client.go:352, Rust raw/collection_ownership.rs:11 and C
  netipc_service_common.c:391,632). No item walk or allocation is added to
  other methods. Compared release builds with 3479100 using the POSIX
  drivers on Linux x86_64 for all three languages, same-language pairs,
  baseline and SHM, single, batch and snapshot. Short samples varied.
  Seven alternating pairs on fixed CPU sets for the largest initial drops
  gave median changes of -1.8% Go and +5.8% Rust for SHM ping-pong and
  +7.8% C for SHM snapshot. Ranges overlapped in all three cases. These
  are diagnostics, not a full matrix or a performance floor result.
  The drivers have no ownership scenario.

### Independent review of 76f43a8

- No production blockers found. The reviewer identified a missing C test
  of the eighth retry and a Windows fixture timeout that could block on
  a late listener. The POSIX fixture used the same unconditional join.
- Exercised the C client against a raw server starting at 1024 bytes with
  the real ownership dispatcher and 16,384 items. Relinking only the
  pinned retry function failed the new case on macOS (620 passed, one
  failed). The updated client passed all 621 checks. Linux passed all
  740 service checks with sanitizers, including the eight reconnects.
- On startup timeout both Rust interop binaries now return to their
  process exit path without joining a thread that may still bind and
  enter accept. In an isolated POSIX harness the original fixture helper
  with a stalled runner exceeded a nine-second test bound. The updated
  helper returned its five-second error. The baseline and SHM interop
  matrices passed 45/45 each after the fixture change.
- The follow-up changes affect tests and review evidence only. They do
  not change the measured library paths or add any deployment requirement.

### CI follow-up

- At f52622b Codacy cleared the pool assertion. The Windows runtime,
  macOS, 32-bit and Linux cross-target jobs passed. The Linux Go job
  failed at its gosec step. Reproduced G115 with version 2.30.0 in the
  new envelope helper. Its signed size argument always came from len,
  but converting it to uint64 depended on that caller invariant.
- Compare both lengths as int64, which represents every uint32 wire
  length and every Go int. This preserves the comparison on 32-bit and
  64-bit targets without a suppression. The targeted Linux integer
  conversion check passed on the pinned and corrected packages. Go vet
  and race tests passed for the affected service code.

### Rust lockfile follow-up

- The Rust static analysis job at f52622b stopped on serde_json 1.0.149
  and also reported rustix 1.1.4. The lockfile was unchanged from main
  at daafe65. The separate libc update in PR #16 does not address these
  pins. The user approved both transitive patch updates to unblock CI.
- The lockfile matched Cargo's isolated resolution byte for byte. Locked
  offline all-target tests passed on stable and 1.91.0 with 449 library
  tests each. The normal dependency tree still contains only libc 0.2.186.
  No wire, public API, benchmark path or integration guidance changes.
  The final Go code passed the Linux race suite, native Linux vet,
  Windows service and protocol vet and Linux 386 ownership tests.

### Original validation

Acceptance criteria evidence:

- Contract: `docs/codec-collection-ownership.md`.
- Codec interop: the four ownership files encode to identical bytes in C, Rust and Go and every language decodes the others' output (Linux arm64, 30 files, 6 decode pairs).
- Typed interop: `tests/test_lookup_scale_interop.sh` passes 45/45 on baseline and on SHM, including the nine COLLECTION_OWNERSHIP pairs (Linux arm64).
- Round-trip, rejection, every-prefix truncation, builder and dispatch tests in every language; fuzz targets registered in `tests/run-extended-fuzz.sh` (Go two, Rust via proptests, C harness).
- Coverage, line coverage per new file:
  - C: codec 98.4% (CI coverage job); typed service file above 90% (C coverage script).
  - Rust (CI coverage job): codec 99.8%, typed facade 90.9%, raw typed call 87.5% at review time. The facade now calls the raw no-timeout wrapper, which covers it, and leaves one line uncovered: the defensive overflow return after the request-capacity check, which the earlier configured-limit check makes unreachable.
  - Go (`go test -coverpkg`): codec 92.3%, raw typed call 91.5%, typed facade 100%.
  - The repository-wide coverage gates fail on macOS because of existing transport and SHM files below the bar; not caused by this change.

Tests or equivalent validation:

- Go: `go vet`, `gofmt -l`, `go test -race -count=1 -p 2` of `protocol`, `service/raw`, `service/collection_ownership` pass; `GOOS=windows go vet`, `GOOS=linux GOARCH=386 go vet` and a `GOARCH=arm` test compile pass; bounded fuzz runs (20 s each) of both new targets pass.
- Rust (rust:1.91 container, 2 jobs): `cargo test --lib` 442 passed, no warnings; ownership proptests pass.
- C: CMake build without warnings; ctest suites pass; UBSan clean; bounded standalone fuzz harness runs pass.
- Linux x86_64 on the Linux test VM, official stable `rust` image (rustc 1.100.1), Go 1.27.4, gcc 12, 4 CPUs: `cargo fmt --check` (after the fix below), `cargo clippy` with the CI gates, `cargo test --all-targets` (442 lib tests), `go vet` and `go test -race ./...`, CMake build, `ctest` 32/32 (including the Rust and Go suites and codec interop), `tests/interop_codec.sh`, `tests/test_service_interop.sh`, `tests/test_service_shm_interop.sh`, `tests/test_lookup_scale_interop.sh` 45/45 on baseline and SHM, `tests/run-sanitizer-asan.sh` 7/7 with zero findings: all pass.
- `cargo fmt --check` found two lines in `collection_ownership.rs` not in rustfmt style; fixed.
- Not run: Windows builds and tests, 32-bit targets. Upstream CI covers these.

Real-use evidence:

- Cross-process typed calls between C, Rust and Go servers and clients over UDS and SHM in the interop matrix.

Reviewer findings:

- Approach: one independent reviewer (not the implementer) read the whole change in all three languages against the contract, the apps-lookup reference and the shared Level 2 code; Go tests were also run. Sufficient because the change is additive and the reviewer checked codec equivalence, hostile-input bounds, typed client and server behavior, and shared-code edits.
- 32-bit expectations for item count `0xFFFFFFFF` (size arithmetic overflows first, giving BAD_ITEM_COUNT): fixed in all three languages.
- Windows C typed-service tests missing while the Windows coverage script gates the file: added.
- C abort before send leaves the client READY, unlike Go and Rust: first kept because the C apps and cgroups lookups behave the same way; fixed for ownership after the pull request review, since `docs/level2-typed-api.md` makes an abort end the session. The C lookups keep the divergence (follow-up mapping).
- Contract gaps (empty group with zero or several groups, the same unit twice, trailing bytes and handler header values missing from the lists): fixed in the contract.
- Method code 6 missing from `docs/level1-wire-envelope.md`: fixed.
- Ownership typed interop runs only in the extended lookup-scale suite: kept, consistent with the lookups; codec bytes are compared by default.
- Weak Go facade assertion: now asserts the specific error. C fuzz without canonical re-encode check: added. Go zero-value builder panic in `Finish`: guarded.
- Codec equivalence, hostile-input bounds, typed client and server behavior, shared code and fixtures: no issues.

Pull request bot review (cubic, 15 threads):

- Interop `MaxRequestBatchItems: 1` with six items: rejected; the ownership request is one non-batch message and its item directory is not a Level 1 batch directory (contract, "Wire Shape"); the interop pairs pass with six items.
- `RELEASE` always `RELEASED` against `PENDING`, `NO_GROUP`, `INVALID_UNIT`: contract sentence added; those statuses answer `RENEW` items only. Codecs already enforce it.
- C builder `finish` accepts a status a handler wrote into `buf` directly: rejected; statuses enter only through `nipc_ownership_builder_set_status`, which validates, and the client decoder rejects unknown statuses.
- Go and Rust grow the request scratch before the configured-limit check: fixed in both (the C client encodes only after its capacity check); regression tests failed first.
- C abort before send leaves the client READY: fixed (above); regression tests in C, Rust and Go.
- C retry after a capacity reconnect starts a fresh deadline: rejected; the retry gets the time left of the original deadline.
- Level 2 doc says one call is exactly one request: fixed; the call may resend after a reconnect.
- Fuzz script header still said 12 Go targets: fixed.
- Idempotency sentence too strong: fixed; a stale duplicate extends a lease by at most `lease_ms`.
- Rust handler-mistake test accepted any error: now asserts `BadLayout`.
- Go response fuzz target without re-encode check: added.
- Rust abort test never reached a READY client: READY-client abort tests added in all three languages.
- Ownership codec uses `lookup::common` helpers in Rust: rejected; the request reuses the lookup item directory and string layout by design, Go and C share the same helpers, and moving them is an equivalent rewrite.
- Coverage claim without Rust evidence: per-file numbers recorded above, from the CI coverage artifact and a local Go run.
- Codacy (analyzer-only): one unchecked `sync.Pool` type assertion, the same pattern as the apps and cgroups lookup dispatchers; the pool only holds that type. Left unchanged.

Same-failure scan:

- The 32-bit pattern already existed and was handled in the lookup tests (`strconv.IntSize`, `usize::BITS`, `sizeof(size_t)` checks); the ownership tests now follow it.

Sensitive data gate:

- Fixtures and docs use synthetic values only; no secrets, host names or personal data.

Artifact maintenance gate:

- AGENTS.md: unaffected; the workflow does not change.
- Runtime project skills: none hold method lists.
- Specs and docs: contract added; method lists updated (see below).

Specs update:

- `docs/codec-collection-ownership.md` added.

Project skills update:

- None needed; method authoring follows the existing docs.

End-user/operator docs update:

- `README.md`, `docs/netipc-integrator-skill.md`, `docs/codec.md`, `docs/README.md`, `docs/level1-wire-envelope.md`, `docs/level2-typed-api.md`, `docs/code-organization.md`.

End-user/operator skills update:

- `docs/netipc-integrator-skill.md`.

Lessons:

- A canonical-packing check is cheap and makes decode-then-encode identity a fuzz oracle; it found the padding gap.
- The Go session send does not enforce the negotiated request limit; typed clients must check request capacity before sending.

Follow-up mapping:

- For the upstream reviewer, not part of this change: the C apps and cgroups lookup clients encode the request at the start of the client send buffer and pass it as the payload; the SHM send moves the payload behind a header in the same buffer, so a retry sends the header bytes as payload. Observed on Linux x86_64 with a probe built on the existing test helpers: after a server restart, SHM lookup calls fail with BAD_LAYOUT and the next call with NOT_READY, while baseline retries succeed and the ownership client (which encodes on every attempt) retries correctly. The C apps and cgroups lookup clients return ABORTED for an abort seen before sending without ending the session, unlike Go, Rust and the C ownership client. The remaining-timeout helper is duplicated across three C service files; Rust apps lookup dispatch returns the builder error on handler failure where ownership returns HandlerFailed.

## Outcome

Pending.

## Lessons Extracted

Pending.

## Followup

None yet.

## Regression Log

None yet.

Append regression entries here only after this SOW was completed or closed and later testing or use found broken behavior. Use a dated `## Regression - YYYY-MM-DD` heading at the end of the file. Never prepend regression content above the original SOW narrative.
