# Netdata `plugin-ipc` Integrator Skill

## Purpose

This document is the single entry point for adding new `plugin-ipc` integrations
to Netdata plugins.

Use it when you need to:

- decide whether a Netdata integration should use L1, L2, or L3
- add a new typed request/response service to the library
- add a new client or server in C, Rust, or Go
- integrate a new service into Netdata plugins on Linux and Windows
- handle startup ordering, reconnects, retries, cache refreshes, and failures
- log enough operational state to make the integration supportable

This is an integrator guide, not a wire-format spec. The specs remain
authoritative:

- [README.md](../README.md)
- [docs/getting-started.md](getting-started.md)
- [docs/level1-transport.md](level1-transport.md)
- [docs/level1-wire-envelope.md](level1-wire-envelope.md)
- [docs/level2-typed-api.md](level2-typed-api.md)
- [docs/level3-snapshot-api.md](level3-snapshot-api.md)
- [docs/codec-cgroups-snapshot.md](codec-cgroups-snapshot.md)
- [docs/codec-cgroups-lookup.md](codec-cgroups-lookup.md)
- [docs/codec-apps-lookup.md](codec-apps-lookup.md)
- [docs/codec-collection-ownership.md](codec-collection-ownership.md)

## Linux 32-bit timeout validation

When integrating on 32-bit Linux, run the target-libc timeout regression in
[POSIX SHM validation](level1-posix-shm.md#timeout-abi-regression-validation).
A timeout error alone does not prove that the thread blocked for its budget.
Verify elapsed waiting and delayed-peer wakeup, especially with time64 libc.
The Rust ABI runner also asserts the compiled layout for each requested mode;
both timeout behavior and the expected ABI must pass.
The C ABI fixture does not replace building and testing each language consumer
for the target architecture or measuring the deployed service's CPU use.
The C POSIX transport sources define `_FILE_OFFSET_BITS 64` themselves, so a
32-bit consumer built with the legacy `off_t`/`time_t` layout needs no extra
flags; no public header exposes `off_t` or `struct stat`.
Runtime Safety CI vets the Go packages on amd64, 386, arm, arm64, riscv64,
loong64, ppc64le, s390x and mips64le Linux. It also builds and runs the C and Rust suites
plus C/Rust/Go interop on every Linux target Netdata ships: x86_64 musl, i386
glibc and musl, armv7 glibc (legacy and time64 layouts) and musl, armv6 musl and
aarch64 glibc and musl, using QEMU for ARM. The Go suites run on the glibc
targets and on armv6 musl; the other musl targets skip them, because pure Go
does not link libc and the same architecture's glibc run covers them (for
x86_64, the host job). Run one target
locally with `bash tests/run-linux-target.sh <target>`; the script header lists
targets and required toolchains.

## Core Reality

Before adding anything, internalize these facts:

- The contract is service-oriented, not plugin-oriented.
  - Clients connect to a service name such as `cgroups-snapshot`.
  - Clients do not care which plugin/process serves it.
- One endpoint serves one request kind only.
  - Public L2/L3 is not a generic multi-method RPC router.
- Startup order is not guaranteed.
  - Clients must tolerate the service not existing yet.
  - Providers may restart or disappear during runtime.
- L2 client calls are at-least-once, not exactly-once.
  - A previously READY client may reconnect and resend.
  - Server handlers must therefore be safe for duplicates.
- A successful handshake locks the selected transport profile for that session.
  - There is no same-session fallback.
  - If SHM attach fails on the client side, recovery happens through a new
    connection and a new handshake without SHM.
- Public L2/L3 is transport-agnostic from the caller perspective.
  - Callers should not branch on UDS vs Named Pipe or SHM vs baseline.
  - Transport-specific tuning belongs below the public typed API.
- Provider/client contract drift is never handled best-effort.
  - Method, layout, status, echoed-key, and generation contracts must match.
  - Mixed-generation stitched lookup responses are rejected.
  - Do not add compatibility shims for plugin/library drift.
- Payload budgets and logical lookup ceilings are deployment policy.
  - Configure them at client/server initialization.
  - Zero means "use the documented library default".
  - Named defaults are not protocol hard limits.

## What Exists Today

Current implemented layers:

- L1 transport
  - POSIX: UDS baseline + POSIX SHM fast path (SHM on Linux and FreeBSD;
    Go on FreeBSD amd64 and 386 only)
  - Windows: Named Pipe baseline + Win SHM fast path
- Codec
  - typed encode/decode
  - typed views
  - response builders
- L2 typed API
  - client lifecycle
  - blocking typed calls
  - managed typed server
  - reconnect / retry behavior
- L3 cache
  - typed snapshot refresh
  - local owned cache
  - O(1)-style lookup
  - cache preservation on failure

Important current product facts:

- Public typed service facades include `cgroups-snapshot`,
  `cgroups-lookup`, `apps-lookup`, and `collection-ownership`.
- `cgroups-lookup` enriches specific cgroup paths.
- `apps-lookup` enriches specific PIDs and returns joined cgroup state.
- `collection-ownership` lets a collecting process renew and release leases
  on the units it collects and learn whether this host owns each unit.
  Use the exact same group bytes when renewing and releasing a lease.
  In a single group, the empty and explicit names share an ownership
  decision but keep separate leases. Renew periodically because a delayed
  release can arrive after a newer renewal. In Rust, get the ownership
  server's `stop_handle()` before moving the server to the thread running
  `run()` so another thread can stop it.
- The repo also contains internal raw/test service helpers for `increment` and
  `string-reverse`, but those are not the production public Netdata-facing
  service contract.

Relevant implementation roots:

- C public service API:
  - [src/libnetdata/netipc/include/netipc/netipc_service.h](../src/libnetdata/netipc/include/netipc/netipc_service.h)
  - [src/libnetdata/netipc/include/netipc/netipc_protocol.h](../src/libnetdata/netipc/include/netipc/netipc_protocol.h)
- C internal service implementation:
  - [src/libnetdata/netipc/src/service/netipc_service_cgroups_snapshot.c](../src/libnetdata/netipc/src/service/netipc_service_cgroups_snapshot.c)
  - [src/libnetdata/netipc/src/service/netipc_service_cgroups_lookup.c](../src/libnetdata/netipc/src/service/netipc_service_cgroups_lookup.c)
  - [src/libnetdata/netipc/src/service/netipc_service_apps_lookup.c](../src/libnetdata/netipc/src/service/netipc_service_apps_lookup.c)
  - [src/libnetdata/netipc/src/service/netipc_service_collection_ownership.c](../src/libnetdata/netipc/src/service/netipc_service_collection_ownership.c)
  - [src/libnetdata/netipc/src/service/netipc_service_posix_client*.c](../src/libnetdata/netipc/src/service/)
  - [src/libnetdata/netipc/src/service/netipc_service_posix_server*.c](../src/libnetdata/netipc/src/service/)
  - [src/libnetdata/netipc/src/service/netipc_service_win_client*.c](../src/libnetdata/netipc/src/service/)
  - [src/libnetdata/netipc/src/service/netipc_service_win_server*.c](../src/libnetdata/netipc/src/service/)
