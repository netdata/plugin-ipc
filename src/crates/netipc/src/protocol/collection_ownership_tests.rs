use super::*;

const NODE_ID: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

const TEST_ITEMS: [OwnershipRequestItem<'static>; 2] = [
    OwnershipRequestItem {
        intent: OWNERSHIP_INTENT_RENEW,
        flags: OWNERSHIP_FLAG_COLLECTING,
        node_id: NODE_ID,
        group: b"dc1",
        unit: b"snmp:10.0.0.1",
        module: b"snmp",
        job: b"core-switch",
    },
    OwnershipRequestItem {
        intent: OWNERSHIP_INTENT_RELEASE,
        flags: 0,
        node_id: [0; OWNERSHIP_NODE_ID_SIZE],
        group: b"",
        unit: b"k8s:cluster-a",
        module: b"k8s_state",
        job: b"local",
    },
];

/// Start of the packed area of the two-item test request.
const PACKED_START: usize = OWNERSHIP_REQ_HDR_SIZE + 2 * LOOKUP_DIR_ENTRY_SIZE;

fn test_request<'a>(items: &'a [OwnershipRequestItem<'a>]) -> OwnershipRequest<'a> {
    OwnershipRequest {
        consumer_id: 0x1122334455667788,
        consumer_name: b"go.d",
        items,
    }
}

fn encode_request(req: &OwnershipRequest<'_>) -> Vec<u8> {
    let size = ownership_request_size(req).expect("request size");
    let mut buf = vec![0xAAu8; size];
    let n = encode_ownership_request(req, &mut buf);
    assert_eq!(n, Ok(size));
    buf
}

fn test_request_bytes() -> Vec<u8> {
    encode_request(&test_request(&TEST_ITEMS))
}

/// Owned copy of a request item, for comparing decoded requests.
#[derive(Debug, PartialEq, Eq)]
struct OwnedItem {
    intent: u16,
    flags: u16,
    node_id: [u8; OWNERSHIP_NODE_ID_SIZE],
    strings: [Vec<u8>; 4],
}

impl OwnedItem {
    fn from_input(item: &OwnershipRequestItem<'_>) -> Self {
        Self {
            intent: item.intent,
            flags: item.flags,
            node_id: item.node_id,
            strings: ownership_item_strings(item).map(<[u8]>::to_vec),
        }
    }

    fn from_view(item: &OwnershipRequestItemView<'_>) -> Self {
        let strings = [item.group, item.unit, item.module, item.job];
        Self {
            intent: item.intent,
            flags: item.flags,
            node_id: item.node_id,
            strings: strings.map(|s| s.as_bytes().to_vec()),
        }
    }
}

#[test]
fn ownership_request_round_trip() {
    let max_item = OwnershipRequestItem {
        group: &[b'g'; OWNERSHIP_GROUP_MAX],
        unit: &[b'u'; OWNERSHIP_UNIT_MAX],
        module: &[b'm'; OWNERSHIP_MODULE_MAX],
        job: &[b'j'; OWNERSHIP_JOB_MAX],
        ..OwnershipRequestItem::default()
    };
    let min_item = OwnershipRequestItem {
        unit: b"u",
        module: b"m",
        job: b"j",
        ..OwnershipRequestItem::default()
    };
    let max_items = [max_item, max_item];
    let min_items = [min_item, min_item, min_item];
    let max_name = [b'n'; OWNERSHIP_CONSUMER_NAME_MAX];
    let probe = OwnershipRequest {
        consumer_id: 1,
        consumer_name: b"x",
        items: &[],
    };
    let maximum = OwnershipRequest {
        consumer_id: u64::MAX,
        consumer_name: &max_name,
        items: &max_items,
    };
    let minimum = OwnershipRequest {
        consumer_id: 7,
        consumer_name: b"c",
        items: &min_items,
    };
    let cases = [
        ("probe without items", probe),
        ("renew and release", test_request(&TEST_ITEMS)),
        ("maximum lengths", maximum),
        ("minimum lengths", minimum),
    ];

    for (name, req) in cases {
        let buf = encode_request(&req);
        let view = OwnershipRequestView::decode(&buf).expect(name);
        assert_eq!(view.consumer_id, req.consumer_id, "{name}");
        assert_eq!(view.consumer_name.as_bytes(), req.consumer_name, "{name}");
        let got: Vec<OwnedItem> = (0..view.item_count)
            .map(|i| OwnedItem::from_view(&view.item(i).unwrap()))
            .collect();
        let want: Vec<OwnedItem> = req.items.iter().map(OwnedItem::from_input).collect();
        assert_eq!(got, want, "{name}");
        let past_end = view.item(view.item_count);
        assert_eq!(past_end, Err(NipcError::OutOfBounds), "{name}");
    }
}

#[test]
fn ownership_request_packing() {
    let buf = test_request_bytes();
    // "go.d\0" is 5 bytes, so the first item starts at the next 8-byte
    // boundary of the packed area.
    let (off0, len0) = (u32_at(&buf, 32) as usize, u32_at(&buf, 36) as usize);
    let (off1, len1) = (u32_at(&buf, 40) as usize, u32_at(&buf, 44) as usize);
    let want0 = OWNERSHIP_REQ_ITEM_HDR_SIZE + 3 + 13 + 4 + 11 + 4;
    assert_eq!((off0, len0), (8, want0));
    assert_eq!(off1, align8(off0 + len0));
    assert_eq!(buf.len(), PACKED_START + off1 + len1);
    assert_eq!(&buf[PACKED_START..PACKED_START + 8], b"go.d\0\0\0\0");
    let gap = &buf[PACKED_START + off0 + len0..PACKED_START + off1];
    assert!(gap.iter().all(|&b| b == 0));
}

struct EncodeCase {
    name: &'static str,
    mutate: fn(&mut OwnershipRequest<'_>, &mut [OwnershipRequestItem<'static>; 2]),
}

