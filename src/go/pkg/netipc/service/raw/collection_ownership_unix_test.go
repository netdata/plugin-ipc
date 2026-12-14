//go:build unix

package raw

import (
	"errors"
	"testing"

	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/transport/posix"
)

func testOwnershipHandler(req *protocol.OwnershipRequestView, builder *protocol.OwnershipBuilder) bool {
	builder.SetHeader(1, 30000, 5000)
	for i := range req.ItemCount {
		item, err := req.Item(i)
		if err != nil {
			return false
		}
		status := protocol.OwnershipStatusStandby
		if item.Intent == protocol.OwnershipIntentRelease {
			status = protocol.OwnershipStatusReleased
		}
		if builder.SetStatus(i, status) != nil {
			return false
		}
	}
	return true
}

func testOwnershipRequest() *protocol.OwnershipRequest {
	return &protocol.OwnershipRequest{
		ConsumerID:   5,
		ConsumerName: []byte("test"),
		Items: []protocol.OwnershipRequestItem{
			{Intent: protocol.OwnershipIntentRenew, Unit: []byte("k8s:a"), Module: []byte("k8s_state"), Job: []byte("j1")},
			{Intent: protocol.OwnershipIntentRelease, Unit: []byte("k8s:b"), Module: []byte("k8s_state"), Job: []byte("j2")},
		},
	}
}

func TestCollectionOwnershipCall(t *testing.T) {
	svc := "go_svc_ownership"
	ts := startLookupTestServer(svc, protocol.MethodCollectionOwnership, CollectionOwnershipDispatch(testOwnershipHandler))
	defer ts.stop()

	client := NewCollectionOwnershipClient(testRunDir, svc, testClientConfig())
	defer client.Close()
	client.Refresh()
	if !client.Ready() {
		t.Fatal("client not ready")
	}

	view, err := client.CallCollectionOwnership(testOwnershipRequest())
	if err != nil {
		t.Fatalf("call failed: %v", err)
	}
	var got []uint16
	for i := range view.ItemCount {
		status, err := view.Status(i)
		if err != nil {
			t.Fatalf("status %d: %v", i, err)
		}
		got = append(got, status)
	}
	if len(got) != 2 || got[0] != protocol.OwnershipStatusStandby || got[1] != protocol.OwnershipStatusReleased {
		t.Fatalf("statuses = %v", got)
	}
}

func TestCollectionOwnershipExpiredDeadline(t *testing.T) {
	svc := "go_svc_ownership_expired"
	ts := startLookupTestServer(svc, protocol.MethodCollectionOwnership, CollectionOwnershipDispatch(testOwnershipHandler))
	defer ts.stop()

	client := NewCollectionOwnershipClient(testRunDir, svc, testClientConfig())
	defer client.Close()
	client.Refresh()
	if !client.Ready() {
		t.Fatal("client not ready")
	}
	// The budget was spent preparing the request. Retrying must not reset it.
	err := client.callWithRetryUntil(-1, func() error {
		_, _, err := client.doRawCall(protocol.MethodCollectionOwnership, nil)
		return err
	})
	if !errors.Is(err, protocol.ErrTimeout) || client.state != StateBroken || client.reconnectCount != 0 {
		t.Fatalf("error %v, state %v, reconnects %d", err, client.state, client.reconnectCount)
	}
}

func TestCollectionOwnershipCallErrors(t *testing.T) {
	svc := "go_svc_ownership_errors"
	ts := startLookupTestServer(svc, protocol.MethodCollectionOwnership, CollectionOwnershipDispatch(testOwnershipHandler))
	defer ts.stop()

	tests := map[string]struct {
		client    func() *Client
		wantErr   error
		wantState ClientState
	}{
		"client of another method": {
			client: func() *Client {
				c := NewAppsLookupClient(testRunDir, svc, testClientConfig())
				c.Refresh()
				return c
			},
			wantErr:   protocol.ErrBadLayout,
			wantState: StateReady,
		},
		"client not connected": {
			client: func() *Client {
				return NewCollectionOwnershipClient(testRunDir, svc, testClientConfig())
			},
			wantErr:   protocol.ErrNotReady,
			wantState: StateDisconnected,
		},
		"abort requested": {
			client: func() *Client {
				c := NewCollectionOwnershipClient(testRunDir, svc, testClientConfig())
				c.Refresh()
				c.Abort()
				return c
			},
			// An abort ends the call and the session, as for every Level 2 call.
			wantErr:   protocol.ErrAborted,
			wantState: StateBroken,
		},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			client := tc.client()
			defer client.Close()
			if _, err := client.CallCollectionOwnership(testOwnershipRequest()); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
			if state := client.Status().State; state != tc.wantState {
				t.Fatalf("state = %v, want %v", state, tc.wantState)
			}
		})
	}
}

