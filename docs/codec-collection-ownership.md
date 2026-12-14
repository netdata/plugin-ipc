# Codec: Collection Ownership Message Type

## Purpose

`COLLECTION_OWNERSHIP` lets a collecting process ask a local provider
whether this host owns the collection of a set of units, and keep that
interest alive. Several hosts can be configured to collect the same
units; a provider coordinates them so that one host collects each unit.
The provider is an operational detail: any process that implements this
contract can serve it.

A consumer renews by asking again. The request is also the consumer's
heartbeat: a unit that the consumer stops renewing is dropped by the
provider when its lease ends.

This contract must be implemented identically in C, Rust, and Go. Any
implementation that produces or consumes bytes differently from this
specification is wrong.

## Service Identity

- service_namespace: the run directory on POSIX, derived named pipe namespace on Windows
- service_name: `collection-ownership`
- method code: `6` (`NIPC_METHOD_COLLECTION_OWNERSHIP`)
- outer envelope: one non-batch request and one non-batch response

One typed call is one logical request and one response. Each attempt uses
outer flags zero and outer item count one, even for a zero-unit probe.
The receiver validates the envelope before dispatching any items or using
the response. The item directory belongs to this method. A consumer with
more units than fit in its request payload sends several calls. Each call
stands alone.

## Shared Constants

- `NIPC_OWNERSHIP_REQ_HDR_SIZE`: 32
- `NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE`: 56
- `NIPC_OWNERSHIP_RESP_HDR_SIZE`: 32
- `NIPC_OWNERSHIP_RESP_ITEM_SIZE`: 8
- `NIPC_OWNERSHIP_NODE_ID_SIZE`: 16
- `NIPC_LOOKUP_DIR_ENTRY_SIZE`: 8 (the shared directory entry shape)

String length limits, in bytes, excluding the trailing NUL:

| Field | Minimum | Maximum |
|-------|--------:|--------:|
| consumer_name | 1 | 64 |
| group | 0 | 64 |
| unit | 1 | 255 |
| module | 1 | 64 |
| job | 1 | 255 |

## Enums

Request item intent:

| Value | Name | Meaning |
|------:|------|---------|
| 0 | `RENEW` | the consumer has this unit; start or renew its lease |
| 1 | `RELEASE` | the consumer no longer has this unit; end its lease now |

Request item flags (bit set):

| Bit | Name | Meaning |
|----:|------|---------|
| 0x0001 | `COLLECTING` | the consumer collects this unit at the time of the request |

All other flag bits must be `0`. `COLLECTING` must be `0` on a `RELEASE`
item.

Response item status:

| Value | Name | Meaning |
|------:|------|---------|
| 0 | `OWNED` | this host owns the unit: collect it |
| 1 | `STANDBY` | another host owns the unit: do not collect it |
| 2 | `PENDING` | the provider has not decided yet: keep the current state |
| 3 | `RELEASED` | the lease was ended (answer to `RELEASE` only) |
| 4 | `NO_GROUP` | the group is not configured on the provider |
| 5 | `INVALID_UNIT` | the unit identifier is not acceptable to the provider |

Decoders must reject intent, flag, and status values not listed here.

## Request Payload

The request carries the consumer identity and zero or more unit items.
`item_count == 0` is valid and means a probe.

Fixed request header, 32 bytes:

| Offset | Size | Type | Field | Rule |
|-------:|-----:|------|-------|------|
| 0 | 2 | u16 | layout_version | must be `1` |
| 2 | 2 | u16 | flags | must be `0` |
| 4 | 4 | u32 | item_count | number of unit items |
| 8 | 8 | u64 | consumer_id | must not be `0` |
| 16 | 4 | u32 | consumer_name_offset | must be `0` (start of the packed area) |
| 20 | 4 | u32 | consumer_name_length | 1 to 64 |
| 24 | 4 | u32 | reserved0 | must be `0` |
| 28 | 4 | u32 | reserved1 | must be `0` |

The item directory starts at byte 32. Each entry is 8 bytes:

| Offset | Size | Type | Field |
|-------:|-----:|------|-------|
| 0 | 4 | u32 | item offset from the packed area start |
| 4 | 4 | u32 | item length |

