//! COLLECTION_OWNERSHIP codec (method 6).
//!
//! The wire layout and its validation rules are defined in
//! `docs/codec-collection-ownership.md`.

use super::lookup::common::{
    LOOKUP_DIR_ENTRY_SIZE, checked_subslice, lookup_data_offset, lookup_string, put_u16, put_u32,
    put_u64, u16_at, u32_at, u64_at, validate_lookup_dir,
};
use crate::protocol::{NipcError, StrView, align8};

pub const OWNERSHIP_REQ_HDR_SIZE: usize = 32;
pub const OWNERSHIP_REQ_ITEM_HDR_SIZE: usize = 56;
pub const OWNERSHIP_RESP_HDR_SIZE: usize = 32;
pub const OWNERSHIP_RESP_ITEM_SIZE: usize = 8;
pub const OWNERSHIP_NODE_ID_SIZE: usize = 16;

pub const OWNERSHIP_CONSUMER_NAME_MAX: usize = 64;
pub const OWNERSHIP_GROUP_MAX: usize = 64;
pub const OWNERSHIP_UNIT_MAX: usize = 255;
pub const OWNERSHIP_MODULE_MAX: usize = 64;
pub const OWNERSHIP_JOB_MAX: usize = 255;

pub const OWNERSHIP_INTENT_RENEW: u16 = 0;
pub const OWNERSHIP_INTENT_RELEASE: u16 = 1;

pub const OWNERSHIP_FLAG_COLLECTING: u16 = 0x0001;

pub const OWNERSHIP_STATUS_OWNED: u16 = 0;
pub const OWNERSHIP_STATUS_STANDBY: u16 = 1;
pub const OWNERSHIP_STATUS_PENDING: u16 = 2;
pub const OWNERSHIP_STATUS_RELEASED: u16 = 3;
pub const OWNERSHIP_STATUS_NO_GROUP: u16 = 4;
pub const OWNERSHIP_STATUS_INVALID_UNIT: u16 = 5;

/// Marks a response item the handler has not set.
const OWNERSHIP_STATUS_UNSET: u16 = 0xffff;

/// String limits of a request item, in wire order: group, unit, module, job.
const OWNERSHIP_ITEM_STRING_LIMITS: [(usize, usize); 4] = [
    (0, OWNERSHIP_GROUP_MAX),
    (1, OWNERSHIP_UNIT_MAX),
    (1, OWNERSHIP_MODULE_MAX),
    (1, OWNERSHIP_JOB_MAX),
];

/// One unit of an owned COLLECTION_OWNERSHIP request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OwnershipRequestItem<'a> {
    pub intent: u16,
    pub flags: u16,
    pub node_id: [u8; OWNERSHIP_NODE_ID_SIZE],
    pub group: &'a [u8],
    pub unit: &'a [u8],
    pub module: &'a [u8],
    pub job: &'a [u8],
}

/// Encode input of a COLLECTION_OWNERSHIP request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnershipRequest<'a> {
    pub consumer_id: u64,
    pub consumer_name: &'a [u8],
    pub items: &'a [OwnershipRequestItem<'a>],
}

/// A decoded, validated request. It borrows the request buffer and is valid
/// only while that buffer lives; copy what you keep.
#[derive(Debug, Clone, Copy)]
pub struct OwnershipRequestView<'a> {
    pub consumer_id: u64,
    pub consumer_name: StrView<'a>,
    pub item_count: u32,
    packed_start: usize,
    payload: &'a [u8],
}

/// One decoded request item. The strings borrow the request buffer.
/// Copy them before that buffer is reused or the handler returns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnershipRequestItemView<'a> {
    pub intent: u16,
    pub flags: u16,
    pub node_id: [u8; OWNERSHIP_NODE_ID_SIZE],
    pub group: StrView<'a>,
    pub unit: StrView<'a>,
    pub module: StrView<'a>,
    pub job: StrView<'a>,
}

/// Encode input of a COLLECTION_OWNERSHIP response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnershipResponse<'a> {
    pub provider_instance: u64,
    pub lease_ms: u32,
    pub renew_ms: u32,
    pub statuses: &'a [u16],
}

