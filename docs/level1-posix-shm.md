# Level 1: POSIX SHM Transport Contract

## Purpose

This document defines the shared memory region layout, synchronization
protocol, and lifecycle rules for the POSIX SHM transport on Linux and
FreeBSD.
All implementations (C, Rust, Go) must use this exact layout and
synchronization protocol to interoperate on the same shared region.

This transport runs on Linux and FreeBSD. C and Rust support it on every
FreeBSD architecture; Go supports it on FreeBSD amd64 and 386 only. macOS,
and Go on other FreeBSD architectures, fall back to UDS baseline. Where SHM
is not supported the C and Go SHM APIs remain available and return an
"unsupported" error (`NIPC_SHM_ERR_UNSUPPORTED`, `ErrShmUnsupported`); the
Rust crate compiles the POSIX SHM module only on Linux and FreeBSD.

The platforms differ only in the system calls behind three operations; the
region layout and the protocol are the same:

| Operation | Linux | FreeBSD |
|---|---|---|
| Wait on a signal word | `futex(FUTEX_WAIT)` | `_umtx_op(UMTX_OP_WAIT_UINT)` |
| Wake waiters | `futex(FUTEX_WAKE)` | `_umtx_op(UMTX_OP_WAKE)` |
| Reserve the region file | `fallocate(fd, 0, 0, size)` | `posix_fallocate(fd, 0, size)` |

On FreeBSD the shared (not `_PRIVATE`) umtx operations are required: they
key on the mapped object, so a wake reaches waiters in other processes.

## Region file path

```
{run_dir}/{service_name}-{session_id:016x}.ipcshm
```

Where `session_id` is the server-assigned session identifier from the
hello-ack payload, formatted as a zero-padded 16-character lowercase
hex string.

Each session gets its own SHM region. Multiple concurrent clients each
have independent regions with independent request/response areas,
sequence numbers, and futex signal words.

Created by the server via `open` + a reserving allocation (Linux `fallocate`,
FreeBSD `posix_fallocate`) on a filesystem path.
The complete range is allocated before it is mapped, so capacity exhaustion is
reported as a normal creation error instead of a later `SIGBUS` during mapped access.
The client opens the same path after the handshake negotiates an SHM
profile, using the `session_id` received in the hello-ack.

## Profile bits

| Bit | Value | Name | Synchronization |
|-----|-------|------|-----------------|
| 1 | `0x02` | SHM_HYBRID | Spin + futex |
| 2 | `0x04` | SHM_FUTEX | Futex only (reserved) |

SHM_HYBRID is the current active profile. SHM_FUTEX is reserved for
potential future use.

## Region layout

The shared memory region is a contiguous mapped area with three sections:

```
[Header: 64 bytes, offset 0]
[Request area: request_capacity bytes, 64-byte aligned]
[Response area: response_capacity bytes, 64-byte aligned]
```

All offsets within the region are 64-byte aligned
(`NETIPC_SHM_REGION_ALIGNMENT = 64`).

## Region header (64 bytes)

| Offset | Size | Type | Field | Atomic | Description |
|--------|------|------|-------|--------|-------------|
| 0 | 4 | u32 | magic | no | Must be `0x4e53484d` ("NSHM") |
| 4 | 2 | u16 | version | no | Must be `3` |
| 6 | 2 | u16 | header_len | no | Must be `64` |
| 8 | 4 | i32 | owner_pid | no | PID of server process |
| 12 | 4 | u32 | owner_generation | no | Generation counter for PID reuse detection |
| 16 | 4 | u32 | request_offset | no | Byte offset from region start to request area |
| 20 | 4 | u32 | request_capacity | no | Size of request area in bytes |
| 24 | 4 | u32 | response_offset | no | Byte offset from region start to response area |
| 28 | 4 | u32 | response_capacity | no | Size of response area in bytes |
| 32 | 8 | u64 | req_seq | yes | Request sequence number |
| 40 | 8 | u64 | resp_seq | yes | Response sequence number |
| 48 | 4 | u32 | req_len | yes | Current request message length |
| 52 | 4 | u32 | resp_len | yes | Current response message length |
| 56 | 4 | u32 | req_signal | yes | Request futex word |
| 60 | 4 | u32 | resp_signal | yes | Response futex word |

