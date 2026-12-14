/*
 * interop_ownership.h - COLLECTION_OWNERSHIP interop data shared by the C
 * codec and service fixtures. The Rust and Go fixtures use the same values,
 * so encoded messages are byte-identical across languages.
 */

#ifndef NETIPC_TEST_INTEROP_OWNERSHIP_H
#define NETIPC_TEST_INTEROP_OWNERSHIP_H

#include "netipc/netipc_protocol.h"

#include <stdbool.h>
#include <string.h>

#define OWNERSHIP_CONSUMER_ID 0x0102030405060708ull
#define OWNERSHIP_CONSUMER_NAME "interop-consumer"
#define OWNERSHIP_PROVIDER_INSTANCE 0x1122334455667788ull
#define OWNERSHIP_LEASE_MS 30000u
#define OWNERSHIP_RENEW_MS 5000u
#define OWNERSHIP_ITEMS 6u

#define OWNERSHIP_SV(s) { (s), (uint32_t)(sizeof(s) - 1u) }

static const nipc_ownership_req_item_t ownership_fixture_items[OWNERSHIP_ITEMS] = {
    { NIPC_OWNERSHIP_INTENT_RENEW, NIPC_OWNERSHIP_FLAG_COLLECTING,
      { 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
        0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10 },
      OWNERSHIP_SV(""), OWNERSHIP_SV("snmp:owned"), OWNERSHIP_SV("snmp"),
      OWNERSHIP_SV("job-owned") },
    { NIPC_OWNERSHIP_INTENT_RENEW, 0, { 0 },
      OWNERSHIP_SV("dc1"), OWNERSHIP_SV("snmp:standby"), OWNERSHIP_SV("snmp"),
      OWNERSHIP_SV("job-standby") },
    { NIPC_OWNERSHIP_INTENT_RENEW, 0, { 0 },
      OWNERSHIP_SV("dc1"), OWNERSHIP_SV("snmp:pending"), OWNERSHIP_SV("snmp"),
      OWNERSHIP_SV("job-pending") },
    { NIPC_OWNERSHIP_INTENT_RENEW, 0, { 0 },
      OWNERSHIP_SV("missing"), OWNERSHIP_SV("snmp:any"), OWNERSHIP_SV("snmp"),
      OWNERSHIP_SV("job-no-group") },
    { NIPC_OWNERSHIP_INTENT_RENEW, NIPC_OWNERSHIP_FLAG_COLLECTING, { 0 },
      OWNERSHIP_SV(""), OWNERSHIP_SV("bad"), OWNERSHIP_SV("snmp"),
      OWNERSHIP_SV("job-invalid") },
    { NIPC_OWNERSHIP_INTENT_RELEASE, 0, { 0 },
      OWNERSHIP_SV(""), OWNERSHIP_SV("snmp:released"), OWNERSHIP_SV("snmp"),
      OWNERSHIP_SV("job-released") },
};

static const uint16_t ownership_fixture_statuses[OWNERSHIP_ITEMS] = {
    NIPC_OWNERSHIP_STATUS_OWNED,    NIPC_OWNERSHIP_STATUS_STANDBY,
    NIPC_OWNERSHIP_STATUS_PENDING,  NIPC_OWNERSHIP_STATUS_NO_GROUP,
    NIPC_OWNERSHIP_STATUS_INVALID_UNIT, NIPC_OWNERSHIP_STATUS_RELEASED,
};

/* The six-item request, or the probe without items. */
static inline nipc_ownership_req_t ownership_fixture_request(bool probe) {
    nipc_ownership_req_t req = {
        .consumer_id = OWNERSHIP_CONSUMER_ID,
        .consumer_name = OWNERSHIP_SV(OWNERSHIP_CONSUMER_NAME),
        .items = probe ? NULL : ownership_fixture_items,
        .item_count = probe ? 0u : OWNERSHIP_ITEMS,
    };
    return req;
}

/* The answer to the six-item request, or to the probe. */
static inline nipc_ownership_resp_t ownership_fixture_response(bool probe) {
    nipc_ownership_resp_t resp = {
        .provider_instance = OWNERSHIP_PROVIDER_INSTANCE,
        .lease_ms = OWNERSHIP_LEASE_MS,
        .renew_ms = OWNERSHIP_RENEW_MS,
        .statuses = probe ? NULL : ownership_fixture_statuses,
        .item_count = probe ? 0u : OWNERSHIP_ITEMS,
    };
    return resp;
}

static inline bool ownership_fixture_sv_eq(nipc_str_view_t got,
                                           nipc_str_view_t want) {
    if (got.len != want.len || !got.ptr || got.ptr[got.len] != '\0')
        return false;
    return got.len == 0 || memcmp(got.ptr, want.ptr, want.len) == 0;
}

/* True if view is the six-item request or the probe, field by field. */
static inline bool
ownership_fixture_check_request(const nipc_ownership_req_view_t *view) {
    nipc_str_view_t name = OWNERSHIP_SV(OWNERSHIP_CONSUMER_NAME);
    if (view->consumer_id != OWNERSHIP_CONSUMER_ID ||
        !ownership_fixture_sv_eq(view->consumer_name, name))
        return false;
    if (view->item_count != 0 && view->item_count != OWNERSHIP_ITEMS)
        return false;
    for (uint32_t i = 0; i < view->item_count; i++) {
        const nipc_ownership_req_item_t *want = &ownership_fixture_items[i];
        nipc_ownership_req_item_view_t item;
        if (nipc_ownership_req_item(view, i, &item) != NIPC_OK ||
            item.intent != want->intent || item.flags != want->flags ||
            memcmp(item.node_id, want->node_id, sizeof(item.node_id)) != 0 ||
            !ownership_fixture_sv_eq(item.group, want->group) ||
            !ownership_fixture_sv_eq(item.unit, want->unit) ||
            !ownership_fixture_sv_eq(item.module, want->module) ||
            !ownership_fixture_sv_eq(item.job, want->job))
            return false;
    }
    return true;
}

/* True if view answers the six-item request, or the probe. */
static inline bool
ownership_fixture_check_response(const nipc_ownership_resp_view_t *view,
                                 bool probe) {
    uint32_t want_count = probe ? 0u : OWNERSHIP_ITEMS;
    if (view->provider_instance != OWNERSHIP_PROVIDER_INSTANCE ||
        view->lease_ms != OWNERSHIP_LEASE_MS ||
        view->renew_ms != OWNERSHIP_RENEW_MS ||
        view->item_count != want_count)
        return false;
    for (uint32_t i = 0; i < want_count; i++) {
        uint16_t status;
        if (nipc_ownership_resp_status(view, i, &status) != NIPC_OK ||
            status != ownership_fixture_statuses[i])
            return false;
    }
    return true;
}

/* Typed server handler: answers the six-item request and the probe, and
 * fails any other request. */
static inline bool ownership_fixture_handle(void *user,
                                            const nipc_ownership_req_view_t *request,
                                            nipc_ownership_builder_t *builder) {
    (void)user;
    if (!ownership_fixture_check_request(request))
        return false;
    nipc_ownership_builder_set_header(builder, OWNERSHIP_PROVIDER_INSTANCE,
                                      OWNERSHIP_LEASE_MS, OWNERSHIP_RENEW_MS);
    for (uint32_t i = 0; i < request->item_count; i++) {
        if (nipc_ownership_builder_set_status(builder, i,
                                              ownership_fixture_statuses[i]) !=
            NIPC_OK)
            return false;
    }
    return true;
}

#endif /* NETIPC_TEST_INTEROP_OWNERSHIP_H */