/// A decoded, validated response. It borrows the response buffer and is
/// valid only while that buffer lives. Copy any data needed later.
#[derive(Debug, Clone, Copy)]
pub struct OwnershipResponseView<'a> {
    pub provider_instance: u64,
    pub lease_ms: u32,
    pub renew_ms: u32,
    pub item_count: u32,
    payload: &'a [u8],
}

fn valid_ownership_intent(intent: u16, flags: u16) -> bool {
    match intent {
        OWNERSHIP_INTENT_RENEW => flags & !OWNERSHIP_FLAG_COLLECTING == 0,
        OWNERSHIP_INTENT_RELEASE => flags == 0,
        _ => false,
    }
}

fn valid_ownership_status(status: u16) -> bool {
    status <= OWNERSHIP_STATUS_INVALID_UNIT
}

/// Reports whether `status` is a valid answer to a request item with
/// `intent`: RELEASED for RELEASE, any other defined status for RENEW.
pub fn ownership_status_matches_intent(intent: u16, status: u16) -> bool {
    if intent == OWNERSHIP_INTENT_RELEASE {
        status == OWNERSHIP_STATUS_RELEASED
    } else {
        intent == OWNERSHIP_INTENT_RENEW
            && valid_ownership_status(status)
            && status != OWNERSHIP_STATUS_RELEASED
    }
}

fn valid_ownership_header_values(provider_instance: u64, lease_ms: u32, renew_ms: u32) -> bool {
    provider_instance != 0 && lease_ms != 0 && renew_ms != 0 && renew_ms <= lease_ms
}

fn ownership_string_valid(s: &[u8], min_len: usize, max_len: usize) -> bool {
    (min_len..=max_len).contains(&s.len()) && !s.contains(&0)
}

fn ownership_resp_item_offset(index: usize) -> usize {
    OWNERSHIP_RESP_HDR_SIZE + index * OWNERSHIP_RESP_ITEM_SIZE
}

fn valid_ownership_response_item(item: &[u8]) -> bool {
    valid_ownership_status(u16_at(item, 0)) && u16_at(item, 2) == 0 && u32_at(item, 4) == 0
}

fn ownership_item_strings<'a>(item: &OwnershipRequestItem<'a>) -> [&'a [u8]; 4] {
    [item.group, item.unit, item.module, item.job]
}

fn validate_ownership_item_input(item: &OwnershipRequestItem<'_>) -> Result<(), NipcError> {
    if !valid_ownership_intent(item.intent, item.flags) {
        return Err(NipcError::BadLayout);
    }
    let strings = ownership_item_strings(item);
    for (s, (min_len, max_len)) in strings.iter().zip(OWNERSHIP_ITEM_STRING_LIMITS) {
        if !ownership_string_valid(s, min_len, max_len) {
            return Err(NipcError::BadLayout);
        }
    }
    Ok(())
}

/// Encoded length of a validated item. The string limits keep it far below
/// any overflow.
fn ownership_item_size(item: &OwnershipRequestItem<'_>) -> usize {
    let strings = item.group.len() + item.unit.len() + item.module.len() + item.job.len();
    OWNERSHIP_REQ_ITEM_HDR_SIZE + strings + 4
}

/// Validates `req` and returns its encoded length.
pub fn ownership_request_size(req: &OwnershipRequest<'_>) -> Result<usize, NipcError> {
    if req.consumer_id == 0
        || !ownership_string_valid(req.consumer_name, 1, OWNERSHIP_CONSUMER_NAME_MAX)
    {
        return Err(NipcError::BadLayout);
    }
    let item_count = req.items.len();
    check_u32(item_count)?;
    let packed_start = item_count
        .checked_mul(LOOKUP_DIR_ENTRY_SIZE)
        .and_then(|v| v.checked_add(OWNERSHIP_REQ_HDR_SIZE))
        .ok_or(NipcError::Overflow)?;
    let mut next = req.consumer_name.len() + 1;
    for item in req.items {
        validate_ownership_item_input(item)?;
        let start = next.checked_add(7).ok_or(NipcError::Overflow)? & !7;
        next = start
            .checked_add(ownership_item_size(item))
            .ok_or(NipcError::Overflow)?;
    }
    let total = packed_start.checked_add(next).ok_or(NipcError::Overflow)?;
    check_u32(total)?;
    Ok(total)
}

