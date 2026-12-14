/*
 * netipc_service_collection_ownership.c - Typed COLLECTION_OWNERSHIP client
 * and server, shared by the POSIX and Windows service stacks.
 */

#include "netipc_service_platform.h"

#include "netipc/netipc_protocol.h"

#include <string.h>

static nipc_error_t collection_ownership_dispatch(
    void *user, const nipc_header_t *request_hdr,
    const uint8_t *request_payload, size_t request_len, uint8_t *response_buf,
    size_t response_buf_size, size_t *response_len_out) {
  nipc_collection_ownership_service_handler_t *service_handler =
      (nipc_collection_ownership_service_handler_t *)user;
  if (!nipc_ownership_envelope_valid(request_hdr, request_len))
    return NIPC_ERR_BAD_LAYOUT;

  if (!service_handler->handle)
    return NIPC_ERR_HANDLER_FAILED;

  return nipc_dispatch_collection_ownership(
      request_payload, request_len, response_buf, response_buf_size,
      response_len_out, service_handler->handle, service_handler->user);
}

typedef struct {
  const nipc_ownership_req_t *request;
  size_t request_len;
  const void **response_payload_out;
  size_t *response_len_out;
  uint32_t timeout_ms;
} collection_ownership_call_state_t;

/* Every attempt encodes the request again: a reconnect between attempts may
 * reallocate the send buffer, and the SHM send moves the payload inside it
 * to make room for the message header. */
static nipc_error_t collection_ownership_call_attempt(nipc_client_ctx_t *ctx,
                                                      void *state) {
  collection_ownership_call_state_t *s =
      (collection_ownership_call_state_t *)state;

  if (!nipc_service_platform_ensure_client_send_buffer(ctx, s->request_len))
    return NIPC_ERR_OVERFLOW;

  size_t request_len;
  nipc_error_t err = nipc_ownership_req_encode(
      s->request, ctx->send_buf, ctx->send_buf_size, &request_len);
  if (err != NIPC_OK)
    return err;

  return nipc_service_platform_do_raw_call(
      ctx, NIPC_METHOD_COLLECTION_OWNERSHIP, ctx->send_buf, request_len,
      s->response_payload_out, s->response_len_out, s->timeout_ms);
}

static nipc_error_t collection_ownership_deadline_remaining(
    uint64_t deadline_ms, uint32_t *timeout_out) {
  uint64_t now = nipc_service_platform_monotonic_ms();
  if (now >= deadline_ms)
    return NIPC_ERR_TIMEOUT;

  uint64_t remaining = deadline_ms - now;
  *timeout_out = remaining > UINT32_MAX ? UINT32_MAX : (uint32_t)remaining;
  return NIPC_OK;
}

static nipc_error_t collection_ownership_remaining_timeout(
    nipc_client_ctx_t *ctx, uint64_t deadline_ms, uint32_t *timeout_out) {
  nipc_error_t err = nipc_service_common_client_abort_requested(ctx)
                         ? NIPC_ERR_ABORTED
                         : collection_ownership_deadline_remaining(deadline_ms, timeout_out);
  if (err != NIPC_OK && ctx->state == NIPC_CLIENT_READY) {
    nipc_service_platform_client_ops()->disconnect(ctx);
    ctx->state = NIPC_CLIENT_BROKEN;
    ctx->error_count++;
  }
  return err;
}

nipc_error_t nipc_collection_ownership_remaining_timeout_for_tests(
    nipc_client_ctx_t *ctx, uint64_t deadline_ms, uint32_t *timeout_out) {
  return collection_ownership_remaining_timeout(ctx, deadline_ms, timeout_out);
}

/* The response must answer request item N with a status that matches its
 * intent, for every item. */
static nipc_error_t
collection_ownership_check_response(const nipc_ownership_req_t *request,
                                    const nipc_ownership_resp_view_t *view) {
  if (view->item_count != request->item_count)
    return NIPC_ERR_BAD_ITEM_COUNT;

  for (uint32_t i = 0; i < request->item_count; i++) {
    uint16_t status;
    nipc_error_t err = nipc_ownership_resp_status(view, i, &status);
    if (err != NIPC_OK)
      return err;
    if (!nipc_ownership_status_matches_intent(request->items[i].intent,
                                              status))
      return NIPC_ERR_BAD_LAYOUT;
  }
  return NIPC_OK;
}