const LONG_NAME: [u8; OWNERSHIP_CONSUMER_NAME_MAX + 1] = [b'n'; OWNERSHIP_CONSUMER_NAME_MAX + 1];
const LONG_GROUP: [u8; OWNERSHIP_GROUP_MAX + 1] = [b'g'; OWNERSHIP_GROUP_MAX + 1];
const LONG_UNIT: [u8; OWNERSHIP_UNIT_MAX + 1] = [b'u'; OWNERSHIP_UNIT_MAX + 1];
const LONG_MODULE: [u8; OWNERSHIP_MODULE_MAX + 1] = [b'm'; OWNERSHIP_MODULE_MAX + 1];
const LONG_JOB: [u8; OWNERSHIP_JOB_MAX + 1] = [b'j'; OWNERSHIP_JOB_MAX + 1];

#[test]
fn ownership_request_encode_rejects() {
    let cases = [
        EncodeCase {
            name: "zero consumer id",
            mutate: |r, _| r.consumer_id = 0,
        },
        EncodeCase {
            name: "empty consumer name",
            mutate: |r, _| r.consumer_name = b"",
        },
        EncodeCase {
            name: "consumer name too long",
            mutate: |r, _| r.consumer_name = &LONG_NAME,
        },
        EncodeCase {
            name: "consumer name with NUL",
            mutate: |r, _| r.consumer_name = b"go\0d",
        },
        EncodeCase {
            name: "group too long",
            mutate: |_, items| items[0].group = &LONG_GROUP,
        },
        EncodeCase {
            name: "group with NUL",
            mutate: |_, items| items[0].group = b"d\0c",
        },
        EncodeCase {
            name: "empty unit",
            mutate: |_, items| items[0].unit = b"",
        },
        EncodeCase {
            name: "unit too long",
            mutate: |_, items| items[0].unit = &LONG_UNIT,
        },
        EncodeCase {
            name: "unit with NUL",
            mutate: |_, items| items[0].unit = b"snmp:\0",
        },
        EncodeCase {
            name: "empty module",
            mutate: |_, items| items[1].module = b"",
        },
        EncodeCase {
            name: "module too long",
            mutate: |_, items| items[1].module = &LONG_MODULE,
        },
        EncodeCase {
            name: "empty job",
            mutate: |_, items| items[1].job = b"",
        },
        EncodeCase {
            name: "job too long",
            mutate: |_, items| items[1].job = &LONG_JOB,
        },
        EncodeCase {
            name: "unknown intent",
            mutate: |_, items| items[0].intent = 2,
        },
        EncodeCase {
            name: "unknown flag",
            mutate: |_, items| items[0].flags = 0x0002,
        },
        EncodeCase {
            name: "collecting on release",
            mutate: |_, items| items[1].flags = OWNERSHIP_FLAG_COLLECTING,
        },
    ];

    for case in cases {
        let mut items = TEST_ITEMS;
        let mut req = test_request(&[]);
        (case.mutate)(&mut req, &mut items);
        req.items = &items;
        let name = case.name;
        let mut buf = [0u8; 4096];
        let encoded = encode_ownership_request(&req, &mut buf);
        assert_eq!(encoded, Err(NipcError::BadLayout), "{name}");
        let size = ownership_request_size(&req);
        assert_eq!(size, Err(NipcError::BadLayout), "{name}");
    }

    let req = test_request(&TEST_ITEMS);
    let size = ownership_request_size(&req).unwrap();
    let mut buf = vec![0u8; size - 1];
    let encoded = encode_ownership_request(&req, &mut buf);
    assert_eq!(encoded, Err(NipcError::Overflow));
}