fn check_u32(value: usize) -> Result<(), NipcError> {
    u32::try_from(value)
        .map(drop)
        .map_err(|_| NipcError::Overflow)
}

/// Writes `req` into `buf` and returns the encoded length.
pub fn encode_ownership_request(
    req: &OwnershipRequest<'_>,
    buf: &mut [u8],
) -> Result<usize, NipcError> {
    let total = ownership_request_size(req)?;
    if total > buf.len() {
        return Err(NipcError::Overflow);
    }
    let out = &mut buf[..total];
    out.fill(0);
    let packed_start = OWNERSHIP_REQ_HDR_SIZE + req.items.len() * LOOKUP_DIR_ENTRY_SIZE;

    // The sizes below are bounded by ownership_request_size, which checked
    // that the whole payload fits in u32.
    put_u16(out, 0, 1);
    put_u32(out, 4, req.items.len() as u32);
    put_u64(out, 8, req.consumer_id);
    let name = req.consumer_name;
    put_u32(out, 20, name.len() as u32);
    let name_end = packed_start + name.len();
    out[packed_start..name_end].copy_from_slice(name);

    let mut next = name.len() + 1;
    for (i, item) in req.items.iter().enumerate() {
        let start = align8(next);
        let size = ownership_item_size(item);
        let dir = OWNERSHIP_REQ_HDR_SIZE + i * LOOKUP_DIR_ENTRY_SIZE;
        put_u32(out, dir, start as u32);
        put_u32(out, dir + 4, size as u32);
        let item_start = packed_start + start;
        encode_ownership_item(item, &mut out[item_start..item_start + size]);
        next = start + size;
    }
    Ok(total)
}

fn encode_ownership_item(item: &OwnershipRequestItem<'_>, out: &mut [u8]) {
    put_u16(out, 0, 1);
    put_u16(out, 2, item.intent);
    put_u16(out, 4, item.flags);
    out[8..24].copy_from_slice(&item.node_id);
    let mut off = OWNERSHIP_REQ_ITEM_HDR_SIZE;
    for (i, s) in ownership_item_strings(item).iter().enumerate() {
        let field = 24 + i * 8;
        put_u32(out, field, off as u32);
        put_u32(out, field + 4, s.len() as u32);
        out[off..off + s.len()].copy_from_slice(s);
        off += s.len() + 1;
    }
}

impl<'a> OwnershipRequestView<'a> {
    /// Decodes and fully validates a request. The view borrows `buf`.
    pub fn decode(buf: &'a [u8]) -> Result<Self, NipcError> {
        if buf.len() < OWNERSHIP_REQ_HDR_SIZE {
            return Err(NipcError::Truncated);
        }
        if u16_at(buf, 0) != 1
            || u16_at(buf, 2) != 0
            || u32_at(buf, 24) != 0
            || u32_at(buf, 28) != 0
        {
            return Err(NipcError::BadLayout);
        }
        let consumer_id = u64_at(buf, 8);
        if consumer_id == 0 || u32_at(buf, 16) != 0 {
            return Err(NipcError::BadLayout);
        }
        let name_len = u32_at(buf, 20) as usize;
        if !(1..=OWNERSHIP_CONSUMER_NAME_MAX).contains(&name_len) {
            return Err(NipcError::BadLayout);
        }
        let item_count = u32_at(buf, 4);
        let packed_start = lookup_data_offset(OWNERSHIP_REQ_HDR_SIZE, item_count)?;
        if packed_start > buf.len() {
            return Err(NipcError::Truncated);
        }
        let packed = &buf[packed_start..];
        let (consumer_name, name_end) = lookup_string(packed, 0, 0, name_len)?;
        validate_lookup_dir(
            buf,
            OWNERSHIP_REQ_HDR_SIZE,
            item_count,
            packed.len(),
            OWNERSHIP_REQ_ITEM_HDR_SIZE,
            None,
        )?;
        let mut end = name_end;
        for i in 0..item_count as usize {
            let dir = OWNERSHIP_REQ_HDR_SIZE + i * LOOKUP_DIR_ENTRY_SIZE;
            let off = u32_at(buf, dir) as usize;
            let len = u32_at(buf, dir + 4) as usize;
            // Packing is canonical: each item starts at the first aligned
            // offset after the previous field, and the padding is zero.
            if off != align8(end) || packed[end..off].iter().any(|&b| b != 0) {
                return Err(NipcError::BadLayout);
            }
            decode_ownership_item(checked_subslice(packed, 0, off, len)?)?;
            end = off + len;
        }
        if end != packed.len() {
            return Err(NipcError::BadLayout);
        }
        Ok(Self {
            consumer_id,
            consumer_name,
            item_count,
            packed_start,
            payload: buf,
        })
    }