- Rust public service API:
  - [src/crates/netipc/src/service/cgroups_snapshot.rs](../src/crates/netipc/src/service/cgroups_snapshot.rs)
  - [src/crates/netipc/src/service/cgroups_lookup.rs](../src/crates/netipc/src/service/cgroups_lookup.rs)
  - [src/crates/netipc/src/service/apps_lookup.rs](../src/crates/netipc/src/service/apps_lookup.rs)
  - [src/crates/netipc/src/service/collection_ownership.rs](../src/crates/netipc/src/service/collection_ownership.rs)
  - [src/crates/netipc/src/service/cgroups.rs](../src/crates/netipc/src/service/cgroups.rs) preserves the historical cgroups-snapshot module path with re-exports.
- Go public service API:
  - [src/go/pkg/netipc/service/cgroups_snapshot/](../src/go/pkg/netipc/service/cgroups_snapshot/)
  - [src/go/pkg/netipc/service/cgroups_lookup/](../src/go/pkg/netipc/service/cgroups_lookup/)
  - [src/go/pkg/netipc/service/apps_lookup/](../src/go/pkg/netipc/service/apps_lookup/)
  - [src/go/pkg/netipc/service/collection_ownership/](../src/go/pkg/netipc/service/collection_ownership/)
  - [src/go/pkg/netipc/service/cgroups/](../src/go/pkg/netipc/service/cgroups/) preserves the historical cgroups-snapshot import path with aliases.
- Internal raw helpers used to build public typed services:
  - [src/crates/netipc/src/service/raw.rs](../src/crates/netipc/src/service/raw.rs)
  - [src/crates/netipc/src/service/raw/](../src/crates/netipc/src/service/raw/)
  - [src/go/pkg/netipc/service/raw/](../src/go/pkg/netipc/service/raw/)
  - shared raw/client/server files own generic lifecycle, retry, call, and session loops
  - service-kind files own typed calls, handler aliases, dispatch adapters, and cache logic

Important current limitation:

- the public typed API is not generic yet
- today, the production public typed facades are explicit per service:
  `cgroups-snapshot`, `cgroups-lookup`, `apps-lookup`, and
  `collection-ownership`
- in C, that means each public typed call/server surface is still shaped
  by its method, not by a generic router
- if you need a brand-new typed service, the work starts in the upstream
  source-of-truth repository:
  - `github.com/netdata/plugin-ipc`
- do not begin by editing only a vendored copy inside another repository
- before copying source changes into Netdata's vendored NetIPC tree, verify the
  source `plugin-ipc` commit has completed CI/check-run evidence and checked
  GitHub code-scanning, Dependabot, and secret-scanning state
- before copying source changes into Netdata's vendored NetIPC tree, identify
  the last source-to-Netdata vendoring baseline and perform a two-way gap
  analysis:
  - what changed in `plugin-ipc` since the last vendoring
  - what changed in Netdata's vendored NetIPC copy since the last vendoring
- do not vendor until every gap class has a migration plan
- if CI is failing/pending or scanners have untriaged open findings, stop before
  vendoring unless the findings are fixed, documented as evidence-backed false
  positives, or explicitly risk-accepted in the active SOW

Non-negotiable rule:

- if your integration needs a new structured data type or a new typed service
  contract, you must add the structured codec in all three supported language
  implementations:
  - C
  - Rust
  - Go
- this is not optional
- do not create a Netdata integration that is C-only at the protocol/codec
  layer while leaving Rust or Go without the same structured contract

## Which Level To Use

### Use L1 only when all of these are true

- You need direct control over transport behavior.
- You are intentionally working with framed byte messages.
- You need something L2 does not expose and should not expose.
- You are prepared to own:
  - handshake handling
  - transport profile behavior
  - retries / reconnects
  - raw payload encode/decode
  - batch and chunk rules
  - single-owner or externally locked access to each raw session object
  - pipelining limits: POSIX client sessions may send every request before
    reading any response (a send that waits for buffer space reads the
    responses that arrive; see `level1-posix-uds.md`, "Pipelined sends").
    A caller that waits on the session fd before receiving must first check
    `nipc_uds_session_has_pending` (Rust `UdsSession::has_pending`, Go
    `Session.HasPending`): responses read during a send no longer show on
    the fd.
    Windows Named Pipe sessions do the same (`level1-windows-np.md`,
    "Pipelining"); wait with `nipc_np_wait_readable` (Rust
    `NpSession::wait_readable`, Go `Session.WaitReadable`), which reports
    queued responses, not on the pipe handle

Use L1 for:

- protocol bring-up
- transport experiments
- low-level diagnostics
- tests that intentionally exercise malformed envelopes or transport errors

Do not use L1 in ordinary Netdata plugin business logic if L2 or L3 fits.

### Use L2 when you have a typed request/response service

Use L2 when:

- the interaction is naturally request/response
- the caller wants typed methods, not raw buffers
- the client can tolerate at-least-once semantics
- the caller does not need a persistent local cache

Typical L2 uses:

- request a point-in-time answer
- ask another plugin/helper for enrichment
- expose one typed service endpoint from a provider plugin

### Use L3 when the provider publishes a finite dataset and consumers need hot-path lookup

Use L3 when:

- the service publishes a full snapshot
- consumers refresh periodically
- consumers need pure local lookup afterward
- stale-but-valid cached data is better than no data

Typical L3 uses:

- cgroup metadata
- identity or lookup tables
- datasets reused heavily inside a collection loop

Do not use L3 if the caller only needs occasional typed calls and no cache.

### Use Lookup L2 When The Consumer Owns The Working Set

Use `cgroups-lookup` or `apps-lookup` when:

- the consumer already has a bounded list of keys
- the provider owns richer metadata for those keys
- a full snapshot would transfer data the consumer will not use
- the consumer can keep its own cache and query only misses

Typical flow:

- `apps.plugin` discovers live cgroup paths from live PIDs.
- It calls `cgroups-lookup` only for unknown cgroup paths.
- `network-viewer.plugin` discovers socket-owning PIDs.
- It calls `apps-lookup` only for unknown PIDs.

Lookup response order is part of the contract:

- response item `N` corresponds to request item `N`
- typed clients must reject mismatched echoed path or PID values
- decoders validate wire structure only; echoed-key validation belongs in
  the typed client layer

Lookup scale behavior is part of the Level 2 contract:

- Level 2 consumers pass typed semantic keys only; they do not split around
  transport payload budgets.