/// Payload offset of item `index` of the two-item test request.
fn item_base(buf: &[u8], index: usize) -> usize {
    let dir = OWNERSHIP_REQ_HDR_SIZE + index * LOOKUP_DIR_ENTRY_SIZE;
    PACKED_START + u32_at(buf, dir) as usize
}

fn set_u16(mut buf: Vec<u8>, off: usize, value: u16) -> Vec<u8> {
    put_u16(&mut buf, off, value);
    buf
}

fn set_u32(mut buf: Vec<u8>, off: usize, value: u32) -> Vec<u8> {
    put_u32(&mut buf, off, value);
    buf
}

fn set_u64(mut buf: Vec<u8>, off: usize, value: u64) -> Vec<u8> {
    put_u64(&mut buf, off, value);
    buf
}

fn set_byte(mut buf: Vec<u8>, off: usize, value: u8) -> Vec<u8> {
    buf[off] = value;
    buf
}

/// Sets a u16 field of request item `index`.
fn set_item_u16(buf: Vec<u8>, index: usize, field: usize, value: u16) -> Vec<u8> {
    let base = item_base(&buf, index);
    set_u16(buf, base + field, value)
}

/// Sets a u32 field of request item `index`.
fn set_item_u32(buf: Vec<u8>, index: usize, field: usize, value: u32) -> Vec<u8> {
    let base = item_base(&buf, index);
    set_u32(buf, base + field, value)
}

/// Adds `delta` to a u32 field of request item `index`.
fn shift_item_u32(buf: Vec<u8>, index: usize, field: usize, delta: i64) -> Vec<u8> {
    let base = item_base(&buf, index);
    let value = i64::from(u32_at(&buf, base + field)) + delta;
    set_u32(buf, base + field, value as u32)
}

/// Sets a byte of item 0 at `offset` from the start of its strings.
fn set_item0_string_byte(buf: Vec<u8>, offset: usize, value: u8) -> Vec<u8> {
    let base = item_base(&buf, 0);
    set_byte(buf, base + OWNERSHIP_REQ_ITEM_HDR_SIZE + offset, value)
}

/// Moves item 1 one alignment step later and keeps the payload length
/// consistent.
fn gap_before_item1(mut buf: Vec<u8>) -> Vec<u8> {
    let off1 = u32_at(&buf, 40);
    let len1 = u32_at(&buf, 44) as usize;
    let start = PACKED_START + off1 as usize;
    let item = buf[start..start + len1].to_vec();
    buf.truncate(start);
    buf.extend_from_slice(&[0u8; 8]);
    buf.extend_from_slice(&item);
    set_u32(buf, 40, off1 + 8)
}

fn swap_items(mut buf: Vec<u8>) -> Vec<u8> {
    let entry0: [u8; 8] = buf[32..40].try_into().unwrap();
    buf.copy_within(40..48, 32);
    buf[40..48].copy_from_slice(&entry0);
    buf
}

/// Makes the job string of item 0 end one byte before the item does.
fn job_shorter_than_item(buf: Vec<u8>) -> Vec<u8> {
    let end = item_base(&buf, 0) + u32_at(&buf, 36) as usize;
    let buf = shift_item_u32(buf, 0, 52, -1);
    set_byte(buf, end - 2, 0)
}