    /// Returns request item `index`. The request was validated by the
    /// decoder, so an error means `index` is out of range.
    pub fn item(&self, index: u32) -> Result<OwnershipRequestItemView<'a>, NipcError> {
        decode_ownership_item(self.raw_item(index)?)
    }

    fn raw_item(&self, index: u32) -> Result<&'a [u8], NipcError> {
        if index >= self.item_count {
            return Err(NipcError::OutOfBounds);
        }
        let dir = OWNERSHIP_REQ_HDR_SIZE + index as usize * LOOKUP_DIR_ENTRY_SIZE;
        let off = u32_at(self.payload, dir) as usize;
        let len = u32_at(self.payload, dir + 4) as usize;
        checked_subslice(self.payload, self.packed_start, off, len)
    }

    /// Intent of a validated request item.
    fn item_intent(&self, index: u32) -> Result<u16, NipcError> {
        Ok(u16_at(self.raw_item(index)?, 2))
    }
}

fn decode_ownership_item(item: &[u8]) -> Result<OwnershipRequestItemView<'_>, NipcError> {
    if item.len() < OWNERSHIP_REQ_ITEM_HDR_SIZE {
        return Err(NipcError::Truncated);
    }
    let intent = u16_at(item, 2);
    let flags = u16_at(item, 4);
    if u16_at(item, 0) != 1 || u16_at(item, 6) != 0 || !valid_ownership_intent(intent, flags) {
        return Err(NipcError::BadLayout);
    }
    let mut next = OWNERSHIP_REQ_ITEM_HDR_SIZE;
    let group = decode_ownership_string(item, 0, &mut next)?;
    let unit = decode_ownership_string(item, 1, &mut next)?;
    let module = decode_ownership_string(item, 2, &mut next)?;
    let job = decode_ownership_string(item, 3, &mut next)?;
    if next != item.len() {
        return Err(NipcError::BadLayout);
    }
    let mut node_id = [0u8; OWNERSHIP_NODE_ID_SIZE];
    node_id.copy_from_slice(&item[8..24]);
    Ok(OwnershipRequestItemView {
        intent,
        flags,
        node_id,
        group,
        unit,
        module,
        job,
    })
}

/// Decodes string `index` of a request item. It must start at `next`, right
/// after the previous field, and on success `next` moves past its NUL.
fn decode_ownership_string<'a>(
    item: &'a [u8],
    index: usize,
    next: &mut usize,
) -> Result<StrView<'a>, NipcError> {
    let (min_len, max_len) = OWNERSHIP_ITEM_STRING_LIMITS[index];
    let field = 24 + index * 8;
    let off = u32_at(item, field) as usize;
    let len = u32_at(item, field + 4) as usize;
    if off != *next || !(min_len..=max_len).contains(&len) {
        return Err(NipcError::BadLayout);
    }
    let (view, end) = lookup_string(item, OWNERSHIP_REQ_ITEM_HDR_SIZE, off, len)?;
    *next = end;
    Ok(view)
}

/// Returns the encoded length of a response with `item_count` items.
pub fn ownership_response_size(item_count: usize) -> Result<usize, NipcError> {
    let total = item_count
        .checked_mul(OWNERSHIP_RESP_ITEM_SIZE)
        .and_then(|v| v.checked_add(OWNERSHIP_RESP_HDR_SIZE))
        .ok_or(NipcError::Overflow)?;
    check_u32(total)?;
    Ok(total)
}