static nipc_error_t
collection_ownership_call(nipc_client_ctx_t *ctx,
                          const nipc_ownership_req_t *request,
                          nipc_ownership_resp_view_t *view_out,
                          uint64_t deadline_ms) {
  size_t request_len;
  nipc_error_t err = nipc_ownership_req_size(request, &request_len);
  if (err != NIPC_OK)
    return err;

  if (ctx->state != NIPC_CLIENT_READY) {
    ctx->error_count++;
    return NIPC_ERR_NOT_READY;
  }

  /* An oversized raw send grows the request capacity past the configured
   * limit and reconnects. One ownership request is never split, so a
   * request above the configured limit fails here, before anything is
   * sent, and the client stays connected. A pending abort ends the call
   * and the session here, as in every Level 2 call. */
  uint32_t timeout_ms;
  err = collection_ownership_remaining_timeout(ctx, deadline_ms, &timeout_ms);
  if (err != NIPC_OK)
    return err;
  err = nipc_service_platform_ensure_request_capacity(ctx, request_len,
                                                      timeout_ms);
  if (err != NIPC_OK)
    return err;

  err = collection_ownership_remaining_timeout(ctx, deadline_ms, &timeout_ms);
  if (err != NIPC_OK)
    return err;

  const void *payload = NULL;
  size_t payload_len = 0;
  collection_ownership_call_state_t state = {
      .request = request,
      .request_len = request_len,
      .response_payload_out = &payload,
      .response_len_out = &payload_len,
      .timeout_ms = timeout_ms,
  };
  err = nipc_service_platform_call_with_retry(
      ctx, collection_ownership_call_attempt, &state, timeout_ms);
  if (err != NIPC_OK)
    return err;

  err = nipc_ownership_resp_decode(payload, payload_len, view_out);
  if (err != NIPC_OK)
    return err;
  return collection_ownership_check_response(request, view_out);
}

nipc_error_t nipc_client_call_collection_ownership(
    nipc_client_ctx_t *ctx, const nipc_ownership_req_t *request,
    nipc_ownership_resp_view_t *view_out) {
  return nipc_client_call_collection_ownership_timeout(ctx, request, view_out,
                                                       0);
}

nipc_error_t nipc_client_call_collection_ownership_timeout(
    nipc_client_ctx_t *ctx, const nipc_ownership_req_t *request,
    nipc_ownership_resp_view_t *view_out, uint32_t timeout_ms) {
  if (!view_out)
    return NIPC_ERR_BAD_LAYOUT;

  uint32_t resolved_timeout =
      nipc_service_common_client_call_timeout_ms(ctx, timeout_ms);
  uint64_t deadline_ms =
      nipc_service_platform_monotonic_ms() + resolved_timeout;

  nipc_error_t err =
      collection_ownership_call(ctx, request, view_out, deadline_ms);
  if (err != NIPC_OK)
    memset(view_out, 0, sizeof(*view_out));
  return err;
}

nipc_error_t nipc_server_init_collection_ownership(
    nipc_managed_server_t *server, const char *run_dir,
    const char *service_name, const nipc_server_config_t *config,
    int worker_count,
    const nipc_collection_ownership_service_handler_t *service_handler) {
  if (!service_handler)
    return NIPC_ERR_BAD_LAYOUT;

  nipc_service_platform_server_config_t typed_cfg;
  nipc_service_platform_server_config_from_service(&typed_cfg, config);
  if (typed_cfg.max_request_payload_bytes == 0)
    typed_cfg.max_request_payload_bytes =
        nipc_service_common_request_payload_default();

  nipc_error_t err = nipc_service_platform_server_init_raw(
      server, run_dir, service_name, &typed_cfg, worker_count,
      NIPC_METHOD_COLLECTION_OWNERSHIP, collection_ownership_dispatch,
      &server->typed_handler.collection_ownership);
  if (err != NIPC_OK)
    return err;

  /* Let the raw server derive its growth ceiling from the original zero
   * before applying the C service's larger starting budget. */
  if (typed_cfg.max_response_payload_bytes == 0)
    server->learned_response_payload_bytes =
        nipc_service_common_response_payload_default();
  server->typed_handler.collection_ownership = *service_handler;
  return NIPC_OK;
}
