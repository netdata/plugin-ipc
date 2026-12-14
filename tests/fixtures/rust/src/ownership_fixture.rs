//! COLLECTION_OWNERSHIP interop fixture data shared by the Rust codec and
//! service interop binaries. C and Go use the same data, so encoded files are
//! byte-identical across languages.

use netipc::protocol::{
    OWNERSHIP_FLAG_COLLECTING, OWNERSHIP_INTENT_RELEASE, OWNERSHIP_INTENT_RENEW,
    OWNERSHIP_NODE_ID_SIZE, OWNERSHIP_STATUS_INVALID_UNIT, OWNERSHIP_STATUS_NO_GROUP,
    OWNERSHIP_STATUS_OWNED, OWNERSHIP_STATUS_PENDING, OWNERSHIP_STATUS_RELEASED,
    OWNERSHIP_STATUS_STANDBY, OwnershipRequest, OwnershipRequestItem, OwnershipRequestView,
    OwnershipResponseView,
};

pub const CONSUMER_ID: u64 = 0x0102030405060708;
pub const CONSUMER_NAME: &[u8] = b"interop-consumer";
pub const PROVIDER_INSTANCE: u64 = 0x1122334455667788;
pub const LEASE_MS: u32 = 30000;
pub const RENEW_MS: u32 = 5000;

const NODE_ID_0: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

const fn renew<'a>(
    flags: u16,
    group: &'a [u8],
    unit: &'a [u8],
    job: &'a [u8],
) -> OwnershipRequestItem<'a> {
    OwnershipRequestItem {
        intent: OWNERSHIP_INTENT_RENEW,
        flags,
        node_id: [0; OWNERSHIP_NODE_ID_SIZE],
        group,
        unit,
        module: b"snmp",
        job,
    }
}

/// The fixture request items, in order.
pub const ITEMS: [OwnershipRequestItem<'static>; 6] = [
    OwnershipRequestItem {
        node_id: NODE_ID_0,
        ..renew(OWNERSHIP_FLAG_COLLECTING, b"", b"snmp:owned", b"job-owned")
    },
    renew(0, b"dc1", b"snmp:standby", b"job-standby"),
    renew(0, b"dc1", b"snmp:pending", b"job-pending"),
    renew(0, b"missing", b"snmp:any", b"job-no-group"),
    renew(OWNERSHIP_FLAG_COLLECTING, b"", b"bad", b"job-invalid"),
    OwnershipRequestItem {
        intent: OWNERSHIP_INTENT_RELEASE,
        ..renew(0, b"", b"snmp:released", b"job-released")
    },
];

/// The status the fixture provider answers for each item.
pub const STATUSES: [u16; 6] = [
    OWNERSHIP_STATUS_OWNED,
    OWNERSHIP_STATUS_STANDBY,
    OWNERSHIP_STATUS_PENDING,
    OWNERSHIP_STATUS_NO_GROUP,
    OWNERSHIP_STATUS_INVALID_UNIT,
    OWNERSHIP_STATUS_RELEASED,
];

/// The six-item fixture request.
pub fn request() -> OwnershipRequest<'static> {
    OwnershipRequest {
        consumer_id: CONSUMER_ID,
        consumer_name: CONSUMER_NAME,
        items: &ITEMS,
    }
}

/// The probe: the fixture consumer without items.
pub fn probe() -> OwnershipRequest<'static> {
    OwnershipRequest {
        items: &[],
        ..request()
    }
}

/// Checks a decoded request against the fixture: the consumer, and either no
/// items or every item equal to its fixture row.
pub fn check_request(view: &OwnershipRequestView<'_>) -> Result<(), String> {
    if view.consumer_id != CONSUMER_ID || view.consumer_name.as_bytes() != CONSUMER_NAME {
        return Err("consumer differs".into());
    }
    if view.item_count == 0 {
        return Ok(());
    }
    if view.item_count as usize != ITEMS.len() {
        return Err(format!("item count {}", view.item_count));
    }
    for (i, want) in ITEMS.iter().enumerate() {
        let item = view.item(i as u32).map_err(|e| format!("item {i}: {e}"))?;
        let same = item.intent == want.intent
            && item.flags == want.flags
            && item.node_id == want.node_id
            && item.group.as_bytes() == want.group
            && item.unit.as_bytes() == want.unit
            && item.module.as_bytes() == want.module
            && item.job.as_bytes() == want.job;
        if !same {
            return Err(format!("item {i} differs"));
        }
    }
    Ok(())
}

/// Checks a decoded response against the fixture: the header values, and
/// either no items (`probe`) or every fixture status.
pub fn check_response(view: &OwnershipResponseView<'_>, probe: bool) -> Result<(), String> {
    let header = (view.provider_instance, view.lease_ms, view.renew_ms);
    if header != (PROVIDER_INSTANCE, LEASE_MS, RENEW_MS) {
        return Err(format!("header {header:?}"));
    }
    let want: &[u16] = if probe { &[] } else { &STATUSES };
    if view.item_count as usize != want.len() {
        return Err(format!("item count {}", view.item_count));
    }
    for (i, &status) in want.iter().enumerate() {
        let got = view.status(i as u32).map_err(|e| e.to_string())?;
        if got != status {
            return Err(format!("status {i} = {got}, want {status}"));
        }
    }
    Ok(())
}