Total: 64 bytes. Enforced by compile-time assertion.

### Constants

| Name | Value |
|------|-------|
| REGION_MAGIC | `0x4e53484d` |
| REGION_VERSION | `3` |
| REGION_ALIGNMENT | `64` bytes |
| DEFAULT_SPIN_TRIES | `128` |

## Capacity derivation

Request and response area capacities are derived from the negotiated
directional limits:

- `request_capacity` = maximum request message size (header + max
  request payload including batch overhead)
- `response_capacity` = maximum response message size (header + max
  response payload including batch overhead)

Both are rounded up to the region alignment boundary.

These capacities are fixed for the lifetime of the current SHM session.
Level 1 does not resize a mapped region in place. If higher layers later
reconnect with larger learned limits, the new session gets a new
`session_id`, a new SHM file, and capacities derived from that new
handshake.

## Publication protocol

SHM uses a publish/consume model with one in-flight message per
direction. Each direction has its own sequence number, length, and
signal word.

### Client sends a request

1. Write the complete message (outer header + payload) into the request
   area starting at `request_offset`.
2. Store the message length in `req_len` (atomic release).
3. Increment `req_seq` (atomic release) to publish the request.
4. Wake the server by writing to `req_signal` and calling
   `futex(FUTEX_WAKE)` on it.

### Server receives a request

1. Spin up to `DEFAULT_SPIN_TRIES` iterations checking if `req_seq`
   has advanced (atomic acquire).
2. If the sequence has not advanced after spinning, block on
   `futex(FUTEX_WAIT)` on `req_signal` with a timeout.
3. Once `req_seq` has advanced, read `req_len` (atomic acquire).
4. If `req_len` is 0, report a protocol error — `send` rejects
   zero-length messages, so this indicates SHM corruption.
5. Validate `req_len` against `request_capacity`. If `req_len` exceeds
   the capacity, discard the message and report an error. This prevents
   out-of-bounds reads from a malicious or buggy peer.
6. Read the message bytes from the request area.

### Server sends a response

1. Write the complete response message into the response area starting
   at `response_offset`.
2. Store the message length in `resp_len` (atomic release).
3. Increment `resp_seq` (atomic release) to publish the response.
4. Wake the client by writing to `resp_signal` and calling
   `futex(FUTEX_WAKE)` on it.

### Client receives a response

1. Spin up to `DEFAULT_SPIN_TRIES` iterations checking if `resp_seq`
   has advanced (atomic acquire).
2. If the sequence has not advanced after spinning, block on
   `futex(FUTEX_WAIT)` on `resp_signal` with a timeout.
3. Once `resp_seq` has advanced, read `resp_len` (atomic acquire).
4. If `resp_len` is 0, report a protocol error (SHM corruption).
5. Validate `resp_len` against `response_capacity`. If `resp_len`
   exceeds the capacity, discard the message and report an error.
5. Read the message bytes from the response area.

## Memory ordering

- All sequence number and length stores use **release** ordering.
- All sequence number and length loads use **acquire** ordering.
- The sequence number increment acts as the publication fence: all
  payload bytes must be visible before the sequence advances.
- The reader must observe the sequence advance before reading payload
  bytes.

## Spin and wait

The hybrid synchronization model spins first, then falls back to
kernel-assisted blocking:

1. **Spin phase**: check the sequence number in a tight loop for up to
   `spin_tries` iterations. Each iteration should include a CPU pause
   hint (`PAUSE` on x86, equivalent on other architectures) to avoid
   starving the peer.
2. **Wait phase**: if spinning did not observe a sequence advance,
   block on `futex(FUTEX_WAIT, &signal_word, expected_value, timeout)`.
3. The publisher always calls `futex(FUTEX_WAKE)` after advancing the
   sequence, regardless of whether the consumer is spinning or waiting.

On FreeBSD the wait is `_umtx_op(UMTX_OP_WAIT_UINT)` with a relative
`struct _umtx_time` on `CLOCK_MONOTONIC` (its size passed in the `uaddr`
argument), and the wake is `_umtx_op(UMTX_OP_WAKE)`. A wait whose expected
value is already stale returns success at once, where a Linux futex returns
`EAGAIN`. Both are spurious-wakeup-safe because the consumer re-checks the
sequence number after every return.