/// Decode error for item count `u32::MAX`: the buffer is too short on 64-bit
/// targets, while the size arithmetic overflows first on 32-bit targets.
const ITEM_COUNT_TOO_LARGE_ERR: NipcError = if usize::BITS > 32 {
    NipcError::Truncated
} else {
    NipcError::BadItemCount
};

struct DecodeCase {
    name: &'static str,
    mutate: fn(Vec<u8>) -> Vec<u8>,
    want: NipcError,
}

#[test]
fn ownership_request_decode_rejects() {
    let cases = [
        DecodeCase {
            name: "layout version",
            mutate: |b| set_u16(b, 0, 2),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "header flags",
            mutate: |b| set_u16(b, 2, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "zero consumer id",
            mutate: |b| set_u64(b, 8, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "consumer name offset",
            mutate: |b| set_u32(b, 16, 8),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "empty consumer name",
            mutate: |b| set_u32(b, 20, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "consumer name too long",
            mutate: |b| set_u32(b, 20, OWNERSHIP_CONSUMER_NAME_MAX as u32 + 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "consumer name no NUL",
            mutate: |b| set_byte(b, PACKED_START + 4, b'x'),
            want: NipcError::MissingNul,
        },
        DecodeCase {
            name: "consumer name interior NUL",
            mutate: |b| set_byte(b, PACKED_START + 1, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "header reserved0",
            mutate: |b| set_u32(b, 24, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "header reserved1",
            mutate: |b| set_u32(b, 28, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item count too large",
            mutate: |b| set_u32(b, 4, u32::MAX),
            want: ITEM_COUNT_TOO_LARGE_ERR,
        },
        DecodeCase {
            name: "misaligned item",
            mutate: |b| set_u32(b, 32, 9),
            want: NipcError::BadAlignment,
        },
        DecodeCase {
            name: "item over the name",
            mutate: |b| set_u32(b, 32, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "non-zero padding",
            mutate: |b| set_byte(b, PACKED_START + 6, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "gap before an item",
            mutate: gap_before_item1,
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "items out of order",
            mutate: swap_items,
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item shorter than header",
            mutate: |b| set_u32(b, 36, OWNERSHIP_REQ_ITEM_HDR_SIZE as u32 - 8),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item past the payload",
            mutate: |b| shift_item_len(b, 1),
            want: NipcError::OutOfBounds,
        },
        DecodeCase {
            name: "trailing bytes",
            mutate: |b| [b, vec![0u8; 8]].concat(),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item layout version",
            mutate: |b| set_item_u16(b, 0, 0, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "unknown intent",
            mutate: |b| set_item_u16(b, 0, 2, 2),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "unknown flag",
            mutate: |b| set_item_u16(b, 0, 4, 0x8001),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "collecting on release",
            mutate: |b| set_item_u16(b, 1, 4, OWNERSHIP_FLAG_COLLECTING),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item reserved",
            mutate: |b| set_item_u16(b, 0, 6, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "group offset",
            mutate: |b| set_item_u32(b, 0, 24, 64),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "group too long",
            mutate: |b| set_item_u32(b, 0, 28, OWNERSHIP_GROUP_MAX as u32 + 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "unit offset gap",
            mutate: |b| shift_item_u32(b, 0, 32, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "empty unit",
            mutate: |b| set_item_u32(b, 0, 36, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "unit too long",
            mutate: |b| set_item_u32(b, 0, 36, OWNERSHIP_UNIT_MAX as u32 + 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "module offset overlap",
            mutate: |b| shift_item_u32(b, 1, 40, -1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "empty module",
            mutate: |b| set_item_u32(b, 1, 44, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "module too long",
            mutate: |b| set_item_u32(b, 1, 44, OWNERSHIP_MODULE_MAX as u32 + 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "job offset gap",
            mutate: |b| shift_item_u32(b, 1, 48, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "empty job",
            mutate: |b| set_item_u32(b, 1, 52, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "job too long",
            mutate: |b| set_item_u32(b, 1, 52, OWNERSHIP_JOB_MAX as u32 + 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "job past the item",
            mutate: |b| shift_item_u32(b, 1, 52, 1),
            want: NipcError::OutOfBounds,
        },
        DecodeCase {
            name: "group missing NUL",
            mutate: |b| set_item0_string_byte(b, 3, b'x'),
            want: NipcError::MissingNul,
        },
        DecodeCase {
            name: "unit interior NUL",
            mutate: |b| set_item0_string_byte(b, 6, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "job missing NUL",
            mutate: |b| set_item0_string_byte(b, 34, b'x'),
            want: NipcError::MissingNul,
        },
        DecodeCase {
            name: "job shorter than its item",
            mutate: job_shorter_than_item,
            want: NipcError::BadLayout,
        },
    ];

    for case in cases {
        let buf = (case.mutate)(test_request_bytes());
        let got = OwnershipRequestView::decode(&buf).map(|_| ());
        assert_eq!(got, Err(case.want), "{}", case.name);
    }
}

/// Grows the length of item 1, the last item, by `delta` bytes.
fn shift_item_len(buf: Vec<u8>, delta: u32) -> Vec<u8> {
    let len1 = u32_at(&buf, 44);
    set_u32(buf, 44, len1 + delta)
}

#[test]
fn ownership_request_decode_rejects_every_truncation() {
    let probe = encode_request(&test_request(&[]));
    for buf in [test_request_bytes(), probe] {
        assert!(OwnershipRequestView::decode(&buf).is_ok());
        for n in 0..buf.len() {
            let got = OwnershipRequestView::decode(&buf[..n]);
            assert!(got.is_err(), "decode of {n} of {} bytes", buf.len());
        }
    }
}

fn response_statuses(view: &OwnershipResponseView<'_>) -> Vec<u16> {
    (0..view.item_count)
        .map(|i| view.status(i).unwrap())
        .collect()
}

const ALL_STATUSES: [u16; 6] = [
    OWNERSHIP_STATUS_OWNED,
    OWNERSHIP_STATUS_STANDBY,
    OWNERSHIP_STATUS_PENDING,
    OWNERSHIP_STATUS_RELEASED,
    OWNERSHIP_STATUS_NO_GROUP,
    OWNERSHIP_STATUS_INVALID_UNIT,
];

fn response(
    provider_instance: u64,
    lease_ms: u32,
    renew_ms: u32,
    statuses: &[u16],
) -> OwnershipResponse<'_> {
    OwnershipResponse {
        provider_instance,
        lease_ms,
        renew_ms,
        statuses,
    }
}

#[test]
fn ownership_response_round_trip() {
    let every = response(0xfeedface, 30000, 30000, &ALL_STATUSES);
    let cases = [
        ("probe answer", response(1, 30000, 5000, &[])),
        ("every status", every),
    ];

    for (name, resp) in cases {
        let size = ownership_response_size(resp.statuses.len()).unwrap();
        let mut buf = vec![0xAAu8; size];
        let encoded = encode_ownership_response(&resp, &mut buf);
        assert_eq!(encoded, Ok(size), "{name}");
        let view = OwnershipResponseView::decode(&buf).unwrap();
        let header = (view.provider_instance, view.lease_ms, view.renew_ms);
        let want = (resp.provider_instance, resp.lease_ms, resp.renew_ms);
        assert_eq!(header, want, "{name}");
        assert_eq!(response_statuses(&view), resp.statuses, "{name}");
        let past_end = view.status(view.item_count);
        assert_eq!(past_end, Err(NipcError::OutOfBounds), "{name}");
    }
}

#[test]
fn ownership_response_size_limits() {
    assert_eq!(ownership_response_size(0), Ok(OWNERSHIP_RESP_HDR_SIZE));
    let too_many = ownership_response_size(usize::MAX);
    assert_eq!(too_many, Err(NipcError::Overflow));
    let above_u32 = ownership_response_size(u32::MAX as usize / OWNERSHIP_RESP_ITEM_SIZE);
    assert_eq!(above_u32, Err(NipcError::Overflow));
}

#[test]
fn ownership_response_encode_rejects() {
    let cases = [
        ("zero provider instance", response(0, 2, 1, &[]), 64),
        ("zero lease", response(1, 0, 1, &[]), 64),
        ("zero renew", response(1, 1, 0, &[]), 64),
        ("renew after lease", response(1, 1, 2, &[]), 64),
        ("unknown status", response(1, 2, 1, &[6]), 64),
        ("buffer too small", response(1, 2, 1, &[0]), 39),
    ];

    for (name, resp, buf_size) in cases {
        let want = if buf_size < 40 {
            NipcError::Overflow
        } else {
            NipcError::BadLayout
        };
        let mut buf = vec![0u8; buf_size];
        let encoded = encode_ownership_response(&resp, &mut buf);
        assert_eq!(encoded, Err(want), "{name}");
    }
}

fn test_response_bytes() -> Vec<u8> {
    let statuses = [OWNERSHIP_STATUS_OWNED, OWNERSHIP_STATUS_RELEASED];
    let mut buf = vec![0u8; 48];
    let resp = response(9, 30000, 5000, &statuses);
    encode_ownership_response(&resp, &mut buf).unwrap();
    buf
}

#[test]
fn ownership_response_decode_rejects() {
    let cases = [
        DecodeCase {
            name: "truncated header",
            mutate: |b| b[..OWNERSHIP_RESP_HDR_SIZE - 1].to_vec(),
            want: NipcError::Truncated,
        },
        DecodeCase {
            name: "truncated item",
            mutate: |b| b[..b.len() - 1].to_vec(),
            want: NipcError::Truncated,
        },
        DecodeCase {
            name: "trailing bytes",
            mutate: |b| [b, vec![0u8]].concat(),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "layout version",
            mutate: |b| set_u16(b, 0, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "header flags",
            mutate: |b| set_u16(b, 2, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item count too large",
            mutate: |b| set_u32(b, 4, u32::MAX),
            want: ITEM_COUNT_TOO_LARGE_ERR,
        },
        DecodeCase {
            name: "zero provider instance",
            mutate: |b| set_u64(b, 8, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "zero lease",
            mutate: |b| set_u32(b, 16, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "zero renew",
            mutate: |b| set_u32(b, 20, 0),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "renew after lease",
            mutate: |b| set_u32(b, 20, 30001),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "header reserved0",
            mutate: |b| set_u32(b, 24, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "header reserved1",
            mutate: |b| set_u32(b, 28, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "unknown status",
            mutate: |b| set_u16(b, 32, 6),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "unset status",
            mutate: |b| set_u16(b, 40, 0xffff),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item reserved0",
            mutate: |b| set_u16(b, 42, 1),
            want: NipcError::BadLayout,
        },
        DecodeCase {
            name: "item reserved1",
            mutate: |b| set_u32(b, 44, 1),
            want: NipcError::BadLayout,
        },
    ];

    for case in cases {
        let buf = (case.mutate)(test_response_bytes());
        let got = OwnershipResponseView::decode(&buf).map(|_| ());
        assert_eq!(got, Err(case.want), "{}", case.name);
    }
}

#[test]
fn ownership_response_decode_rejects_every_truncation() {
    let buf = test_response_bytes();
    for n in 0..buf.len() {
        let got = OwnershipResponseView::decode(&buf[..n]);
        assert!(got.is_err(), "decode of {n} of {} bytes", buf.len());
    }
}

struct BuilderCase {
    name: &'static str,
    build: fn(&mut OwnershipBuilder<'_>),
    /// Whether `set_status` recorded an error before `finish`.
    recorded: bool,
    want: Result<(), NipcError>,
}

fn set_both(b: &mut OwnershipBuilder<'_>) {
    b.set_status(0, OWNERSHIP_STATUS_OWNED).unwrap();
    b.set_status(1, OWNERSHIP_STATUS_STANDBY).unwrap();
}

#[test]
fn ownership_builder() {
    let cases = [
        BuilderCase {
            name: "complete",
            build: |b| {
                b.set_header(1, 30000, 5000);
                set_both(b);
            },
            recorded: false,
            want: Ok(()),
        },
        BuilderCase {
            name: "unset status",
            build: |b| {
                b.set_header(1, 30000, 5000);
                b.set_status(0, OWNERSHIP_STATUS_OWNED).unwrap();
            },
            recorded: false,
            want: Err(NipcError::BadLayout),
        },
        BuilderCase {
            name: "unknown status",
            build: |b| {
                b.set_header(1, 30000, 5000);
                set_both(b);
                assert_eq!(b.set_status(1, 0xfffe), Err(NipcError::BadLayout));
            },
            recorded: true,
            want: Err(NipcError::BadLayout),
        },
        BuilderCase {
            name: "unset sentinel as status",
            build: |b| {
                b.set_header(1, 30000, 5000);
                set_both(b);
                assert_eq!(b.set_status(1, 0xffff), Err(NipcError::BadLayout));
            },
            recorded: true,
            want: Err(NipcError::BadLayout),
        },
        BuilderCase {
            name: "index out of range",
            build: |b| {
                b.set_header(1, 30000, 5000);
                set_both(b);
                let past_end = b.set_status(2, OWNERSHIP_STATUS_OWNED);
                assert_eq!(past_end, Err(NipcError::BadLayout));
            },
            recorded: true,
            want: Err(NipcError::BadLayout),
        },
        BuilderCase {
            name: "header not set",
            build: set_both,
            recorded: false,
            want: Err(NipcError::BadLayout),
        },
        BuilderCase {
            name: "renew after lease",
            build: |b| {
                b.set_header(1, 5000, 30000);
                set_both(b);
            },
            recorded: false,
            want: Err(NipcError::BadLayout),
        },
    ];

    for case in cases {
        let name = case.name;
        let mut buf = [0u8; 64];
        let mut b = OwnershipBuilder::new(&mut buf, 2);
        assert_eq!(b.item_count(), 2, "{name}");
        (case.build)(&mut b);
        assert_eq!(b.error().is_some(), case.recorded, "{name}");
        let result = b.finish();
        assert_eq!(result.map(|_| ()), case.want, "{name}");
        if let Ok(n) = result {
            let view = OwnershipResponseView::decode(&buf[..n]).unwrap();
            let header = (view.provider_instance, view.lease_ms, view.renew_ms);
            assert_eq!(header, (1, 30000, 5000), "{name}");
            let want = [OWNERSHIP_STATUS_OWNED, OWNERSHIP_STATUS_STANDBY];
            assert_eq!(response_statuses(&view), want, "{name}");
        }
    }
}

#[test]
fn ownership_builder_without_items() {
    let mut buf = [0u8; OWNERSHIP_RESP_HDR_SIZE];
    let mut b = OwnershipBuilder::new(&mut buf, 0);
    b.set_header(3, 10, 10);
    assert_eq!(b.finish(), Ok(OWNERSHIP_RESP_HDR_SIZE));
    let view = OwnershipResponseView::decode(&buf).unwrap();
    assert_eq!((view.item_count, view.provider_instance), (0, 3));
}

#[test]
#[should_panic(expected = "OwnershipBuilder buffer too small")]
fn ownership_builder_panics_on_small_buffer() {
    let mut buf = [0u8; OWNERSHIP_RESP_HDR_SIZE + OWNERSHIP_RESP_ITEM_SIZE - 1];
    let _ = OwnershipBuilder::new(&mut buf, 1);
}

/// Answers every RENEW item `renew_status` and every RELEASE item RELEASED.
fn answer_all(
    req: &OwnershipRequestView<'_>,
    b: &mut OwnershipBuilder<'_>,
    renew_status: u16,
) -> bool {
    b.set_header(42, 30000, 5000);
    for i in 0..req.item_count {
        let Ok(item) = req.item(i) else {
            return false;
        };
        let status = if item.intent == OWNERSHIP_INTENT_RELEASE {
            OWNERSHIP_STATUS_RELEASED
        } else {
            renew_status
        };
        if b.set_status(i, status).is_err() {
            return false;
        }
    }
    true
}

struct DispatchCase {
    name: &'static str,
    request: Vec<u8>,
    resp_size: usize,
    handler: fn(&OwnershipRequestView<'_>, &mut OwnershipBuilder<'_>) -> bool,
    want: Result<Vec<u16>, NipcError>,
}

#[test]
fn dispatch_collection_ownership_maps_results() {
    let valid = test_request_bytes();
    let cases = [
        DispatchCase {
            name: "valid answer",
            request: valid.clone(),
            resp_size: 1024,
            handler: |r, b| answer_all(r, b, OWNERSHIP_STATUS_OWNED),
            want: Ok(vec![OWNERSHIP_STATUS_OWNED, OWNERSHIP_STATUS_RELEASED]),
        },
        DispatchCase {
            name: "renew answered released",
            request: valid.clone(),
            resp_size: 1024,
            handler: |r, b| answer_all(r, b, OWNERSHIP_STATUS_RELEASED),
            want: Err(NipcError::HandlerFailed),
        },
        DispatchCase {
            name: "release answered owned",
            request: valid.clone(),
            resp_size: 1024,
            handler: |_, b| {
                b.set_header(42, 30000, 5000);
                b.set_status(0, OWNERSHIP_STATUS_OWNED).unwrap();
                b.set_status(1, OWNERSHIP_STATUS_OWNED).unwrap();
                true
            },
            want: Err(NipcError::HandlerFailed),
        },
        DispatchCase {
            name: "status left unset",
            request: valid.clone(),
            resp_size: 1024,
            handler: |_, b| {
                b.set_header(42, 30000, 5000);
                b.set_status(1, OWNERSHIP_STATUS_RELEASED).unwrap();
                true
            },
            want: Err(NipcError::HandlerFailed),
        },
        DispatchCase {
            name: "invalid status ignored by the handler",
            request: valid.clone(),
            resp_size: 1024,
            handler: |r, b| {
                let _ = b.set_status(0, 99);
                answer_all(r, b, OWNERSHIP_STATUS_OWNED)
            },
            want: Err(NipcError::HandlerFailed),
        },
        DispatchCase {
            name: "invalid header",
            request: valid.clone(),
            resp_size: 1024,
            handler: |r, b| {
                answer_all(r, b, OWNERSHIP_STATUS_OWNED);
                b.set_header(0, 30000, 5000);
                true
            },
            want: Err(NipcError::HandlerFailed),
        },
        DispatchCase {
            name: "handler failure",
            request: valid.clone(),
            resp_size: 1024,
            handler: |_, _| false,
            want: Err(NipcError::HandlerFailed),
        },
        DispatchCase {
            name: "malformed request",
            request: vec![1, 0],
            resp_size: 1024,
            handler: |_, _| panic!("handler must not run for a malformed request"),
            want: Err(NipcError::Truncated),
        },
        DispatchCase {
            name: "response buffer too small",
            request: valid,
            resp_size: OWNERSHIP_RESP_HDR_SIZE + OWNERSHIP_RESP_ITEM_SIZE,
            handler: |_, _| panic!("handler must not run with an undersized response buffer"),
            want: Err(NipcError::Overflow),
        },
    ];

    for case in cases {
        let name = case.name;
        let mut resp = vec![0u8; case.resp_size];
        let got = dispatch_collection_ownership(&case.request, &mut resp, case.handler);
        let got = got.map(|n| {
            let view = OwnershipResponseView::decode(&resp[..n]).unwrap();
            assert_eq!(view.provider_instance, 42, "{name}");
            response_statuses(&view)
        });
        assert_eq!(got, case.want, "{name}");
    }
}

#[test]
fn dispatch_collection_ownership_probe() {
    let request = encode_request(&test_request(&[]));
    let mut resp = [0u8; OWNERSHIP_RESP_HDR_SIZE];
    let n = dispatch_collection_ownership(&request, &mut resp, |r, b| {
        assert_eq!(r.item_count, 0);
        assert_eq!(r.consumer_name.as_bytes(), b"go.d");
        b.set_header(5, 2, 1);
        true
    });
    assert_eq!(n, Ok(OWNERSHIP_RESP_HDR_SIZE));
    let view = OwnershipResponseView::decode(&resp).unwrap();
    assert_eq!((view.item_count, view.renew_ms), (0, 1));
}

#[test]
fn ownership_status_matches_intent_rules() {
    for status in ALL_STATUSES {
        let released = status == OWNERSHIP_STATUS_RELEASED;
        let release = ownership_status_matches_intent(OWNERSHIP_INTENT_RELEASE, status);
        let renew = ownership_status_matches_intent(OWNERSHIP_INTENT_RENEW, status);
        assert_eq!((release, renew), (released, !released), "status {status}");
    }
    for (intent, status) in [
        (u16::MAX, OWNERSHIP_STATUS_OWNED),
        (OWNERSHIP_INTENT_RENEW, u16::MAX),
    ] {
        assert!(!ownership_status_matches_intent(intent, status));
    }
}
