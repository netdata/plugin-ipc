/*
 * COLLECTION_OWNERSHIP codec (method 6). The wire layout and its
 * validation rules are defined in docs/codec-collection-ownership.md.
 */

#include "netipc_protocol_collection_ownership_internal.h"

_Static_assert(sizeof(nipc_ownership_req_header_wire_t) ==
                   NIPC_OWNERSHIP_REQ_HDR_SIZE,
               "ownership request header must be 32 bytes");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t, layout_version) == 0,
               "");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t, flags) == 2, "");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t, item_count) == 4, "");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t, consumer_id) == 8,
               "");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t,
                        consumer_name_offset) == 16,
               "");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t,
                        consumer_name_length) == 20,
               "");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t, reserved0) == 24, "");
_Static_assert(offsetof(nipc_ownership_req_header_wire_t, reserved1) == 28, "");

_Static_assert(sizeof(nipc_ownership_req_item_wire_t) ==
                   NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE,
               "ownership request item header must be 56 bytes");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, layout_version) == 0,
               "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, intent) == 2, "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, flags) == 4, "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, reserved0) == 6, "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, node_id) == 8, "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, group_offset) == 24,
               "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, group_length) == 28,
               "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, unit_offset) == 32, "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, unit_length) == 36, "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, module_offset) == 40,
               "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, module_length) == 44,
               "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, job_offset) == 48, "");
_Static_assert(offsetof(nipc_ownership_req_item_wire_t, job_length) == 52, "");

_Static_assert(sizeof(nipc_ownership_resp_header_wire_t) ==
                   NIPC_OWNERSHIP_RESP_HDR_SIZE,
               "ownership response header must be 32 bytes");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t, layout_version) == 0,
               "");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t, flags) == 2, "");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t, item_count) == 4,
               "");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t,
                        provider_instance) == 8,
               "");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t, lease_ms) == 16, "");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t, renew_ms) == 20, "");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t, reserved0) == 24,
               "");
_Static_assert(offsetof(nipc_ownership_resp_header_wire_t, reserved1) == 28,
               "");

_Static_assert(sizeof(nipc_ownership_resp_item_wire_t) ==
                   NIPC_OWNERSHIP_RESP_ITEM_SIZE,
               "ownership response item must be 8 bytes");
_Static_assert(offsetof(nipc_ownership_resp_item_wire_t, status) == 0, "");
_Static_assert(offsetof(nipc_ownership_resp_item_wire_t, reserved0) == 2, "");
_Static_assert(offsetof(nipc_ownership_resp_item_wire_t, reserved1) == 4, "");

/* Marks a builder item the handler has not set. Never valid on the wire. */
#define OWNERSHIP_STATUS_UNSET 0xFFFFu

#define OWNERSHIP_ITEM_STRINGS 4u

/* Item strings in wire order: group, unit, module, job. */
static const uint32_t ownership_string_min[OWNERSHIP_ITEM_STRINGS] = {
    0u, 1u, 1u, 1u};
static const uint32_t ownership_string_max[OWNERSHIP_ITEM_STRINGS] = {
    NIPC_OWNERSHIP_GROUP_MAX, NIPC_OWNERSHIP_UNIT_MAX,
    NIPC_OWNERSHIP_MODULE_MAX, NIPC_OWNERSHIP_JOB_MAX};

static bool ownership_intent_valid(uint16_t intent, uint16_t flags) {
  switch (intent) {
  case NIPC_OWNERSHIP_INTENT_RENEW:
    return (flags & ~NIPC_OWNERSHIP_FLAG_COLLECTING) == 0;
  case NIPC_OWNERSHIP_INTENT_RELEASE:
    return flags == 0;
  default:
    return false;
  }
}

static bool ownership_status_valid(uint16_t status) {
  return status <= NIPC_OWNERSHIP_STATUS_INVALID_UNIT;
}

static bool ownership_header_values_valid(uint64_t provider_instance,
                                          uint32_t lease_ms,
                                          uint32_t renew_ms) {
  return provider_instance != 0 && lease_ms != 0 && renew_ms != 0 &&
         renew_ms <= lease_ms;
}

bool nipc_ownership_status_matches_intent(uint16_t intent, uint16_t status) {
  if (intent == NIPC_OWNERSHIP_INTENT_RELEASE)
    return status == NIPC_OWNERSHIP_STATUS_RELEASED;
  return intent == NIPC_OWNERSHIP_INTENT_RENEW &&
         ownership_status_valid(status) &&
         status != NIPC_OWNERSHIP_STATUS_RELEASED;
}

