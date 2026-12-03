#ifndef NETIPC_PROTOCOL_COLLECTION_OWNERSHIP_INTERNAL_H
#define NETIPC_PROTOCOL_COLLECTION_OWNERSHIP_INTERNAL_H

#include "netipc_protocol_lookup_common.h"

typedef struct {
    uint16_t layout_version;
    uint16_t flags;
    uint32_t item_count;
    uint64_t consumer_id;
    uint32_t consumer_name_offset;
    uint32_t consumer_name_length;
    uint32_t reserved0;
    uint32_t reserved1;
} nipc_ownership_req_header_wire_t;

typedef struct {
    uint16_t layout_version;
    uint16_t intent;
    uint16_t flags;
    uint16_t reserved0;
    uint8_t node_id[NIPC_OWNERSHIP_NODE_ID_SIZE];
    uint32_t group_offset;
    uint32_t group_length;
    uint32_t unit_offset;
    uint32_t unit_length;
    uint32_t module_offset;
    uint32_t module_length;
    uint32_t job_offset;
    uint32_t job_length;
} nipc_ownership_req_item_wire_t;

typedef struct {
    uint16_t layout_version;
    uint16_t flags;
    uint32_t item_count;
    uint64_t provider_instance;
    uint32_t lease_ms;
    uint32_t renew_ms;
    uint32_t reserved0;
    uint32_t reserved1;
} nipc_ownership_resp_header_wire_t;

typedef struct {
    uint16_t status;
    uint16_t reserved0;
    uint32_t reserved1;
} nipc_ownership_resp_item_wire_t;

#endif /* NETIPC_PROTOCOL_COLLECTION_OWNERSHIP_INTERNAL_H */