func TestCollectionOwnershipCallRejectsRequestsLocally(t *testing.T) {
	svc := "go_svc_ownership_local"
	ts := startLookupTestServer(svc, protocol.MethodCollectionOwnership, CollectionOwnershipDispatch(testOwnershipHandler))
	defer ts.stop()

	oversized := testOwnershipRequest()
	for len(oversized.Items) < 64 {
		oversized.Items = append(oversized.Items, oversized.Items[0])
	}
	invalid := testOwnershipRequest()
	invalid.ConsumerID = 0

	tests := map[string]struct {
		req     *protocol.OwnershipRequest
		wantErr error
	}{
		"invalid request":   {req: invalid, wantErr: protocol.ErrBadLayout},
		"oversized request": {req: oversized, wantErr: protocol.ErrOverflow},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			client := NewCollectionOwnershipClient(testRunDir, svc, testClientConfig())
			defer client.Close()
			client.Refresh()
			if _, err := client.CallCollectionOwnership(tc.req); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
			if !client.Ready() {
				t.Fatalf("client not ready after a local rejection; status=%+v", client.Status())
			}
			if len(client.requestBuf) != 0 {
				t.Fatalf("request scratch grew to %d bytes for a request rejected locally", len(client.requestBuf))
			}
		})
	}
}

// TestCollectionOwnershipCallRejectsProviderBugs serves well-formed
// responses that do not answer the request.
func TestCollectionOwnershipCallRejectsProviderBugs(t *testing.T) {
	tests := map[string]struct {
		statuses func(itemCount uint32) []uint16
		raw      []byte
		wantErr  error
	}{
		"item count differs": {
			statuses: func(n uint32) []uint16 { return make([]uint16, n+1) },
			wantErr:  protocol.ErrBadItemCount,
		},
		"release answered owned": {
			statuses: func(n uint32) []uint16 { return make([]uint16, n) },
			wantErr:  protocol.ErrBadLayout,
		},
		"renew answered released": {
			statuses: func(n uint32) []uint16 {
				out := make([]uint16, n)
				for i := range out {
					out[i] = protocol.OwnershipStatusReleased
				}
				return out
			},
			wantErr: protocol.ErrBadLayout,
		},
		"malformed response": {
			raw:     []byte{1, 0, 0, 0},
			wantErr: protocol.ErrTruncated,
		},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			svc := "go_svc_ownership_bug"
			dispatch := func(request []byte, responseBuf []byte) (int, error) {
				if tc.raw != nil {
					return copy(responseBuf, tc.raw), nil
				}
				req, err := protocol.DecodeOwnershipRequest(request)
				if err != nil {
					return 0, err
				}
				return protocol.EncodeOwnershipResponse(&protocol.OwnershipResponse{
					ProviderInstance: 1, LeaseMs: 30000, RenewMs: 5000, Statuses: tc.statuses(req.ItemCount),
				}, responseBuf)
			}
			ts := startLookupTestServer(svc, protocol.MethodCollectionOwnership, dispatch)
			defer ts.stop()

			client := NewCollectionOwnershipClient(testRunDir, svc, testClientConfig())
			defer client.Close()
			client.Refresh()
			if _, err := client.CallCollectionOwnership(testOwnershipRequest()); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
		})
	}
}

func TestCollectionOwnershipRejectsResponseEnvelope(t *testing.T) {
	for name, hdr := range map[string]protocol.Header{
		"batch":       {Flags: protocol.FlagBatch, ItemCount: 1},
		"wrong count": {ItemCount: 0},
	} {
		t.Run(name, func(t *testing.T) {
			svc := uniqueUnixService("go_own_env")
			srv := startRawPosixSessionServer(t, svc, testServerConfig(),
				func(session *posix.Session, request protocol.Header, payload []byte) error {
					var buf [128]byte
					n, err := protocol.DispatchCollectionOwnership(payload, buf[:], testOwnershipHandler)
					if err != nil {
						return err
					}
					hdr.Kind, hdr.Code, hdr.MessageID = protocol.KindResponse, request.Code, request.MessageID
					return session.Send(&hdr, buf[:n])
				})
			client := NewCollectionOwnershipClient(testRunDir, svc, testClientConfig())
			defer client.Close()
			refreshUnixClientReady(t, client)
			_, err := client.CallCollectionOwnership(testOwnershipRequest())
			srv.wait(t)
			if !errors.Is(err, protocol.ErrBadLayout) {
				t.Fatalf("response envelope: got %v, want ErrBadLayout", err)
			}
		})
	}
}

func TestCollectionOwnershipDispatch(t *testing.T) {
	if CollectionOwnershipDispatch(nil) != nil {
		t.Fatal("nil handler gave a dispatch function")
	}
	req := make([]byte, 512)
	n, err := protocol.EncodeOwnershipRequest(testOwnershipRequest(), req)
	if err != nil {
		t.Fatalf("encode request: %v", err)
	}

	tests := map[string]struct {
		request []byte
		handler CollectionOwnershipHandler
		wantErr error
	}{
		"answered":          {request: req[:n], handler: testOwnershipHandler},
		"handler failure":   {request: req[:n], handler: func(*protocol.OwnershipRequestView, *protocol.OwnershipBuilder) bool { return false }, wantErr: errHandlerFailed},
		"malformed request": {request: req[:8], handler: testOwnershipHandler, wantErr: protocol.ErrTruncated},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			resp := make([]byte, 128)
			_, err := CollectionOwnershipDispatch(tc.handler)(tc.request, resp)
			if !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
		})
	}
}