static bool ownership_bytes_zero(const uint8_t *p, size_t len) {
  for (size_t i = 0; i < len; i++) {
    if (p[i] != 0)
      return false;
  }
  return true;
}

static bool ownership_source_string_valid(nipc_str_view_t s, uint32_t min_len,
                                          uint32_t max_len) {
  if (s.len < min_len || s.len > max_len)
    return false;
  return !nipc_lookup_source_string_invalid(s.ptr, s.len, false);
}

static void ownership_item_strings(const nipc_ownership_req_item_t *item,
                                   nipc_str_view_t out[OWNERSHIP_ITEM_STRINGS]) {
  out[0] = item->group;
  out[1] = item->unit;
  out[2] = item->module;
  out[3] = item->job;
}

/* Encoded item length. The string limits keep it far below any overflow. */
static uint32_t ownership_item_size(const nipc_ownership_req_item_t *item) {
  return NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE + item->group.len + item->unit.len +
         item->module.len + item->job.len + OWNERSHIP_ITEM_STRINGS;
}

static nipc_error_t
ownership_item_input_validate(const nipc_ownership_req_item_t *item) {
  if (!ownership_intent_valid(item->intent, item->flags))
    return NIPC_ERR_BAD_LAYOUT;

  nipc_str_view_t strings[OWNERSHIP_ITEM_STRINGS];
  ownership_item_strings(item, strings);
  for (uint32_t i = 0; i < OWNERSHIP_ITEM_STRINGS; i++) {
    if (!ownership_source_string_valid(strings[i], ownership_string_min[i],
                                       ownership_string_max[i]))
      return NIPC_ERR_BAD_LAYOUT;
  }
  return NIPC_OK;
}

/* ------------------------------------------------------------------ */
/*  Request encode                                                     */
/* ------------------------------------------------------------------ */

nipc_error_t nipc_ownership_req_size(const nipc_ownership_req_t *req,
                                     size_t *size_out) {
  if (!req || !size_out)
    return NIPC_ERR_BAD_LAYOUT;
  if (req->consumer_id == 0 ||
      !ownership_source_string_valid(req->consumer_name, 1,
                                     NIPC_OWNERSHIP_CONSUMER_NAME_MAX))
    return NIPC_ERR_BAD_LAYOUT;
  if (req->item_count > 0 && !req->items)
    return NIPC_ERR_BAD_LAYOUT;

  /* A u32 count times 8 always fits u64. */
  uint64_t packed_start = (uint64_t)NIPC_OWNERSHIP_REQ_HDR_SIZE +
                          (uint64_t)req->item_count * NIPC_LOOKUP_DIR_ENTRY_SIZE;
  uint64_t next = (uint64_t)req->consumer_name.len + 1u;
  for (uint32_t i = 0; i < req->item_count; i++) {
    const nipc_ownership_req_item_t *item = &req->items[i];
    nipc_error_t err = ownership_item_input_validate(item);
    if (err != NIPC_OK)
      return err;

    uint64_t start;
    if (nipc_lookup_align8_u64_over_limit(next, UINT32_MAX, &start) ||
        nipc_lookup_add_u64_over_limit(start, ownership_item_size(item),
                                       UINT32_MAX, &next))
      return NIPC_ERR_OVERFLOW;
  }

  uint64_t total;
  if (nipc_lookup_add_u64_over_limit(packed_start, next, UINT32_MAX, &total))
    return NIPC_ERR_OVERFLOW;

  /* total <= UINT32_MAX, so it fits size_t. */
  *size_out = (size_t)total;
  return NIPC_OK;
}

static void ownership_item_write(uint8_t *out,
                                 const nipc_ownership_req_item_t *item) {
  nipc_str_view_t strings[OWNERSHIP_ITEM_STRINGS];
  ownership_item_strings(item, strings);

  uint32_t offsets[OWNERSHIP_ITEM_STRINGS];
  uint32_t off = NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE;
  for (uint32_t i = 0; i < OWNERSHIP_ITEM_STRINGS; i++) {
    offsets[i] = off;
    if (strings[i].len > 0)
      memcpy(out + off, strings[i].ptr, strings[i].len);
    /* The NUL is already there: the encoder zeroes the payload. */
    off += strings[i].len + 1u;
  }

  nipc_ownership_req_item_wire_t wire = {
      .layout_version = 1,
      .intent = item->intent,
      .flags = item->flags,
      .reserved0 = 0,
      .group_offset = offsets[0],
      .group_length = strings[0].len,
      .unit_offset = offsets[1],
      .unit_length = strings[1].len,
      .module_offset = offsets[2],
      .module_length = strings[2].len,
      .job_offset = offsets[3],
      .job_length = strings[3].len,
  };
  memcpy(wire.node_id, item->node_id, sizeof(wire.node_id));
  memcpy(out, &wire, sizeof(wire));
}