/// Writes `resp` into `buf` and returns the encoded length.
pub fn encode_ownership_response(
    resp: &OwnershipResponse<'_>,
    buf: &mut [u8],
) -> Result<usize, NipcError> {
    if !valid_ownership_header_values(resp.provider_instance, resp.lease_ms, resp.renew_ms) {
        return Err(NipcError::BadLayout);
    }
    if !resp.statuses.iter().all(|&s| valid_ownership_status(s)) {
        return Err(NipcError::BadLayout);
    }
    let total = ownership_response_size(resp.statuses.len())?;
    if total > buf.len() {
        return Err(NipcError::Overflow);
    }
    let out = &mut buf[..total];
    out.fill(0);
    write_ownership_response_header(
        out,
        resp.statuses.len() as u32,
        resp.provider_instance,
        resp.lease_ms,
        resp.renew_ms,
    );
    for (i, &status) in resp.statuses.iter().enumerate() {
        put_u16(out, ownership_resp_item_offset(i), status);
    }
    Ok(total)
}

fn write_ownership_response_header(
    out: &mut [u8],
    item_count: u32,
    provider_instance: u64,
    lease_ms: u32,
    renew_ms: u32,
) {
    put_u16(out, 0, 1);
    put_u16(out, 2, 0);
    put_u32(out, 4, item_count);
    put_u64(out, 8, provider_instance);
    put_u32(out, 16, lease_ms);
    put_u32(out, 20, renew_ms);
    put_u32(out, 24, 0);
    put_u32(out, 28, 0);
}

impl<'a> OwnershipResponseView<'a> {
    /// Decodes and fully validates a response. The view borrows `buf`.
    pub fn decode(buf: &'a [u8]) -> Result<Self, NipcError> {
        if buf.len() < OWNERSHIP_RESP_HDR_SIZE {
            return Err(NipcError::Truncated);
        }
        if u16_at(buf, 0) != 1
            || u16_at(buf, 2) != 0
            || u32_at(buf, 24) != 0
            || u32_at(buf, 28) != 0
        {
            return Err(NipcError::BadLayout);
        }
        let provider_instance = u64_at(buf, 8);
        let lease_ms = u32_at(buf, 16);
        let renew_ms = u32_at(buf, 20);
        if !valid_ownership_header_values(provider_instance, lease_ms, renew_ms) {
            return Err(NipcError::BadLayout);
        }
        let item_count = u32_at(buf, 4);
        let total = (item_count as usize)
            .checked_mul(OWNERSHIP_RESP_ITEM_SIZE)
            .and_then(|v| v.checked_add(OWNERSHIP_RESP_HDR_SIZE))
            .ok_or(NipcError::BadItemCount)?;
        if buf.len() < total {
            return Err(NipcError::Truncated);
        }
        if buf.len() != total {
            return Err(NipcError::BadLayout);
        }
        let items = &buf[OWNERSHIP_RESP_HDR_SIZE..];
        if !items
            .chunks_exact(OWNERSHIP_RESP_ITEM_SIZE)
            .all(valid_ownership_response_item)
        {
            return Err(NipcError::BadLayout);
        }
        Ok(Self {
            provider_instance,
            lease_ms,
            renew_ms,
            item_count,
            payload: buf,
        })
    }

    /// Returns the status of response item `index`.
    pub fn status(&self, index: u32) -> Result<u16, NipcError> {
        if index >= self.item_count {
            return Err(NipcError::OutOfBounds);
        }
        Ok(u16_at(
            self.payload,
            ownership_resp_item_offset(index as usize),
        ))
    }
}

/// Builds a COLLECTION_OWNERSHIP response with a fixed number of items in a
/// caller-owned buffer. The handler sets the header values and one status per
/// item.
pub struct OwnershipBuilder<'a> {
    buf: &'a mut [u8],
    item_count: u32,
    provider_instance: u64,
    lease_ms: u32,
    renew_ms: u32,
    error: Option<NipcError>,
}