- A server that fills the current response budget marks the first unfit item
  and all following unencoded items as `PAYLOAD_EXCEEDED`.
- Level 2 clients retry `PAYLOAD_EXCEEDED` items internally and stitch the
  final logical response.
- `PAYLOAD_EXCEEDED` must not become caller-managed retry work.
- A single valid item that cannot fit by itself within the configured maximum
  payload budget is `OVERSIZED_ITEM`.
- For variable-length lookup keys, a valid key that cannot fit into one
  configured request payload is also an item-level `OVERSIZED_ITEM` when the
  codec can still represent that key in the final logical response.
- `OVERSIZED_ITEM` is final and not retriable; later items may still be
  enriched.
- C, Rust, and Go must implement the same status semantics.
- Treat `PAYLOAD_EXCEEDED` and `OVERSIZED_ITEM` as standard outcomes in every
  implementation language, not language-local behavior.

Lookup cache lifecycle:

- `UNKNOWN_RETRY_LATER` should be retried.
- `UNKNOWN_PERMANENT` can be cached until the provider generation resets.
- `HOST_ROOT` is permanent for the current provider generation.
- On generation decrease/reset, evict existing `UNKNOWN_PERMANENT` and
  `HOST_ROOT` entries before processing the new response.
- If Level 2 stitches a logical lookup response from multiple subresponses,
  every subresponse generation must match exactly. Any mismatch rejects the
  entire logical call.
- NetIPC does not support partial compatibility across provider/library
  layout differences. A method, layout, generation, echoed-key, or status
  mismatch is a rejection, not a best-effort decode.
- Do not add backward-compatibility, forward-compatibility, or mixed-generation
  shims for plugin/library drift. Netdata plugins and NetIPC providers/clients
  must match the documented contract exactly.

Wire-format footguns for lookup methods:

- request headers are 16 bytes and are not identical to response headers
- every response string has a valid offset and trailing NUL, even when empty
- response strings must not contain interior NUL bytes
- label tables start at the canonical 8-byte-aligned offset and padding
  before the table must be zero
- C code must use explicit wire-size constants; the 60-byte
  `APPS_LOOKUP` item header naturally pads to 64 bytes as a C struct

Lookup handler builder rule:

- When a `cgroups-lookup` handler echoes a path from the decoded request into
  the response, use the request-backed builder API:
  - C: `nipc_cgroups_lookup_builder_add_request_item()`
  - Rust: `CgroupsLookupBuilder::add_request_item()`
  - Go: `CgroupsLookupBuilder.AddRequestItem()`
- Use the raw `add` / `Add` APIs only for application-owned path bytes that did
  not come from the decoded request view.
- This preserves corruption checks for raw inputs while avoiding a second scan
  of already-decoded request paths in hot lookup paths.

## Netdata Integration Model

The intended Netdata pattern is:

- one producer plugin exposes one typed service
- one or more consumer plugins use L2 or L3 to consume it
- consumer refresh timing is caller-driven from the consumer's own loop

Typical role split:

- Provider plugin:
  - owns data collection
  - exposes an L2 managed server
  - fills typed response builders
- Consumer plugin:
  - uses L2 for occasional typed request/response
  - or uses L3 for periodic refresh + hot-path local lookup

Recommended placement:

- Put the server in the plugin that already owns the authoritative data.
- Put L3 caches in consumers, not in the provider.
- Keep service names stable and independent from plugin binary names.

## Netdata-Specific Glue You Must Use

This section assumes your current working tree is the Netdata repository.

When integrating into Netdata itself, these are the first files to read in the
current Netdata working tree:

- Netdata helper glue:
  - `src/libnetdata/netipc/netipc_netdata.h`
  - `src/libnetdata/netipc/netipc_netdata.c`
- Example Netdata integrations in the current working tree:
  - `src/collectors/cgroups.plugin/cgroup-netipc.c`
  - `src/collectors/ebpf.plugin/ebpf_cgroup.c`

Important ownership rule:

- `netipc_netdata.h` / `netipc_netdata.c` are Netdata integration files
- they are not part of the upstream `github.com/netdata/plugin-ipc` repo
- if the user prompt gives you a local checkout path for
  `github.com/netdata/plugin-ipc`, use that path for upstream library work
- otherwise, reason about upstream ownership by repository, not by assuming a
  fixed local filesystem location

Netdata-specific integration rules:

- include `netipc_netdata.h`, not just the raw public headers
- derive auth with `netipc_auth_token()`
- use `os_run_dir(true)` on the provider side
- use `os_run_dir(false)` on the consumer side
- treat these as a matched pair
- stale socket/SHM paths from dead processes are reclaimed automatically on
  server start, regardless of run-dir permissions; only a live server's
  endpoint blocks a new server (address-in-use)
- on POSIX each server also holds an exclusive lock on
  `{run_dir}/{service}.lock` for its whole life; the file stays after the
  server exits and must not be deleted while a server may be starting, so
  two servers that start at the same time cannot both claim the endpoint