nipc_error_t nipc_ownership_req_encode(const nipc_ownership_req_t *req,
                                       void *buf, size_t buf_len,
                                       size_t *encoded_len_out) {
  size_t total;
  nipc_error_t err = nipc_ownership_req_size(req, &total);
  if (err != NIPC_OK)
    return err;
  if (!buf || buf_len < total)
    return NIPC_ERR_OVERFLOW;

  uint8_t *p = (uint8_t *)buf;
  memset(p, 0, total);

  size_t packed_start = NIPC_OWNERSHIP_REQ_HDR_SIZE +
                        (size_t)req->item_count * NIPC_LOOKUP_DIR_ENTRY_SIZE;
  nipc_ownership_req_header_wire_t hdr = {
      .layout_version = 1,
      .flags = 0,
      .item_count = req->item_count,
      .consumer_id = req->consumer_id,
      .consumer_name_offset = 0,
      .consumer_name_length = req->consumer_name.len,
      .reserved0 = 0,
      .reserved1 = 0,
  };
  memcpy(p, &hdr, sizeof(hdr));
  memcpy(p + packed_start, req->consumer_name.ptr, req->consumer_name.len);

  /* Canonical packing: each item starts at the first 8-byte aligned
   * offset after the consumer name or the previous item. */
  size_t next = (size_t)req->consumer_name.len + 1u;
  for (uint32_t i = 0; i < req->item_count; i++) {
    const nipc_ownership_req_item_t *item = &req->items[i];
    size_t start = nipc_align8(next);
    uint32_t size = ownership_item_size(item);
    nipc_lookup_dir_entry_t entry = {
        .offset = (uint32_t)start,
        .length = size,
    };
    memcpy(p + NIPC_OWNERSHIP_REQ_HDR_SIZE +
               (size_t)i * NIPC_LOOKUP_DIR_ENTRY_SIZE,
           &entry, sizeof(entry));
    ownership_item_write(p + packed_start + start, item);
    next = start + size;
  }

  if (encoded_len_out)
    *encoded_len_out = total;
  return NIPC_OK;
}

/* ------------------------------------------------------------------ */
/*  Request decode                                                     */
/* ------------------------------------------------------------------ */

static nipc_error_t ownership_item_decode(const uint8_t *item,
                                          uint32_t item_len,
                                          nipc_ownership_req_item_view_t *out) {
  if (item_len < NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE)
    return NIPC_ERR_TRUNCATED;

  nipc_ownership_req_item_wire_t wire;
  memcpy(&wire, item, sizeof(wire));
  if (wire.layout_version != 1 || wire.reserved0 != 0 ||
      !ownership_intent_valid(wire.intent, wire.flags))
    return NIPC_ERR_BAD_LAYOUT;

  const uint32_t offsets[OWNERSHIP_ITEM_STRINGS] = {
      wire.group_offset, wire.unit_offset, wire.module_offset,
      wire.job_offset};
  const uint32_t lengths[OWNERSHIP_ITEM_STRINGS] = {
      wire.group_length, wire.unit_length, wire.module_length,
      wire.job_length};
  nipc_str_view_t views[OWNERSHIP_ITEM_STRINGS];

  /* Each string starts right after the previous string's NUL. */
  uint64_t next = NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE;
  for (uint32_t i = 0; i < OWNERSHIP_ITEM_STRINGS; i++) {
    if (offsets[i] != next)
      return NIPC_ERR_BAD_LAYOUT;
    if (lengths[i] < ownership_string_min[i] ||
        lengths[i] > ownership_string_max[i])
      return NIPC_ERR_BAD_LAYOUT;
    nipc_error_t err = nipc_lookup_string_view(
        item, item_len, NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE, offsets[i],
        lengths[i], &views[i], &next);
    if (err != NIPC_OK)
      return err;
  }
  if (next != item_len)
    return NIPC_ERR_BAD_LAYOUT;

  if (out) {
    out->intent = wire.intent;
    out->flags = wire.flags;
    memcpy(out->node_id, wire.node_id, sizeof(out->node_id));
    out->group = views[0];
    out->unit = views[1];
    out->module = views[2];
    out->job = views[3];
  }
  return NIPC_OK;
}