impl<'a> OwnershipBuilder<'a> {
    /// Prepares a builder for `item_count` items. Panics if `buf` cannot hold
    /// them; size `buf` with [`ownership_response_size`].
    pub fn new(buf: &'a mut [u8], item_count: u32) -> Self {
        match Self::prepare(buf, item_count) {
            Ok(builder) => builder,
            Err(_) => panic!("OwnershipBuilder buffer too small"),
        }
    }

    fn prepare(buf: &'a mut [u8], item_count: u32) -> Result<Self, NipcError> {
        let total = ownership_response_size(item_count as usize)?;
        if buf.len() < total {
            return Err(NipcError::Overflow);
        }
        let buf = &mut buf[..total];
        for i in 0..item_count as usize {
            let base = ownership_resp_item_offset(i);
            put_u16(buf, base, OWNERSHIP_STATUS_UNSET);
            put_u16(buf, base + 2, 0);
            put_u32(buf, base + 4, 0);
        }
        Ok(Self {
            buf,
            item_count,
            provider_instance: 0,
            lease_ms: 0,
            renew_ms: 0,
            error: None,
        })
    }

    /// Number of response items.
    pub fn item_count(&self) -> u32 {
        self.item_count
    }

    /// Sets the provider instance and the lease timing of the response.
    pub fn set_header(&mut self, provider_instance: u64, lease_ms: u32, renew_ms: u32) {
        self.provider_instance = provider_instance;
        self.lease_ms = lease_ms;
        self.renew_ms = renew_ms;
    }

    /// Sets the status of response item `index`.
    pub fn set_status(&mut self, index: u32, status: u16) -> Result<(), NipcError> {
        if index >= self.item_count || !valid_ownership_status(status) {
            self.error = Some(NipcError::BadLayout);
            return Err(NipcError::BadLayout);
        }
        let base = ownership_resp_item_offset(index as usize);
        put_u16(self.buf, base, status);
        Ok(())
    }

    /// First error recorded by the builder.
    pub fn error(&self) -> Option<NipcError> {
        self.error
    }

    /// Validates the response and writes its header. Returns the encoded
    /// length.
    pub fn finish(self) -> Result<usize, NipcError> {
        if let Some(err) = self.error {
            return Err(err);
        }
        if !valid_ownership_header_values(self.provider_instance, self.lease_ms, self.renew_ms) {
            return Err(NipcError::BadLayout);
        }
        for i in 0..self.item_count as usize {
            if u16_at(self.buf, ownership_resp_item_offset(i)) == OWNERSHIP_STATUS_UNSET {
                return Err(NipcError::BadLayout);
            }
        }
        write_ownership_response_header(
            self.buf,
            self.item_count,
            self.provider_instance,
            self.lease_ms,
            self.renew_ms,
        );
        Ok(self.buf.len())
    }
}

/// Decodes `req`, calls `handler` with the request view and a response
/// builder, and validates the response. A malformed request returns its
/// decode error and a response buffer too small for the items returns
/// `Overflow`; a handler that fails, or that leaves a status unset or answers
/// an item against its intent, returns `HandlerFailed`.
pub fn dispatch_collection_ownership<F>(
    req: &[u8],
    resp: &mut [u8],
    handler: F,
) -> Result<usize, NipcError>
where
    F: FnOnce(&OwnershipRequestView, &mut OwnershipBuilder) -> bool,
{
    let request = OwnershipRequestView::decode(req)?;
    let mut builder = OwnershipBuilder::prepare(resp, request.item_count)?;
    if !handler(&request, &mut builder) {
        return Err(NipcError::HandlerFailed);
    }
    let n = builder.finish().map_err(|_| NipcError::HandlerFailed)?;
    for i in 0..request.item_count {
        let status = u16_at(resp, ownership_resp_item_offset(i as usize));
        if !ownership_status_matches_intent(request.item_intent(i)?, status) {
            return Err(NipcError::HandlerFailed);
        }
    }
    Ok(n)
}

#[cfg(test)]
#[path = "collection_ownership_tests.rs"]
mod tests;
