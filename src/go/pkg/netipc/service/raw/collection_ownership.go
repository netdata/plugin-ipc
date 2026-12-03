package raw

import (
	"errors"

	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
)

// CollectionOwnershipHandler serves a single COLLECTION_OWNERSHIP service
// kind. The request borrows the receive buffer and the builder writes into
// the response buffer; both are valid only during the call, so copy what
// you keep.
type CollectionOwnershipHandler func(*protocol.OwnershipRequestView, *protocol.OwnershipBuilder) bool

// CallCollectionOwnership performs a blocking COLLECTION_OWNERSHIP call.
// The returned view borrows the receive buffer and is valid until the next
// typed call on this client.
func (c *Client) CallCollectionOwnership(req *protocol.OwnershipRequest) (*protocol.OwnershipResponseView, error) {
	return c.CallCollectionOwnershipWithTimeout(req, 0)
}

func (c *Client) CallCollectionOwnershipWithTimeout(req *protocol.OwnershipRequest, timeoutMs uint32) (*protocol.OwnershipResponseView, error) {
	if err := c.validateMethod(protocol.MethodCollectionOwnership); err != nil {
		return nil, err
	}
	reqSize, err := protocol.OwnershipRequestSize(req)
	if err != nil {
		return nil, err
	}
	if err := c.ensureReadyForLogicalLookup(); err != nil {
		return nil, err
	}
	// One request is never split: a request above the configured limit
	// fails with ErrOverflow before the client keeps a buffer for it.
	if !c.lookupRequestCapacityCanReconnect(reqSize) {
		return nil, protocol.ErrOverflow
	}
	reqBuf := ensureClientScratch(&c.requestBuf, reqSize)
	reqLen, err := protocol.EncodeOwnershipRequest(req, reqBuf)
	if err != nil {
		return nil, err
	}

	// The session send does not check the negotiated request limit, so the
	// request must fit the session before it is sent.
	deadline := c.newLookupDeadline(timeoutMs)
	if err := c.ensureLookupRequestCapacity(reqLen, deadline); err != nil {
		return nil, err
	}
	remainingTimeout, err := c.lookupRemainingTimeout(deadline)
	if err != nil {
		return nil, err
	}

	var payload []byte
	if err := c.callWithRetry(remainingTimeout, func() error {
		_, callPayload, rerr := c.doRawCallWithTimeout(protocol.MethodCollectionOwnership, reqBuf[:reqLen], remainingTimeout)
		if rerr != nil {
			return rerr
		}
		payload = callPayload
		return nil
	}); err != nil {
		return nil, err
	}

	view, err := protocol.DecodeOwnershipResponse(payload)
	if err != nil {
		return nil, err
	}
	if uint64(view.ItemCount) != uint64(len(req.Items)) {
		return nil, protocol.ErrBadItemCount
	}
	for i := range req.Items {
		status, err := view.Status(uint32(i)) // #nosec G115 -- bounded by the checked item count.
		if err != nil {
			return nil, err
		}
		if !protocol.OwnershipStatusMatchesIntent(req.Items[i].Intent, status) {
			return nil, protocol.ErrBadLayout
		}
	}
	return view, nil
}

// CollectionOwnershipDispatch adapts a typed collection-ownership handler to
// the raw dispatch shape.
func CollectionOwnershipDispatch(handle CollectionOwnershipHandler) DispatchHandler {
	if handle == nil {
		return nil
	}
	return func(request []byte, responseBuf []byte) (int, error) {
		n, err := protocol.DispatchCollectionOwnership(request, responseBuf, handle)
		if errors.Is(err, protocol.ErrHandlerFailed) {
			return 0, errHandlerFailed
		}
		return n, err
	}
}