- on POSIX the listener socket is owner-only (`0600`), so the provider and
  its consumers must run as the same user (Netdata's plugins do)
- if provider and consumer do not agree on auth token or run dir, the client
  will stay in `AUTH_FAILED` or `NOT_FOUND`

Do not invent your own auth-sharing scheme inside Netdata unless there is an
explicit product decision to do so.

## Library Constraints And Assumptions You Must Not Guess

These are core design constraints of the library. Integrators must treat them
as explicit assumptions, not as implementation details they can reinterpret.

- L2 clients and L3 caches are caller-driven objects.
  - There are no hidden background refresh threads.
  - The caller must decide when `refresh()` happens and from which execution
    context.
  - Evidence:
    - [netipc_service.h](../src/libnetdata/netipc/include/netipc/netipc_service.h)
    - `No hidden threads. Call from your own loop at your own cadence.`
- Managed servers are concurrent.
  - The server accept loop can run multiple client sessions concurrently up to
    `worker_count`.
  - When all workers are busy, a new connection waits up to 200 ms for a
    worker to finish, then is closed before HELLO_ACK, so the client's
    connect fails and it retries on its next refresh; size
    `worker_count` for the number of long-lived clients you expect.
  - A connection that never sends HELLO holds a worker for at most 5000 ms.
  - Clients can connect once the server listens. C `nipc_server_init()`
    creates the listener before it returns; Rust and Go create it inside
    `run()` / `Run()`, so code that starts a server and then its clients
    waits for Rust `listening_signal()` / Go `Listening()` (see
    [level2-typed-api.md](level2-typed-api.md#readiness)) instead of
    polling or retrying connects.
  - On Windows, a connect that finds every pipe instance busy waits up to
    1000 ms for one, never past the call or refresh deadline, then fails.
  - Stop/destroy give sessions 1000 ms to finish, then interrupt their
    blocking I/O, so a client that stopped reading cannot hold shutdown.
  - Handler code must therefore assume concurrent execution.
  - Evidence:
    - [netipc_service.h](../src/libnetdata/netipc/include/netipc/netipc_service.h)
    - `max concurrent sessions`
    - [client.go](../src/go/pkg/netipc/service/raw/client.go)
    - `goroutine per session (up to workerCount concurrently)`
- The library does not make provider-owned plugin data thread-safe.
  - If a handler reads mutable plugin state, the integration must define the
    synchronization model explicitly.
  - The library only dispatches requests. It does not protect your plugin's
    data structures for you.
- L2 clients should be treated as single-owner mutable objects unless the
  integrator adds external synchronization.
  - The only cross-thread operation provided by the public client contract is
    the abort signal, which may be triggered by a shutdown thread to release a
    call blocked in transport receive.
  - On the same L2 client object instance, do not concurrently call:
    - `refresh()`
    - blocking typed methods
    - `close()`
  - In C, public client objects hold mutable state and reusable scratch buffers
    without a public thread-safety contract.
  - In Go, public/raw clients mutate internal state and do not use internal
    locking.
  - In Rust, mutating operations require `&mut self`, which already pushes the
    caller toward serialized ownership.
  - In practice:
    - C and Go require the integrator to prevent data races explicitly
    - Rust prevents some of these mistakes at compile time, but the ownership
      model still must be designed intentionally
- L3 cgroups snapshot caches are internally synchronized and support
  concurrent refresh/read access through the explicit read-guard API.
  - Refresh builds a new snapshot privately, then publishes it under write
    synchronization.
  - Borrowed reads must follow this pattern:
    - acquire cache read guard
    - call `get` / `Get` / `guard.get`
    - consume the borrowed view or duplicate it
    - release the read guard
  - Use `dup` / `Dup` when data must survive the guard. In C, release the owned
    item with `nipc_cgroups_cache_item_free()`.
- Returned views and references have validity limits.
  - C typed response views are valid only until the next call on the same
    client context.
  - L3 borrowed cache item views are valid only while the caller holds the read
    guard that produced them.
  - Do not hold borrowed views across guard unlock, refresh/call boundaries, or
    thread handoff without duplicating the needed data first.
- One service endpoint exposes one service kind only.
  - Public L2/L3 is not a generic multi-method RPC router.
  - Do not design one endpoint that multiplexes unrelated method families.
- Platform transport differences are hidden at the public typed boundary.
  - Integrators should not branch business logic on UDS vs Named Pipe or SHM vs
    baseline.
  - Integrators still must think about data availability and semantics
    differences across operating systems.

## Public API Shape By Language

### C

Public L2/L3 config and lifecycle live in:

- [src/libnetdata/netipc/include/netipc/netipc_service.h](../src/libnetdata/netipc/include/netipc/netipc_service.h)

Current public shapes:

- client config:
  - `nipc_client_config_t`
- server config:
  - `nipc_server_config_t`
- client lifecycle:
  - `nipc_client_init()`
  - `nipc_client_refresh()`
  - `nipc_client_ready()`
  - `nipc_client_status()`
  - `nipc_client_close()`
- typed server lifecycle:
  - `nipc_server_init_typed()`
  - `nipc_server_run()`
  - `nipc_server_stop()`
  - `nipc_server_drain()`
  - `nipc_server_destroy()`
- L3 cache lifecycle:
  - `nipc_cgroups_cache_init()`
  - `nipc_cgroups_cache_refresh()`
  - `nipc_cgroups_cache_ready()`
  - `nipc_cgroups_cache_read_lock()`
  - `nipc_cgroups_cache_get()`
  - `nipc_cgroups_cache_item_dup()`
  - `nipc_cgroups_cache_read_unlock()`
  - `nipc_cgroups_cache_item_free()`
  - `nipc_cgroups_cache_status()`
  - `nipc_cgroups_cache_close()`

### Rust

The standalone Rust package uses edition 2024 and requires Rust 1.91 or newer.
Use the latest stable Rust toolchain during normal development, and preserve
compatibility with Rust 1.91 because Netdata's vendored source is compiled by
that workspace policy. Validate the complete standalone target set with:

```bash
cargo check --manifest-path src/crates/netipc/Cargo.toml \
  --all-targets --all-features --locked
```

Public typed service facade lives in:

- [src/crates/netipc/src/service/cgroups_snapshot.rs](../src/crates/netipc/src/service/cgroups_snapshot.rs)

The historical [src/crates/netipc/src/service/cgroups.rs](../src/crates/netipc/src/service/cgroups.rs) module path is a legacy import alias only.

Current public shapes:

- client:
  - `CgroupsClient::new()`
  - `refresh()`
  - `ready()`
  - `status()`
  - `call_snapshot()`
  - `close()`
- managed server:
  - `ManagedServer::new()`
  - `ManagedServer::with_workers()`
  - `run()`
  - `stop()`
- L3 cache:
  - `CgroupsCache::new()`
  - `refresh()`
  - `ready()`
  - `read_lock()`
  - `CgroupsCacheReadGuard::get()`
  - `CgroupsCacheReadGuard::dup()`
  - `status()`
  - `close()`

### Go

Public typed service facade lives in:

- [src/go/pkg/netipc/service/cgroups_snapshot/](../src/go/pkg/netipc/service/cgroups_snapshot/)

The historical [src/go/pkg/netipc/service/cgroups/](../src/go/pkg/netipc/service/cgroups/) import path is a legacy import alias only.

Current public shapes:

- client:
  - `NewClient()`
  - `Refresh()`
  - `Ready()`
  - `Status()`
  - `CallSnapshot()`
  - `Close()`
- managed server:
  - `NewServer()`
  - `NewServerWithWorkers()`
  - `Run()`
  - `Stop()`
- L3 cache:
  - `NewCache()`
  - `Refresh()`
  - `Ready()`
  - `ReadLock()`
  - `CacheReadGuard.Get()`
  - `CacheReadGuard.Dup()`
  - `CacheReadGuard.Unlock()`
  - `Status()`
  - `Close()`

### OS contract

Within each language:

- the public L2/L3 integration source should compile unchanged on Linux and
  Windows
- public L2/L3 caller code should not import platform transport packages
  directly for business logic

The library handles:

- UDS vs Named Pipe baseline transport
- POSIX SHM vs Win SHM fast path
- handshake and profile negotiation

## What Public L2/L3 Does And Does Not Expose

Public L2/L3 does expose:

- connection state
- counters
- typed calls
- typed handlers
- cache refresh / lookup

Public L2/L3 does not currently expose:

- negotiated `selected_profile`
- actual current data-plane proof such as "baseline" vs "SHM attached"
- raw handshake structures
- raw packet size
- raw transport buffers

This matters operationally:

- If a plugin needs to prove which transport is actually in use, public L2/L3
  status is not enough today.
- In that case, add integration-side observability at the plugin boundary.
  Example: log the selected profile and actual SHM-vs-baseline data plane when
  wiring the integration into Netdata, as was done in the Netdata eBPF/cgroups
  integration.

## Failure And Retry Contract

### L2 client state model

The public state machine is:

- `DISCONNECTED`
- `CONNECTING`
- `READY`
- `NOT_FOUND`
- `AUTH_FAILED`
- `INCOMPATIBLE`
- `BROKEN`

Operational meaning:

- `DISCONNECTED`
  - normal idle disconnected state
  - `refresh()` will attempt connect
- `NOT_FOUND`
  - service endpoint does not exist yet
  - `refresh()` will attempt connect again later
- `READY`
  - calls may proceed
- `BROKEN`
  - connection was previously READY and failed
  - `refresh()` will reconnect
- `AUTH_FAILED`
  - handshake auth check failed, or on Windows the pipe is owned by an
    account other than the client's own, SYSTEM or Administrators
  - this is not a transient network condition
  - fix config or auth token, or run server and client as the same account
- `INCOMPATIBLE`
  - protocol/layout/negotiation mismatch
  - this is not a transient network condition
  - fix code/config/version mismatch

Practical rule:

- treat `NOT_FOUND` and `BROKEN` as routine operational states
- treat `AUTH_FAILED` and `INCOMPATIBLE` as actionable misconfiguration or code
  mismatch

### L2 retry semantics

L2 typed calls are at-least-once:

- if a call fails and the client was previously READY:
  - disconnect
  - reconnect
  - retry
- ordinary failures retry once
- timeout and caller-requested abort are terminal for that call and are not
  retried
- overflow-driven resize recovery may reconnect multiple times while capacities
  grow
- lookup `PAYLOAD_EXCEEDED` recovery happens inside Level 2 by retrying only
  the affected suffix and stitching the final logical response
- managed servers close a session after terminal service errors such as
  `LIMIT_EXCEEDED`, `BAD_ENVELOPE`, or `INTERNAL_ERROR`; recovery is a new
  handshake on a new session

L2 typed calls are also bounded:

- a per-call timeout of zero uses the client context default
- the default client context timeout is 30000 ms
- one deadline covers the whole call, including the reconnect, handshake and
  SHM attach between attempts; a reconnect cut short by the deadline reports
  the timeout error
- `refresh()` is bounded by the client context call timeout, so a server that
  accepts but never answers cannot stall the caller's loop longer than that;
  while an abort is pending `refresh()` does not connect
- a call on a client that is not READY fails at once with the not-ready error
  (C `NIPC_ERR_NOT_READY`, Rust `NipcError::NotReady`, Go
  `protocol.ErrNotReady`)
- payload budgets and logical-call ceilings come from initialization config or
  documented defaults, not scattered hardcoded literals
- named defaults are not protocol hard limits; explicit initialization config
  is the deployment authority
- request and response payload budgets must remain consumer-tunable at
  initialization time; do not bake deployment ceilings into implementation
  paths
- lookup item-count, subcall-count, and stitched-response-byte ceilings must
  also remain initialization policy, with zero-valued config fields mapping to
  named defaults
- the deadline covers the complete logical response, including chunked
  baseline messages and SHM waits
- timeout and abort have distinct errors, so shutdown handling does not need
  to guess whether the peer disconnected
- abort is sticky until the caller clears it or closes the client/cache helper
- a call blocked waiting for its response notices an abort within 100 ms on
  every transport
- a peer that is gone (closed, crashed, or killed) is reported as a distinct
  disconnected error (C `NIPC_ERR_DISCONNECTED`, Rust
  `NipcError::Disconnected`, Go `protocol.ErrDisconnected`) after the one
  reconnect retry also fails; earlier releases reported it as `TRUNCATED` /
  "buffer too short"
- any other send/receive I/O failure is a distinct transport error (C
  `NIPC_ERR_TRANSPORT`, Rust `NipcError::Transport`, Go
  `protocol.ErrTransport`); earlier releases reported it as `TRUNCATED` or
  `NOT_READY`. `TRUNCATED` now means a short or corrupt message only
- SHM calls notice a crashed server within about 100 ms instead of waiting for
  the call timeout, and SHM servers free the worker of a crashed client within
  about 100 ms; both rely on the session socket/pipe, so do not close or
  duplicate it outside NetIPC
- NetIPC sockets, pipes and SHM descriptors are close-on-exec, so consumers
  that fork and exec children do not need to close them in the child
- the transport-level `nipc_shm_owner_alive` / `ShmContext::owner_alive` /
  `OwnerAlive` helper was removed: it could not detect a replaced region and
  was wrong across PID namespaces

Implication:

- server handlers must be duplicate-safe
- do not design exactly-once business semantics around L2 calls
- shutdown paths can abort a blocked call, but normal shared-client access
  still needs external synchronization in C and Go

### SHM preparation failure

Current required behavior:

- Linux servers allocate the complete file-backed SHM region before mapping or
  publishing it
- if backing-store allocation fails, including `ENOSPC`, SHM preparation returns a
  normal allocation-stage error; it must not reach a mapped write or terminate the host
  process with `SIGBUS`
- managed servers create SHM only for a handshake that selected an SHM profile, after
  authorization and limit checks and before HELLO_ACK, sized from the final limits;
  baseline sessions and rejected clients create no region
- on preparation failure, managed servers drop that profile within the same handshake
  and select again, continuing over baseline when baseline is configured
- an explicitly SHM-only configuration has no fallback transport and may reject or
  retry the session
- Linux sandbox/seccomp policy must allow `fallocate` or arrange an ordinary errno
  return; `KILL_PROCESS`/`KILL_THREAD` terminate, and `TRAP` requires host-level
  `SIGSYS` emulation that NetIPC does not install; `USER_NOTIF`/`TRACE` supervisor
  behavior is outside the transport contract, so strict custom allowlists must include
  `fallocate`
- native Windows and `MSYSTEM=MSYS` use committed page-file-backed mappings; mapping
  creation or view failures follow the existing Windows SHM preparation error path

### SHM attach failure

Current required behavior:

- if handshake selects SHM and the client cannot attach SHM locally:
  - close that session
  - remove SHM from future proposals for that client context
  - reconnect with a new handshake
  - continue on baseline if that reconnect succeeds
- a call deadline that ends the attach wait keeps SHM enabled once; the
  second time in a row, with the session still connected, counts as an
  attach failure, so a region that never becomes attachable costs at most
  two calls that end at their deadline
- a server that closes the session during the attach wait is not an
  attach failure: the connect fails and SHM stays enabled

This is not same-session fallback.

Normative reference:

- [level1-wire-envelope.md](level1-wire-envelope.md)
- [level1-transport.md](level1-transport.md)

### L3 refresh behavior

L3 refresh:

- drives the underlying L2 client
- requests a fresh typed snapshot
- rebuilds the local cache on success
- preserves the previous cache on failure

Practical rule:

- `Ready()` on L3 means "has usable cached data"
- it does not mean "currently connected"

## Logging And Observability Best Practices

### What to log

For any real Netdata integration, log at least:

- service name
- whether the component is acting as client or server
- state transitions
- first successful connect
- repeated refresh/call failures with suppression or rate limiting
- first successful cache population
- cache item counts / generation on successful snapshot refresh

For failure logs, include:

- current client state
- whether the failure happened during `refresh()` or a typed call
- whether previous cached data was preserved
- the public error/status class

### What not to spam

Do not log every successful refresh or every successful call in steady state.

Prefer:

- log on state change
- log on first success
- log every Nth repeated failure, or on first failure after success

### Transport profile logging

Because public L2/L3 does not currently expose negotiated profile/data-plane
status, use this rule:

- if the integration needs human-verifiable transport proof, add explicit
  integration-side logs near the plugin boundary
- log both:
  - negotiated profile if available in that integration path
  - actual data-plane use if the integration can observe SHM attach success

Do not invent transport-state logs from public L2/L3 status if the information
is not actually exposed there.

## Refresh Strategy Guidelines

### L2-only clients

Use L2 directly when:

- calls are occasional
- you do not need a hot-path local cache
- stale local data is not useful

Recommended pattern:

- initialize once at startup
- call `refresh()` from the plugin loop
- call typed methods only when `Ready()` is true
- tolerate `NOT_FOUND` and continue operating without the enrichment

### L3 clients

Use L3 when:

- refresh cadence is much lower than lookup cadence
- the plugin needs frequent in-memory lookup between refreshes
- the consumer can afford holding a local owned copy of the provider snapshot

Recommended pattern:

- initialize once at startup
- refresh from the plugin’s normal loop
- do all hot-path lookup against the local cache only
- preserve old cache on failure
- do not trigger refresh from the hot path
- if refresh is repeatedly failing, add caller-side backoff or suppression
  instead of tight retry loops

Operational note:

- L3 caches keep an owned copy of the current dataset in the consumer address
  space
- for large datasets, treat cache size and rebuild cost as part of the
  integration design

### Provider server loops

Recommended pattern:

- initialize the managed server once
- run it in the plugin’s server thread
- stop it cleanly on shutdown
- use graceful drain where shutdown correctness matters

### Function-only / on-demand consumers

Some Netdata plugins do not have a normal background refresh loop. They answer
functions on demand and may emit many rows in one request.

Use this rule:

- if one function call will render many enriched rows, do not do one L2 call
  per row
- prefer one refresh at function entry, then pure local lookup while rendering
- that usually means:
  - L3 snapshot/cache if the provider publishes a finite dataset
  - or a local temporary map built from one L2 response if you intentionally do
    not want a persistent cache

Typical example:

- a plugin that renders a large table keyed by PID, cgroup id, interface name,
  or socket identity should usually refresh once and then look up locally
- a plugin that only asks one occasional question can stay on direct L2

Concurrency note:

- if the function endpoint itself may run concurrently, do not let multiple
  invocations race on the same mutable client or cache object
- either:
  - give each invocation its own temporary client/cache object
  - or protect a shared object with one explicit synchronization strategy

## How To Add A New Typed Service

This is the critical workflow for extending the upstream source-of-truth library
at `github.com/netdata/plugin-ipc`.

### Step 1: decide whether a new service is really needed

Ask:

- Is this a new service kind, or just another consumer of an existing one?
- Is it request/response, or full-snapshot publication?
- Does the consumer need L2 or L3?
- Does the hot path need a local owned cache?

If it is just another consumer of an existing typed service, do not add a new
wire method.

### Step 2: define the service contract first

Before code:

- define the service name
- define request and response semantics
- define whether the service is:
  - fixed-size request/response
  - variable-size structured response
  - full-snapshot response
- define duplicate-call safety
- define who owns authoritative data
- define whether consumers need L3

Also decide these up front:

- the lookup key the consumer will actually need in the hot path
- whether the response is complete or may be truncated
- whether the provider must expose freshness metadata
- whether the key is stable across namespaces or process reuse

If you do not decide these before code, you will usually redesign the wire
format later.

### Step 2.5: split ownership before implementation

For a new typed service, there are usually two layers of work:

- upstream source-of-truth work in `github.com/netdata/plugin-ipc`
  - method code
  - codec
  - typed dispatch
  - public typed facade
  - optional L3 cache
  - tests in C, Rust, and Go
- Netdata integration work in the current working tree
  - provider handler logic
  - consumer refresh / lookup wiring
  - plugin lifecycle wiring
  - plugin logs
  - build-system integration

Practical rule:

- if the public typed API does not already expose your new service kind, do the
  upstream library work in `github.com/netdata/plugin-ipc` first
- only after the upstream source commit has passed or been explicitly triaged
  through the Netdata vendoring preflight, wire the provider and consumer into
  Netdata

### Step 2.6: run the Netdata vendoring preflight

Before copying, syncing, or merging NetIPC source files into a Netdata checkout,
check the source repository state first. This check is mandatory even when the
request only says to vendor or sync files.

Required evidence:

- candidate `plugin-ipc` source commit
- GitHub Actions/check-run status for that commit
- GitHub code-scanning open-alert summary
- Dependabot open-alert summary
- secret-scanning open-alert summary
- last vendored baseline:
  - matching `plugin-ipc` source commit
  - matching Netdata vendoring commit
- two-way gap analysis:
  - upstream changes since the baseline
  - downstream vendored-copy changes since the baseline
- migration plan for every drift class

Required outcome:

- proceed only when CI/checks are green and scanner findings are absent or
  already triaged
- block vendoring when CI is failing, pending, cancelled, timed out, or scanner
  findings are untriaged
- block vendoring when the last vendored baseline is unknown, either direction
  has unexplained NetIPC drift, or no migration plan exists
- if the user accepts risk for a known false positive or open finding, record
  the evidence and decision in the active SOW before touching Netdata

Migration plan rules:

- preserve Netdata-only wrappers, workspace/package files, and import-path
  rewrites
- backport any valid Netdata vendored-source fix into `plugin-ipc` before
  copying source back to Netdata
- overwrite obsolete downstream drift only after explaining why upstream source
  is authoritative
- stop for user decision when both sides changed the same behavior in different
  ways

After the preflight and migration plan pass, use the project vendor tools and
record their results:

- `bash ./diff-netdata-vendor.sh /path/to/netdata`
- `bash ./vendor-to-netdata.sh /path/to/netdata`
- `bash ./diff-netdata-vendor.sh /path/to/netdata`

### Step 3: add the typed codec in all three languages

This is a hard requirement.

You must add the typed request/response codec consistently across:

- C
- Rust
- Go

Typical tasks:

- add method code constants
- add typed request/response structs or views
- add encode/decode helpers
- add builder helpers if the response is variable-sized or snapshot-based
- add dispatch helper(s)

Current patterns to mirror:

- C:
  - [netipc_protocol.h](../src/libnetdata/netipc/include/netipc/netipc_protocol.h)
  - [netipc_protocol.c](../src/libnetdata/netipc/src/protocol/netipc_protocol.c)
- Rust:
  - [src/crates/netipc/src/protocol/](../src/crates/netipc/src/protocol/)
- Go:
  - [src/go/pkg/netipc/protocol/](../src/go/pkg/netipc/protocol/)

Do not add the method in only one language.

Reality check:

- if the new integration introduces a new structured wire contract, the work is
  incomplete until the structured codec exists in:
  - C
  - Rust
  - Go
- a review that accepts the new service in only one language is wrong
- do not continue to typed integration wiring in Netdata until this step is
  complete in all three languages

### Step 4: add L2 raw helpers

Once the codec exists:

- add typed raw client call support
- add typed dispatch support on the server side
- add envelope validation for the new method code
- in Rust, put dedicated typed raw call and dispatch adapter code in a
  service/method-specific file under `src/crates/netipc/src/service/raw/`;
  keep shared retry, transport send/receive, and managed-server
  infrastructure in shared raw files

Patterns to mirror:

- Rust raw client/server:
  - [src/crates/netipc/src/service/raw.rs](../src/crates/netipc/src/service/raw.rs)
  - [src/crates/netipc/src/service/raw/](../src/crates/netipc/src/service/raw/)
- Go raw client/server:
  - [src/go/pkg/netipc/service/raw/](../src/go/pkg/netipc/service/raw/)
- C managed server / typed call path:
  - [src/libnetdata/netipc/src/service/](../src/libnetdata/netipc/src/service/)

Reality check:

- in C today, `nipc_server_init_typed()` is still wired for the existing typed
  production service
- a brand-new typed service therefore requires upstream library work before a
  Netdata plugin can consume it through the public typed API

### Step 5: add the public typed service facade

If the service is intended for real plugin integration, do not stop at raw
helpers.

Add a public typed facade like the current `cgroups-snapshot` service:

- public service-level config types
- public typed client
- public typed managed server
- public typed handler type
- optional public typed cache if the service is snapshot-based

This is what Netdata plugin code should consume.

### Step 6: add L3 only if the data model needs it

Add L3 only if:

- the service returns a finite dataset snapshot
- the consumer wants local owned lookup after refresh

Do not add L3 for ordinary point request/response methods.

### Step 7: add tests before claiming the service is ready

You need:

- codec tests
- malformed decode tests
- dispatch tests
- typed L2 client/server tests
- cross-language interop tests
- Linux and Windows coverage
- if L3 exists:
  - refresh success tests
  - refresh failure preserves cache tests
  - reconnect/recovery tests
  - lookup tests

## How To Integrate A New Service Into Netdata

### Server integration checklist

1. Put the server in the plugin that owns the authoritative data.
2. Keep the service name stable and explicit.
3. Expose one service endpoint for one request kind only.
4. Make the handler duplicate-safe.
5. Make startup independent from consumers.
6. Add supportable logs for:
   - start
   - stop
   - first client success if needed
   - repeated failures with suppression

### Provider synchronization checklist

Do not skip this.

Managed server handlers run outside the plugin's main collection loop. If the
provider reads mutable plugin-owned state, you must define the synchronization
model explicitly.

Choose one of these patterns:

- lock the provider's authoritative state while copying the data needed for the
  response
- publish a stable snapshot from the provider loop and let the handler serve
  that published snapshot

Prefer:

- copy-under-lock, build-after-unlock

That keeps the lock hold time short and avoids making response serialization a
collector hot-path stall.

Do not:

- iterate live mutable structures lock-free from a worker thread
- hold a global collector lock while doing large response serialization

### Client and cache concurrency checklist

Do not skip this either.

Public L2 clients are mutable objects. Public L3 cgroups caches are guarded
snapshot objects.

Use these rules:

- do not call `refresh()` concurrently on the same client object
- do not call blocking typed methods concurrently on the same client object
  unless that specific API explicitly promises it
- use L3 cache read guards for all borrowed cache access
- do not use borrowed cache views after unlocking the read guard
- duplicate/copy the borrowed view when data must survive unlock or move to
  another thread
- do not share C/Rust response views across threads without copying the needed
  data
- if multiple threads need the same enrichment data:
  - either give each thread its own L2 client/cache object
  - or share one L3 cache through its read-guard API

Practical consequences:

- a function-only consumer should usually refresh once, then do all lookups from
  one read-guarded local snapshot while rendering
- if a plugin has one hot path and one refresh path on different threads, the
  cache ownership and handoff model must be designed explicitly
- if you need lock-free read paths, publish immutable snapshots instead of
  refreshing a shared mutable cache in place

### Client integration checklist

1. Initialize once at startup.
2. Do not assume the provider is already running.
3. Drive `refresh()` from the plugin’s own loop.
4. Treat `NOT_FOUND` as normal.
5. Treat `AUTH_FAILED` / `INCOMPATIBLE` as actionable breakage.
6. If you need hot-path lookup, build an L3 cache.
7. If you need only occasional typed requests, use L2 directly.

For function-only consumers:

- refresh once at function entry if the response will render many rows
- render from local lookup after that
- degrade to "unknown" or preserved stale cache when enrichment is absent
- do not issue one IPC call per rendered row

### Provider/consumer ownership checklist

- Provider owns:
  - data collection
  - typed handler logic
  - response construction
- Consumer owns:
  - refresh cadence
  - local cache policy
  - degradation behavior when provider is absent

### Generic design checks before coding

Before you define a new service or integrate one into a plugin, answer these:

- Data availability:
  - does the provider have equivalent data on Linux and Windows?
  - if not, what is the documented behavior on the weaker platform?
- Identity:
  - is the lookup key stable enough?
  - do you need namespace identity, start-time identity, or another discriminator
    in addition to a simple pid/name/hash?
- Completeness:
  - can the dataset be truncated or partial?
  - how does the consumer detect that?
- Freshness:
  - how stale can cached data be before it becomes misleading?
  - what does the consumer show when enrichment is absent or stale?
- Concurrency:
  - which thread owns refresh?
  - which thread owns lookup?
  - does the provider read live mutable state, and how is that synchronized?
- Failure behavior:
  - what happens on `NOT_FOUND`, `BROKEN`, `AUTH_FAILED`, and `INCOMPATIBLE`?
  - what is routine and what is actionable?
- Observability:
  - what must be logged once, on state change, and on repeated failure?
  - if transport proof matters, where will that be logged at the integration
    boundary?

## Platform Notes

### Linux / POSIX

- baseline transport is UDS `SOCK_SEQPACKET` on Linux and UDS `SOCK_STREAM`
  carrying the same packets on macOS and FreeBSD
- fast path is POSIX SHM, on Linux and FreeBSD (Go: FreeBSD amd64 and 386
  only)
- on macOS, and for Go on other FreeBSD architectures, every session uses the
  UDS baseline: the handshake drops SHM profiles from any configuration, so the
  same caller configuration works everywhere
- on FreeBSD, SHM needs a run directory on tmpfs or UFS: ZFS rejects the
  region reservation (`posix_fallocate` returns `EINVAL`), so a server with
  its run directory on ZFS serves baseline only
- macOS and FreeBSD use a `SOCK_STREAM` baseline that carries the same
  packets, with the same API, handshake and profile bit (macOS has no
  `SOCK_SEQPACKET`; FreeBSD 15 `SOCK_SEQPACKET` does not keep NetIPC's packet
  boundaries). FreeBSD keeps SHM; macOS has none. The packet size defaults
  to 256 KiB regardless of `SO_SNDBUF`; a smaller configured packet size
  still applies. A receive that
  fails after reading part of a message (timeout, abort, oversized or
  malformed message) ends further receives on that session; sends still work,
  and the L2 client reconnects as for any broken session. A full listen backlog
  refuses a connect at once (macOS and FreeBSD), so size `backlog` for bursts
  of clients. On macOS the listener binds through a private `{service}.d`
  directory in the run directory; a leftover one from a crashed server is
  removed on start.

### Windows

- baseline transport is Named Pipe
- fast path is Windows SHM
- pipes and SHM objects grant access only to SYSTEM, Administrators and the
  server's own account, and refuse remote (SMB) clients: run server and
  clients as the same account (Netdata: LocalSystem)

### Cross-platform rule

For L2/L3 caller code:

- do not write separate plugin business logic for Linux and Windows unless the
  business semantics truly differ
- if you find yourself branching on transport details in public typed caller
  code, the design is probably wrong

### Data availability and semantics

Transport is abstracted. Data semantics are not.

Integrators must check and document:

- whether the provider can produce equivalent data on Linux and Windows
- whether the same field means the same thing on both operating systems
- whether one platform has weaker identifiers, weaker timing precision, or
  missing counters
- whether a consumer should:
  - degrade gracefully
  - expose partial capability
  - or reject the integration on the weaker platform

Do not assume that because the IPC layer is cross-platform, the provider's data
model is automatically cross-platform too.

## Anti-Patterns

Avoid these:

- using L1 directly in ordinary plugin business logic when L2 or L3 fits
- designing non-idempotent handlers without accounting for at-least-once retry
- assuming the provider exists at startup
- assuming SHM will always be used
- assuming public L2/L3 status exposes transport-profile proof
- doing cache rebuild logic in every consumer separately when the pattern is a
  reusable L3 helper
- exposing raw payload buffers or transport scratch to plugin-facing callers
- adding a generic multi-method public service facade instead of one service
  kind per endpoint

## Minimal Decision Tree

Use this when starting new work:

1. Do I need direct transport control or malformed-envelope testing?
   - yes: use L1
   - no: continue
2. Do I need typed request/response only?
   - yes: use L2
   - no: continue
3. Do I need periodic snapshot refresh plus hot-path local lookup?
   - yes: use L3
4. Is there already a public typed service for this?
   - yes: integrate it
   - no: extend codec + raw helpers + public typed facade

5. Is my consumer on-demand but about to render many rows?
   - yes: refresh once, then use local lookup
   - if the provider publishes a finite dataset, that usually means L3

## Assistant Execution Checklist

When an assistant is asked to add a new Netdata integration using this library,
it should:

1. Identify the producer plugin and consumer plugin(s).
2. Decide whether the job is L1, L2, or L3.
3. Verify whether an existing typed service already solves it.
4. If not, define the typed service contract first.
5. Extend the structured codec and typed dispatch in C, Rust, and Go in
   `github.com/netdata/plugin-ipc`.
   - Do not stop after editing only one language.
   - Do not wire only the vendored copy in Netdata and defer upstream work.
6. Before vendoring into Netdata, check source CI and GitHub code/security
   scanner status, run the two-way gap analysis, create a migration plan, and
   record the result in the active SOW.
7. Add the public typed facade, not just raw helpers.
8. Add L3 only if the dataset needs local owned cache + lookup.
9. Add tests for codec, L2, interop, and L3 if applicable.
   - Correctness tests synchronize on events (listening signal, handler
     flags, session exits), never on sleeps or retry loops; fuzz and
     stress tests go behind `tests/run-extended-fuzz.sh` /
     `tests/run-extended-stress.sh`.
10. Add operational logs at the plugin boundary.
11. Validate Linux and Windows behavior before claiming the integration is ready.
   - Run long local validation and benchmarks through
     `tests/run-low-priority.sh` or the repository test scripts, which self-run
     at low scheduler priority.
12. State the provider synchronization model explicitly.
13. State the client/cache ownership model explicitly.
14. Verify view/reference validity boundaries before sharing any returned data.
15. Check platform-specific data availability before finalizing the schema.

## Do Not Miss These

Before implementation is accepted, confirm all of these explicitly:

- The library constraints and assumptions were read and followed.
- The service remains payload-agnostic at the skill level; plugin-specific
  schema content was decided separately by the integrator.
- The upstream-vs-Netdata ownership split is clear.
- Source CI and GitHub code/security scanner status were checked before any
  Netdata vendoring, and any failures/findings were fixed, triaged, or
  explicitly risk-accepted in the active SOW.
- The last source-to-Netdata vendoring baseline was identified.
- Upstream changes since the baseline and downstream vendored-copy changes since
  the baseline were both analyzed.
- A migration plan exists for every upstream and downstream drift class.
- The provider's shared mutable data has an explicit synchronization model.
- The client or cache object has an explicit ownership/concurrency model.
- No code performs concurrent blocking typed calls on the same L2 client object
  without external synchronization.
- L3 cache borrowed views are accessed only under the cache read guard, and any
  data needed after unlock is duplicated first.
- No response view or cache item reference is held past its validity boundary.
- Startup ordering, retry states, and degradation behavior are documented.
- Platform-specific data availability and semantic differences were checked.
- Transport observability, if needed, is logged at the integration boundary.

## Final Rule

The library exists to keep Netdata plugin integrations:

- typed
- service-oriented
- transport-agnostic at the caller boundary
- resilient to startup ordering and provider restarts
- supportable in production

If a proposed integration makes plugin business logic reason about transport
internals, raw payload bytes, plugin identity, or exactly-once semantics, stop
and redesign it.
