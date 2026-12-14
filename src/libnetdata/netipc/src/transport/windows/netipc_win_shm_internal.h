#ifndef NETIPC_WIN_SHM_INTERNAL_H
#define NETIPC_WIN_SHM_INTERNAL_H

#include "netipc/netipc_win_shm.h"

/* Check the next client response once. TIMEOUT means no published reply. */
nipc_win_shm_error_t nipc_win_shm_try_receive_response(
    nipc_win_shm_ctx_t *ctx, void *buf, size_t buf_size, size_t *msg_len_out);

#endif /* NETIPC_WIN_SHM_INTERNAL_H */