Linux futex timeout arguments must use the selected syscall's ABI, not assume
that libc's `struct timespec` has the same layout. In particular, 32-bit libc
may use 64-bit seconds while the legacy syscall expects two 32-bit fields.
All receive budgets are unsigned 32-bit milliseconds: their relative seconds
fit in the legacy field, so implementations can retain the legacy syscall on
older kernels by explicitly marshalling its fields. Time64-only syscall ABIs
require two 64-bit fields. Timeout zero still means an infinite wait (a null
timeout pointer). This is local syscall marshalling; the shared region layout
and cross-language wire contract are unchanged.

The spin count is a performance tuning parameter. The default of 128
balances throughput against CPU usage on production VMs. Higher values
increase maximum throughput but also increase CPU consumption at low
request rates.

## Single in-flight constraint

The current SHM layout supports exactly one in-flight message per
direction. The client must wait for the response before sending the
next request. Pipelining on SHM is achieved at the batch level: pack
multiple items into one batch message, send it as one publication,
receive one batch response.

This is an implementation constraint of the current layout, not a
protocol prohibition.

## Region lifecycle

### Server creates a per-session region

The server creates one SHM region per accepted session, inside the
handshake: after HELLO validation, authorization, profile selection and
the limit checks pick an SHM profile, and before HELLO_ACK. Baseline
sessions and rejected handshakes create no region. The region is sized
from the final request and response payload limits plus the message
header. The region path is derived from the `session_id` assigned to
the handshake.

1. Derive the region path: `{run_dir}/{service_name}-{session_id:016x}.ipcshm`.
2. Create the file via `open(O_RDWR | O_CREAT | O_EXCL, 0600)`.
   `O_EXCL` ensures no collision with an existing region. Then `fchmod`
   the descriptor to 0600: the file takes `0600 & ~umask`, and a umask
   without owner read or write would stop the client from attaching
   read-write.
3. Allocate the required size (header + request area + response area) with
   native Linux `fallocate(fd, 0, 0, size)` or FreeBSD
   `posix_fallocate(fd, 0, size)` (which returns its error number instead of
   setting `errno`). Retry `EINTR`; any other failure
   aborts SHM preparation, closes and unlinks the new region, and reports the
   allocation-stage transport error. Do not fall back to sparse `ftruncate`
   or an allocation mechanism without the same reservation guarantee.
4. `mmap` the region with `MAP_SHARED`.
5. Zero the complete mapped region, then write the header: magic, version,
   header_len, owner_pid, owner_generation, offsets, capacities. Initialize
   all atomic fields to zero.
6. The region is now ready for the client.

A successful native allocation guarantees that later writes within the region do not
fail because the backing filesystem is out of space. `ENOSPC`, quota exhaustion,
unsupported allocation, and other allocation failures are reported through the
allocation-stage error (`NIPC_SHM_ERR_ALLOCATE`, `ShmError::Allocate`, or
`ErrShmAllocate`). C preserves the allocation `errno`; Rust and Go carry the OS cause
in their error values. Managed services remove SHM from that session's negotiation and
continue over baseline when baseline is configured. An explicitly SHM-only service has
no fallback transport and may reject or retry the session.

FreeBSD ZFS does not support `posix_fallocate` and rejects it with `EINVAL`, so
a server whose run directory is on ZFS (for example Netdata's default
`/var/run/netdata` on a ZFS-root install) never prepares SHM and serves every
session over baseline. tmpfs and UFS reserve the space and report exhaustion as
`ENOSPC`. To get SHM on such a system, point the run directory at tmpfs or UFS
(Netdata: `NETDATA_RUN_DIR`).

Linux runtime sandboxes must allow the `fallocate` system call or arrange for it to
return an ordinary error such as `EPERM`, `ENOSYS`, or `EOPNOTSUPP`. NetIPC can convert
an error return into SHM disablement and baseline fallback. Seccomp `KILL_PROCESS` and
`KILL_THREAD` terminate instead; `TRAP` delivers `SIGSYS` before NetIPC receives an
error. NetIPC deliberately installs no process-global `SIGSYS` emulation handler, so it
cannot automatically fall back for those actions. `USER_NOTIF` and `TRACE` behavior
depends on an external supervisor or tracer and is outside this transport contract.
Strict custom syscall allowlists must therefore add `fallocate` before enabling Linux
SHM profiles.