/* Directory end of a request with item_count items, if it fits buf_len. */
static nipc_error_t ownership_req_dir_end(uint32_t item_count, size_t buf_len,
                                          size_t *dir_end_out) {
  if (mul_would_overflow((size_t)item_count, NIPC_LOOKUP_DIR_ENTRY_SIZE))
    return NIPC_ERR_BAD_ITEM_COUNT;
  size_t dir_size = (size_t)item_count * NIPC_LOOKUP_DIR_ENTRY_SIZE;
#if SIZE_MAX <= UINT32_MAX
  if (dir_size > SIZE_MAX - NIPC_OWNERSHIP_REQ_HDR_SIZE)
    return NIPC_ERR_BAD_ITEM_COUNT;
#endif
  size_t dir_end = NIPC_OWNERSHIP_REQ_HDR_SIZE + dir_size;
  if (dir_end > buf_len)
    return NIPC_ERR_TRUNCATED;
  if (buf_len - dir_end > UINT32_MAX)
    return NIPC_ERR_BAD_ITEM_COUNT;
  *dir_end_out = dir_end;
  return NIPC_OK;
}

nipc_error_t nipc_ownership_req_decode(const void *buf, size_t buf_len,
                                       nipc_ownership_req_view_t *out) {
  if (!out)
    return NIPC_ERR_BAD_LAYOUT;
  if (!buf || buf_len < NIPC_OWNERSHIP_REQ_HDR_SIZE)
    return NIPC_ERR_TRUNCATED;

  const uint8_t *p = (const uint8_t *)buf;
  nipc_ownership_req_header_wire_t hdr;
  memcpy(&hdr, p, sizeof(hdr));
  if (hdr.layout_version != 1 || hdr.flags != 0 || hdr.reserved0 != 0 ||
      hdr.reserved1 != 0)
    return NIPC_ERR_BAD_LAYOUT;
  if (hdr.consumer_id == 0 || hdr.consumer_name_offset != 0)
    return NIPC_ERR_BAD_LAYOUT;
  if (hdr.consumer_name_length < 1 ||
      hdr.consumer_name_length > NIPC_OWNERSHIP_CONSUMER_NAME_MAX)
    return NIPC_ERR_BAD_LAYOUT;

  size_t dir_end;
  nipc_error_t err = ownership_req_dir_end(hdr.item_count, buf_len, &dir_end);
  if (err != NIPC_OK)
    return err;
  const uint8_t *dir = p + NIPC_OWNERSHIP_REQ_HDR_SIZE;
  const uint8_t *packed = p + dir_end;
  uint32_t packed_len = (uint32_t)(buf_len - dir_end);

  nipc_str_view_t name;
  uint64_t end;
  err = nipc_lookup_string_view(packed, packed_len, 0, 0,
                                hdr.consumer_name_length, &name, &end);
  if (err != NIPC_OK)
    return err;

  err = nipc_lookup_validate_ordered_dir(dir, hdr.item_count, packed_len,
                                         NIPC_OWNERSHIP_REQ_ITEM_HDR_SIZE,
                                         false, 0);
  if (err != NIPC_OK)
    return err;

  for (uint32_t i = 0; i < hdr.item_count; i++) {
    nipc_lookup_dir_entry_t entry;
    memcpy(&entry, dir + (size_t)i * NIPC_LOOKUP_DIR_ENTRY_SIZE, sizeof(entry));

    /* Packing is canonical: each item starts at the first aligned offset
     * after the previous field, and the padding is zero. */
    uint64_t start;
    if (nipc_lookup_align8_u64_over_limit(end, UINT32_MAX, &start) ||
        entry.offset != start ||
        !ownership_bytes_zero(packed + end, (size_t)(start - end)))
      return NIPC_ERR_BAD_LAYOUT;

    err = ownership_item_decode(packed + entry.offset, entry.length, NULL);
    if (err != NIPC_OK)
      return err;
    end = (uint64_t)entry.offset + entry.length;
  }
  if (end != packed_len)
    return NIPC_ERR_BAD_LAYOUT;

  out->consumer_id = hdr.consumer_id;
  out->consumer_name = name;
  out->item_count = hdr.item_count;
  out->_payload = p;
  out->_payload_len = buf_len;
  return NIPC_OK;
}