The packed area starts at `32 + item_count * 8`. It holds the consumer
name (bytes plus NUL) at offset 0, then the items. The first item starts
at the first 8-byte aligned offset after the consumer name's NUL; each
following item starts at the first 8-byte aligned offset after the
previous item. Padding bytes are `0`. The payload ends at the end of the
last item, or at the end of the consumer name when `item_count == 0`.

Request item fixed header, 56 bytes:

| Offset | Size | Type | Field | Rule |
|-------:|-----:|------|-------|------|
| 0 | 2 | u16 | layout_version | must be `1` |
| 2 | 2 | u16 | intent | intent enum |
| 4 | 2 | u16 | flags | flags bit set |
| 6 | 2 | u16 | reserved0 | must be `0` |
| 8 | 16 | bytes | node_id | node identifier, all zero when unknown |
| 24 | 4 | u32 | group_offset | must be `56` |
| 28 | 4 | u32 | group_length | 0 to 64 |
| 32 | 4 | u32 | unit_offset | `group_offset + group_length + 1` |
| 36 | 4 | u32 | unit_length | 1 to 255 |
| 40 | 4 | u32 | module_offset | `unit_offset + unit_length + 1` |
| 44 | 4 | u32 | module_length | 1 to 64 |
| 48 | 4 | u32 | job_offset | `module_offset + module_length + 1` |
| 52 | 4 | u32 | job_length | 1 to 255 |

The four strings follow the fixed header in this order, each as bytes
plus NUL, with no gaps. The item length equals
`job_offset + job_length + 1`.

Field meanings:

- `consumer_id`: chosen at random by the consumer process when it starts
  and kept for its lifetime. The provider keeps leases per consumer and
  unit, so two consumers that hold the same unit do not end each other's
  lease.
- `consumer_name`: a readable name of the consumer (for example the plugin
  name), for diagnostics.
- `group`: the coordination group the unit belongs to. Empty means the
  provider's only group. The empty and explicit names select the same
  ownership decision but keep separate leases. Once configuration is
  known, a provider without exactly one group answers `NO_GROUP` to a
  `RENEW` with an empty group.
- `unit`: the ownership unit identifier, `<type>:<value>`. The provider
  treats it as an opaque key and does not interpret `<value>`. The
  provider may reject identifiers whose `<type>` it does not accept.
- `module`, `job`: a readable label of the job that holds the unit, for
  diagnostics. They do not identify the unit.
- `node_id`: the identifier of the node the job reports into, once the
  consumer knows it, for diagnostics and consistency checks.
- `COLLECTING`: what the consumer actually does now, which may differ from
  the last answer (for example while the provider was unreachable).

No field may carry secrets or configuration values in clear. The unit
identifier and label are shown to operators.

Request validation:

- `layout_version == 1`, `flags == 0`, `reserved0 == 0`, `reserved1 == 0`
- `consumer_id != 0`
- `consumer_name_offset == 0`, the consumer name length is within limits,
  ends with NUL, and has no interior NUL
- directory multiplication and `offset + length` use checked arithmetic
- every item starts at the first 8-byte aligned offset after the end of
  the consumer name or of the previous item, in directory order, and every
  padding byte is `0`
- every item is at least 56 bytes long, its fixed fields follow the rules
  above, its string offsets match the packing rule, every string ends with
  NUL and has no interior NUL, and its length equals the end of the job
  string
- the last item ends exactly at the end of the payload: no trailing bytes

## Response Payload

Fixed response header, 32 bytes:

| Offset | Size | Type | Field | Rule |
|-------:|-----:|------|-------|------|
| 0 | 2 | u16 | layout_version | must be `1` |
| 2 | 2 | u16 | flags | must be `0` |
| 4 | 4 | u32 | item_count | equals the request item_count |
| 8 | 8 | u64 | provider_instance | must not be `0` |
| 16 | 4 | u32 | lease_ms | must not be `0` |
| 20 | 4 | u32 | renew_ms | must not be `0`, must be `<= lease_ms` |
| 24 | 4 | u32 | reserved0 | must be `0` |
| 28 | 4 | u32 | reserved1 | must be `0` |

The items follow the header with no directory, one fixed 8-byte item per
request item, in request order:

| Offset | Size | Type | Field | Rule |
|-------:|-----:|------|-------|------|
| 0 | 2 | u16 | status | status enum |
| 2 | 2 | u16 | reserved0 | must be `0` |
| 4 | 4 | u32 | reserved1 | must be `0` |

The payload length must equal `32 + item_count * 8` exactly.

Field meanings:

- `provider_instance`: chosen at random by the provider when it starts. A
  change tells the consumer that the provider restarted.
- `lease_ms`: how long the provider keeps a lease after the last renewal.
- `renew_ms`: when the consumer should send its next renewal. Consumers
  may renew earlier, and should renew well within `lease_ms`.

## Semantics

Leases:

- The lease key is the tuple of `consumer_id`, the exact `group` bytes in
  the request and `unit`. For example, releasing the empty-group lease
  leaves a lease for the same consumer and unit under the explicit name
  intact. Both contribute to the resolved group's ownership of that unit.
- A `RENEW` starts or extends the lease to `lease_ms` from the time the
  provider handles it. A `RELEASE` ends it. The provider applies items in
  request order, so the last item for the same lease key wins.
- A unit is held by this host while any consumer's lease for it is alive.
  When no lease is alive, the provider stops claiming the unit for this
  host.
- The provider makes one ownership decision for all consumers on this
  host for a given resolved group and unit at the same time.

Status rules:

- A `RELEASE` item is always answered `RELEASED`, also when no such lease
  exists. `PENDING`, `NO_GROUP` and `INVALID_UNIT` answer `RENEW` items
  only.
- A `RENEW` item is never answered `RELEASED`.
- `PENDING` means the provider cannot decide yet, for example while it
  starts. A provider answers `PENDING`, not `NO_GROUP`, while its own
  configuration may still be loading.
- The label and the node identifier are descriptive and last writer wins.

Retries and at-least-once delivery

- Level 2 may resend the whole request. Duplicate renewals update the
  expiry time on each delivery. Duplicate releases of an absent lease
  still return `RELEASED`.
- Leases have no sequence number. Processing order across sessions is
  unspecified. A delayed `RENEW` processed after a `RELEASE` can start the
  lease again. Without another renewal it expires `lease_ms` after that
  delayed delivery. A delayed `RELEASE` can also end a newer lease.
- The response describes the state when the provider handled the request.
  Consumers that still hold the unit renew periodically. The next accepted
  renewal reestablishes a released lease.

What a consumer does with an answer, when the provider is unreachable, and
which timing values a provider uses are policy of the deployment that uses
this service, not part of the wire contract.

## Decoder Validation

The request decoder must reject violations of the request validation
rules above. The response decoder must reject:

- truncated headers or items
- unknown layout versions
- non-zero flags or reserved fields, in the header or in any item
- `provider_instance == 0`, `lease_ms == 0`, `renew_ms == 0`, or
  `renew_ms > lease_ms`
- item count multiplication overflow
- a payload length other than `32 + item_count * 8`
- unknown status values

## Typed Client Responsibilities

The wire decoder validates structure. The typed client must also verify:

- response `item_count` equals request `item_count`
- response item `N` answers request item `N`: `RELEASED` for every
  `RELEASE` item and never for a `RENEW` item

A mismatch is a provider bug and the typed client must fail the call.

The typed client retries the whole request and never splits it. A request
above the configured request payload limit fails with an overflow error
before anything is sent. The client stays connected and the caller can
split the units across several calls. A response larger than
the negotiated response capacity is handled by the shared Level 2 overflow
recovery.

## Typed Server Responsibilities

The typed server decodes and validates the request, then gives the handler
the request view and a response builder that already holds `item_count`
items. The handler sets the header values and one status per item. The
server rejects a response with header values the response decoder would
reject, one that does not set a valid status for every item, a `RELEASE`
item answered other than `RELEASED`, or a `RENEW` item answered
`RELEASED`, as a handler failure.

## Security Considerations

The unit identifier, group, and label are keys and descriptions. A
provider must not resolve, open, or contact anything they name.

An authorized local client can claim, renew, and release units and learn
the ownership status of any unit it names. This exposure is bounded by the
localhost transport, socket or pipe permissions, and the existing
auth-token handshake.