Client attach does not repeat allocation. Every conforming server allocates and zeroes
the complete region before it publishes a valid header or completes SHM negotiation.
An older server that fails while backing or zeroing the region cannot advertise a
usable SHM session; an older server that successfully advertises SHM has already
touched every region page.

The server must track all active per-session SHM regions so they can
be cleaned up on session close and server shutdown.

If a later reconnect negotiates larger capacities, the server creates a
new SHM file for the new session instead of resizing the old file in
place.

### Client attaches to the region

1. Derive the region path using the `session_id` from the hello-ack.
2. Open the `.ipcshm` file.
3. Validate the file size (must be >= header_len).
4. `mmap` the region.
5. Validate the header: magic, version, header_len.
6. Read offsets and capacities from the header and validate them: both
   offsets at or after the aligned header end, both capacities non-zero,
   all four values 64-byte aligned, the response area starting at or after
   the aligned end of the request area, and both areas ending within the
   file. Area ends are computed without wrapping (for example in 64-bit
   arithmetic), so a forged header cannot pass on 32-bit platforms. A
   violation is a bad-size error.
7. The client is now ready to publish requests and consume responses.

The server creates the region in place: create with mode 0600, `fchmod`
to 0600 (the umask may have narrowed the create), zero-fill, then write the
header. Until it finishes, the client can see a missing file, a file it may
not open yet (`EACCES` before the `fchmod`), an undersized file, a zero
magic, or a header whose ring offsets and capacities are not written yet.
So any failure to open the file, an undersized file, any magic mismatch,
and a ring offset inside the header or a zero ring capacity are retried
until the deadline; every other error (version, header length, rings that
overflow or do not fit the file, mapping) fails the attach at once. A permanent open or
magic error costs at most the attach wait, bounded by the fallback rule in
`level2-typed-api.md`. Between retries the client probes the
session socket (see "Peer liveness"); if the server already closed it
(refused at worker capacity, or died), the client stops retrying, reports
the connect as failed, and keeps SHM enabled for its next connect. The
probe runs before each deadline check, so a server that closed the socket
is never taken for an attach failure, whichever deadline ends the wait.
When the call deadline ends the wait, SHM also stays enabled, except that
the second such wait in a row with the session still connected fails the
attach (`level2-typed-api.md`). When the attach timeout ends the wait first
(it is shorter than the call's remaining time) with the session still
connected, the attach fails; a tie between the two counts as the call
deadline.

### Peer liveness

The UDS session socket stays open for the whole SHM session. SHM waits
cannot see a peer that exits, but the kernel closes that process's socket
end, so the socket is the dead-peer signal for both sides:

- The probe is a zero-wait `poll()` for `POLLHUP`, `POLLERR`, `POLLNVAL`
  (and `POLLRDHUP` where available); readable data is checked with a
  non-blocking `MSG_PEEK` receive, where 0 bytes means end of stream. No
  data flows on the socket during an SHM session.
- It runs only after a wait slice expires with no message, never while
  messages flow: the server after each idle receive poll (100 ms), the
  client after each idle slice of its response wait (100 ms).
- A server that sees the peer gone ends the session and releases the
  worker and region.
- When the client detects peer closure after an idle slice, it checks for
  cancellation and an expired call deadline first. If the call is still
  live, it checks the response slot once without waiting. The server may
  have published its reply between the idle wait and the probe. The client
  validates and consumes that reply as usual. An empty slot means the
  attempt failed with a disconnected error. Level 2 handles retries.
- Process liveness (`kill(pid, 0)`) is not used: it is wrong across PID
  namespaces and after PID reuse.
- Session sockets are close-on-exec, so a child that a consumer forks and
  execs cannot keep a dead peer's socket open.

### Server destroys a per-session region

When a session closes (graceful or broken):

1. `munmap` the region.
2. `unlink` the per-session `.ipcshm` file.

### Client detaches from the region

1. `munmap` the region.
2. Close the file descriptor.

### Stale region detection

Both `server_create` (per-session) and `cleanup_stale` (startup scan)
use the same stale detection logic:

1. Open the file and mmap the header. If `open()` fails with ENOENT,
   nothing is there. If it fails with EMFILE/ENFILE (fd exhaustion),
   liveness cannot be evaluated — the entry is kept and treated as
   in-use. Any other open failure (unreadable file, symlink, foreign
   junk at the endpoint name) marks the entry as junk — silently unlink.
2. Validate magic. If invalid, or the file is undersized or not a
   regular file: junk — silently unlink.
3. Check `owner_pid` and `owner_generation`:
   - If `owner_pid` is alive AND `owner_generation` is non-zero:
     the region is live — leave it, report address-in-use.
   - Otherwise (PID dead, or generation is zero indicating an
     uninitialized/legacy region): stale — silently unlink.

Liveness is the only criterion: a live server's endpoint is never
deleted, and everything else found at an endpoint name is reclaimed so
the service can start. Run-directory permissions do not gate stale
recovery — the run dir is expected to be the embedding service's
private runtime directory.

The `owner_generation` check catches PID reuse: a new process that
reuses an old PID will not have the same generation value. A zero
generation indicates an uninitialized or legacy region that should
be reclaimed regardless of PID liveness.

### Stale region cleanup on server startup

When a server starts, it scans for stale per-session SHM files left
behind by a previous server instance that crashed or was killed:

1. Scan `{run_dir}` for files matching `{service_name}-*.ipcshm`.
2. For each file: apply the stale detection logic above.
3. Stale files are unlinked only in a safe `{run_dir}`. Live files and files in
   unsafe shared directories are left in place.

The scan and its stat checks must work with 64-bit inode numbers and directory
offsets on 32-bit platforms; the C transport sources enable large-file
interfaces themselves, so 32-bit builds with the legacy `off_t` layout do not
silently skip the scan.

This cleanup runs once at server startup, before the listener begins
accepting connections. It is the safety net for crashes and hard
reboots.

### Stale recovery on per-session create

When `server_create` is called for a new session, it applies the same
stale detection logic to the target path before attempting `O_EXCL`
create. If a stale file exists and `{run_dir}` is safe, it is unlinked first.
If a live file exists, or `{run_dir}` is unsafe for automatic stale unlink, the
create fails with address-in-use.

## Timeout ABI regression validation

Run `bash tests/run-shm-timeout-abi.sh` for the native C ABI. To check a 32-bit
ARM build with time64 libc, install an ARM GNU cross compiler and QEMU user
emulation, then run:

```sh
NIPC_TEST_RUNNER=qemu-arm bash tests/run-shm-timeout-abi.sh \
  arm-linux-gnueabihf-gcc -static -D_TIME_BITS=64 -D_FILE_OFFSET_BITS=64 \
  -DNIPC_TEST_REQUIRE_TIME64_32
```

For an installed Zig toolchain with its bundled musl headers/libraries:

```sh
NIPC_TEST_RUNNER=qemu-arm bash tests/run-shm-timeout-abi.sh \
  zig cc -target arm-linux-musleabihf -mcpu=arm1176jzf_s -static \
  -DNIPC_TEST_REQUIRE_TIME64_32
```

The fixture checks elapsed time and CPU time for empty receives, including
subsecond and multisecond budgets, and message wakeup with finite, infinite,
and maximum API timeouts. For Rust, install `qemu-arm` and the rustup target
`arm-unknown-linux-musleabihf`, then run
`bash tests/run-rust-shm-timeout-abi.sh`. This runs the public-API fixture with
both libc crate musl time layouts, using its `RUST_LIBC_UNSTABLE_MUSL_V1_2_3`
test configuration for time64. The runner requires the fixture's compiled ABI
diagnostic to report 4-byte pointers, 4/8-byte seconds fields and 8/16-byte
timespecs for time32/time64 respectively; a missing or unexpected layout fails
the run even when the timeout assertions pass. Runtime Safety CI checks both
C ARM glibc layouts and both Rust ARM musl layouts. Emulation validates syscall ABI
behavior; it does not establish production CPU usage. Full C/Rust/Go suites and
interop for each Netdata Linux target run through `tests/run-linux-target.sh`.