/* Locate request item index. The decoder validated the request; the checks
 * guard manually constructed views. */
static nipc_error_t ownership_req_item_bytes(const nipc_ownership_req_view_t *view,
                                             uint32_t index,
                                             const uint8_t **item_out,
                                             uint32_t *item_len_out) {
  if (!view || !view->_payload)
    return NIPC_ERR_BAD_LAYOUT;
  if (index >= view->item_count)
    return NIPC_ERR_OUT_OF_BOUNDS;

  size_t dir_end;
  nipc_error_t err =
      ownership_req_dir_end(view->item_count, view->_payload_len, &dir_end);
  if (err != NIPC_OK)
    return err;

  nipc_lookup_dir_entry_t entry;
  memcpy(&entry,
         view->_payload + NIPC_OWNERSHIP_REQ_HDR_SIZE +
             (size_t)index * NIPC_LOOKUP_DIR_ENTRY_SIZE,
         sizeof(entry));
  if ((uint64_t)entry.offset + entry.length > view->_payload_len - dir_end)
    return NIPC_ERR_OUT_OF_BOUNDS;

  *item_out = view->_payload + dir_end + entry.offset;
  *item_len_out = entry.length;
  return NIPC_OK;
}

nipc_error_t nipc_ownership_req_item(const nipc_ownership_req_view_t *view,
                                     uint32_t index,
                                     nipc_ownership_req_item_view_t *out) {
  if (!out)
    return NIPC_ERR_BAD_LAYOUT;

  const uint8_t *item;
  uint32_t item_len;
  nipc_error_t err = ownership_req_item_bytes(view, index, &item, &item_len);
  if (err != NIPC_OK)
    return err;
  return ownership_item_decode(item, item_len, out);
}

/* ------------------------------------------------------------------ */
/*  Response encode and decode                                         */
/* ------------------------------------------------------------------ */

nipc_error_t nipc_ownership_resp_size(uint32_t item_count, size_t *size_out) {
  if (!size_out)
    return NIPC_ERR_BAD_LAYOUT;
  uint64_t total = (uint64_t)NIPC_OWNERSHIP_RESP_HDR_SIZE +
                   (uint64_t)item_count * NIPC_OWNERSHIP_RESP_ITEM_SIZE;
  if (total > UINT32_MAX)
    return NIPC_ERR_OVERFLOW;
  *size_out = (size_t)total;
  return NIPC_OK;
}

static void ownership_resp_header_write(uint8_t *out, uint32_t item_count,
                                        uint64_t provider_instance,
                                        uint32_t lease_ms, uint32_t renew_ms) {
  nipc_ownership_resp_header_wire_t hdr = {
      .layout_version = 1,
      .flags = 0,
      .item_count = item_count,
      .provider_instance = provider_instance,
      .lease_ms = lease_ms,
      .renew_ms = renew_ms,
      .reserved0 = 0,
      .reserved1 = 0,
  };
  memcpy(out, &hdr, sizeof(hdr));
}

static void ownership_resp_item_write(uint8_t *resp, uint32_t index,
                                      uint16_t status) {
  nipc_ownership_resp_item_wire_t item = {
      .status = status,
      .reserved0 = 0,
      .reserved1 = 0,
  };
  memcpy(resp + NIPC_OWNERSHIP_RESP_HDR_SIZE +
             (size_t)index * NIPC_OWNERSHIP_RESP_ITEM_SIZE,
         &item, sizeof(item));
}

static uint16_t ownership_resp_item_status(const uint8_t *resp,
                                           uint32_t index) {
  nipc_ownership_resp_item_wire_t item;
  memcpy(&item,
         resp + NIPC_OWNERSHIP_RESP_HDR_SIZE +
             (size_t)index * NIPC_OWNERSHIP_RESP_ITEM_SIZE,
         sizeof(item));
  return item.status;
}

