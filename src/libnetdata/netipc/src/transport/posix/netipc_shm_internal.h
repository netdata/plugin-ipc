#ifndef NETIPC_SHM_INTERNAL_H
#define NETIPC_SHM_INTERNAL_H

#include "netipc/netipc_shm.h"

/* Check the next client response once. TIMEOUT means no published reply. */
nipc_shm_error_t nipc_shm_try_receive_response(
    nipc_shm_ctx_t *ctx, void *buf, size_t buf_size, size_t *msg_len_out);

#endif /* NETIPC_SHM_INTERNAL_H */
