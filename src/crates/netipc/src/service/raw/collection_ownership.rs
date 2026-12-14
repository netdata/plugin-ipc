use super::client::{ClientConfig, RawCallKind, RawClient};
use super::dispatch::{DispatchHandler, dispatch_error_from_protocol};
use crate::protocol::{
    self, METHOD_COLLECTION_OWNERSHIP, NipcError, OwnershipBuilder, OwnershipRequest,
    OwnershipRequestView, OwnershipResponseView,
};
use std::sync::Arc;

// Validate the outer envelope before splitting a batch or accepting a reply.
// An ownership request has its own directory inside one message.
pub(super) fn valid_envelope(header: &protocol::Header, size: usize) -> bool {
    header.code != METHOD_COLLECTION_OWNERSHIP
        || (header.flags == 0
            && header.item_count == 1
            && header.payload_len as usize == size
            && (header.kind != protocol::KIND_REQUEST
                || header.transport_status == protocol::STATUS_OK))
}

/// Serves a single COLLECTION_OWNERSHIP service kind. The request borrows the
/// receive buffer and the builder writes into the response buffer; both are
/// valid only during the call, so copy what you keep.
pub type CollectionOwnershipHandler =
    Arc<dyn for<'a> Fn(&OwnershipRequestView, &mut OwnershipBuilder<'a>) -> bool + Send + Sync>;

impl RawClient {
    /// Create a new client context bound to the collection-ownership service
    /// kind. Does NOT connect. Does NOT require the server to be running.
    pub fn new_collection_ownership(
        run_dir: &str,
        service_name: &str,
        config: ClientConfig,
    ) -> Self {
        Self::new_bound(run_dir, service_name, METHOD_COLLECTION_OWNERSHIP, config)
    }

    /// Blocking typed call: COLLECTION_OWNERSHIP method.
    ///
    /// The returned view is valid until the next typed call on this client.
    pub fn call_collection_ownership(
        &mut self,
        req: &OwnershipRequest<'_>,
    ) -> Result<OwnershipResponseView<'_>, NipcError> {
        self.call_collection_ownership_with_timeout(req, 0)
    }

    /// Blocking typed call with an explicit timeout in milliseconds.
    ///
    /// A zero timeout uses the client's context-level default. One call is
    /// one request: a request above the configured request payload limit
    /// fails with `Overflow` before anything is sent, and the client stays
    /// connected.
    pub fn call_collection_ownership_with_timeout(
        &mut self,
        req: &OwnershipRequest<'_>,
        timeout_ms: u32,
    ) -> Result<OwnershipResponseView<'_>, NipcError> {
        self.validate_method(METHOD_COLLECTION_OWNERSHIP)?;
        let deadline = self.call_deadline(timeout_ms)?;
        let req_size = protocol::ownership_request_size(req)?;
        self.ensure_ready_for_call()?;
        // One request is never split: a request above the configured limit
        // fails with `Overflow` before the client keeps a buffer for it.
        if req_size > self.max_request_payload_bytes() as usize {
            return Err(NipcError::Overflow);
        }
        let req_len = {
            let req_buf = self.request_scratch(req_size);
            protocol::encode_ownership_request(req, req_buf)?
        };

        // The session send does not check the negotiated request limit, so
        // the request must fit the session before it is sent.
        if !self.ensure_lookup_request_capacity(req_len, deadline)? {
            return Err(NipcError::Overflow);
        }
        let response = self.raw_call_with_retry_until(
            METHOD_COLLECTION_OWNERSHIP,
            req_len,
            RawCallKind::single(),
            deadline,
        )?;

        let view = OwnershipResponseView::decode(self.response_payload(response)?)?;
        if view.item_count as usize != req.items.len() {
            return Err(NipcError::BadItemCount);
        }
        for (i, item) in req.items.iter().enumerate() {
            let status = view.status(i as u32)?;
            if !protocol::ownership_status_matches_intent(item.intent, status) {
                return Err(NipcError::BadLayout);
            }
        }
        Ok(view)
    }
}

/// Adapts a typed collection-ownership handler to the raw dispatch shape.
pub fn collection_ownership_dispatch(handler: CollectionOwnershipHandler) -> DispatchHandler {
    Arc::new(move |request, response_buf| {
        protocol::dispatch_collection_ownership(request, response_buf, |request, builder| {
            handler(request, builder)
        })
        .map_err(dispatch_error_from_protocol)
    })
}