nipc_error_t nipc_ownership_resp_encode(const nipc_ownership_resp_t *resp,
                                        void *buf, size_t buf_len,
                                        size_t *encoded_len_out) {
  if (!resp)
    return NIPC_ERR_BAD_LAYOUT;
  if (!ownership_header_values_valid(resp->provider_instance, resp->lease_ms,
                                     resp->renew_ms))
    return NIPC_ERR_BAD_LAYOUT;
  if (resp->item_count > 0 && !resp->statuses)
    return NIPC_ERR_BAD_LAYOUT;
  for (uint32_t i = 0; i < resp->item_count; i++) {
    if (!ownership_status_valid(resp->statuses[i]))
      return NIPC_ERR_BAD_LAYOUT;
  }

  size_t total;
  nipc_error_t err = nipc_ownership_resp_size(resp->item_count, &total);
  if (err != NIPC_OK)
    return err;
  if (!buf || buf_len < total)
    return NIPC_ERR_OVERFLOW;

  uint8_t *p = (uint8_t *)buf;
  ownership_resp_header_write(p, resp->item_count, resp->provider_instance,
                              resp->lease_ms, resp->renew_ms);
  for (uint32_t i = 0; i < resp->item_count; i++)
    ownership_resp_item_write(p, i, resp->statuses[i]);

  if (encoded_len_out)
    *encoded_len_out = total;
  return NIPC_OK;
}

nipc_error_t nipc_ownership_resp_decode(const void *buf, size_t buf_len,
                                        nipc_ownership_resp_view_t *out) {
  if (!out)
    return NIPC_ERR_BAD_LAYOUT;
  if (!buf || buf_len < NIPC_OWNERSHIP_RESP_HDR_SIZE)
    return NIPC_ERR_TRUNCATED;

  const uint8_t *p = (const uint8_t *)buf;
  nipc_ownership_resp_header_wire_t hdr;
  memcpy(&hdr, p, sizeof(hdr));
  if (hdr.layout_version != 1 || hdr.flags != 0 || hdr.reserved0 != 0 ||
      hdr.reserved1 != 0)
    return NIPC_ERR_BAD_LAYOUT;
  if (!ownership_header_values_valid(hdr.provider_instance, hdr.lease_ms,
                                     hdr.renew_ms))
    return NIPC_ERR_BAD_LAYOUT;

  uint64_t total = (uint64_t)NIPC_OWNERSHIP_RESP_HDR_SIZE +
                   (uint64_t)hdr.item_count * NIPC_OWNERSHIP_RESP_ITEM_SIZE;
#if SIZE_MAX <= UINT32_MAX
  if (total > SIZE_MAX)
    return NIPC_ERR_BAD_ITEM_COUNT;
#endif
  if ((uint64_t)buf_len < total)
    return NIPC_ERR_TRUNCATED;
  if ((uint64_t)buf_len != total)
    return NIPC_ERR_BAD_LAYOUT;

  for (uint32_t i = 0; i < hdr.item_count; i++) {
    nipc_ownership_resp_item_wire_t item;
    memcpy(&item,
           p + NIPC_OWNERSHIP_RESP_HDR_SIZE +
               (size_t)i * NIPC_OWNERSHIP_RESP_ITEM_SIZE,
           sizeof(item));
    if (!ownership_status_valid(item.status) || item.reserved0 != 0 ||
        item.reserved1 != 0)
      return NIPC_ERR_BAD_LAYOUT;
  }

  out->provider_instance = hdr.provider_instance;
  out->lease_ms = hdr.lease_ms;
  out->renew_ms = hdr.renew_ms;
  out->item_count = hdr.item_count;
  out->_payload = p;
  out->_payload_len = buf_len;
  return NIPC_OK;
}

nipc_error_t nipc_ownership_resp_status(const nipc_ownership_resp_view_t *view,
                                        uint32_t index, uint16_t *status_out) {
  if (!view || !status_out || !view->_payload)
    return NIPC_ERR_BAD_LAYOUT;
  if (index >= view->item_count)
    return NIPC_ERR_OUT_OF_BOUNDS;
  uint64_t end = (uint64_t)NIPC_OWNERSHIP_RESP_HDR_SIZE +
                 ((uint64_t)index + 1u) * NIPC_OWNERSHIP_RESP_ITEM_SIZE;
  if (end > view->_payload_len)
    return NIPC_ERR_OUT_OF_BOUNDS;
  *status_out = ownership_resp_item_status(view->_payload, index);
  return NIPC_OK;
}

/* ------------------------------------------------------------------ */
/*  Response builder                                                   */
/* ------------------------------------------------------------------ */

nipc_error_t nipc_ownership_builder_init(nipc_ownership_builder_t *b,
                                         void *buf, size_t buf_len,
                                         uint32_t item_count) {
  if (!b)
    return NIPC_ERR_BAD_LAYOUT;
  memset(b, 0, sizeof(*b));

  size_t total;
  if (nipc_ownership_resp_size(item_count, &total) != NIPC_OK || !buf ||
      buf_len < total) {
    b->error = NIPC_ERR_OVERFLOW;
    return NIPC_ERR_OVERFLOW;
  }

  b->buf = (uint8_t *)buf;
  b->buf_len = total;
  b->item_count = item_count;
  for (uint32_t i = 0; i < item_count; i++)
    ownership_resp_item_write(b->buf, i, OWNERSHIP_STATUS_UNSET);
  return NIPC_OK;
}

void nipc_ownership_builder_set_header(nipc_ownership_builder_t *b,
                                       uint64_t provider_instance,
                                       uint32_t lease_ms, uint32_t renew_ms) {
  if (!b)
    return;
  b->provider_instance = provider_instance;
  b->lease_ms = lease_ms;
  b->renew_ms = renew_ms;
}

nipc_error_t nipc_ownership_builder_set_status(nipc_ownership_builder_t *b,
                                               uint32_t index,
                                               uint16_t status) {
  if (!b)
    return NIPC_ERR_BAD_LAYOUT;
  if (!b->buf || index >= b->item_count || !ownership_status_valid(status)) {
    if (b->error == NIPC_OK)
      b->error = NIPC_ERR_BAD_LAYOUT;
    return NIPC_ERR_BAD_LAYOUT;
  }
  ownership_resp_item_write(b->buf, index, status);
  return NIPC_OK;
}

nipc_error_t nipc_ownership_builder_finish(nipc_ownership_builder_t *b,
                                           size_t *encoded_len_out) {
  if (!b)
    return NIPC_ERR_BAD_LAYOUT;
  if (b->error != NIPC_OK)
    return b->error;
  if (!b->buf ||
      !ownership_header_values_valid(b->provider_instance, b->lease_ms,
                                     b->renew_ms))
    return NIPC_ERR_BAD_LAYOUT;
  for (uint32_t i = 0; i < b->item_count; i++) {
    if (ownership_resp_item_status(b->buf, i) == OWNERSHIP_STATUS_UNSET)
      return NIPC_ERR_BAD_LAYOUT;
  }

  ownership_resp_header_write(b->buf, b->item_count, b->provider_instance,
                              b->lease_ms, b->renew_ms);
  if (encoded_len_out)
    *encoded_len_out = b->buf_len;
  return NIPC_OK;
}

/* ------------------------------------------------------------------ */
/*  Typed dispatch                                                     */
/* ------------------------------------------------------------------ */

nipc_error_t nipc_dispatch_collection_ownership(
    const uint8_t *req, size_t req_len, uint8_t *resp, size_t resp_size,
    size_t *resp_len, nipc_collection_ownership_handler_fn handler,
    void *user) {
  if (!handler || !resp_len)
    return NIPC_ERR_HANDLER_FAILED;

  nipc_ownership_req_view_t request;
  nipc_error_t err = nipc_ownership_req_decode(req, req_len, &request);
  if (err != NIPC_OK)
    return err;

  nipc_ownership_builder_t builder;
  err = nipc_ownership_builder_init(&builder, resp, resp_size,
                                    request.item_count);
  if (err != NIPC_OK)
    return err;

  if (!handler(user, &request, &builder))
    return NIPC_ERR_HANDLER_FAILED;

  size_t n;
  if (nipc_ownership_builder_finish(&builder, &n) != NIPC_OK)
    return NIPC_ERR_HANDLER_FAILED;

  for (uint32_t i = 0; i < request.item_count; i++) {
    const uint8_t *item;
    uint32_t item_len;
    if (ownership_req_item_bytes(&request, i, &item, &item_len) != NIPC_OK)
      return NIPC_ERR_HANDLER_FAILED;
    nipc_ownership_req_item_wire_t wire;
    memcpy(&wire, item, sizeof(wire));
    if (!nipc_ownership_status_matches_intent(
            wire.intent, ownership_resp_item_status(builder.buf, i)))
      return NIPC_ERR_HANDLER_FAILED;
  }

  *resp_len = n;
  return NIPC_OK;
}
