package collection_ownership

import (
	"errors"
	"fmt"
	"os"
	"runtime"
	"testing"
	"time"

	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
	raw "github.com/netdata/plugin-ipc/src/go/pkg/netipc/service/raw"
)

const (
	testProviderInstance = 0xC0FFEE
	testLeaseMs          = 30000
	testRenewMs          = 5000
)

func ownershipTestConfig() ClientConfig {
	return ClientConfig{
		SupportedProfiles:       protocol.ProfileBaseline,
		MaxRequestPayloadBytes:  32 * 1024,
		MaxRequestBatchItems:    1,
		MaxResponsePayloadBytes: 1024,
		AuthToken:               0xA11CE,
	}
}

func ownershipServerConfig() ServerConfig {
	config := ServerConfig(ownershipTestConfig())
	config.MaxRequestPayloadBytes = 64 * 1024
	config.MaxResponsePayloadBytes = 0 // Start at the default and allow response growth.
	return config
}

// answerOwned answers every RENEW item OWNED and every RELEASE item
// RELEASED.
func answerOwned(req *protocol.OwnershipRequestView, builder *protocol.OwnershipBuilder) bool {
	builder.SetHeader(testProviderInstance, testLeaseMs, testRenewMs)
	for i := range req.ItemCount {
		item, err := req.Item(i)
		if err != nil {
			return false
		}
		status := protocol.OwnershipStatusOwned
		if item.Intent == protocol.OwnershipIntentRelease {
			status = protocol.OwnershipStatusReleased
		}
		if builder.SetStatus(i, status) != nil {
			return false
		}
	}
	return true
}

func ownershipRequest(items int) *protocol.OwnershipRequest {
	req := &protocol.OwnershipRequest{ConsumerID: 77, ConsumerName: []byte("go.d")}
	for i := range items {
		item := protocol.OwnershipRequestItem{
			Intent: protocol.OwnershipIntentRenew,
			Flags:  protocol.OwnershipFlagCollecting,
			Unit:   fmt.Appendf(nil, "snmp:device-%04d", i),
			Module: []byte("snmp"),
			Job:    fmt.Appendf(nil, "job-%04d", i),
		}
		if i%2 == 1 {
			item.Intent = protocol.OwnershipIntentRelease
			item.Flags = 0
		}
		req.Items = append(req.Items, item)
	}
	return req
}

func wantStatuses(req *protocol.OwnershipRequest) []uint16 {
	var out []uint16
	for _, item := range req.Items {
		if item.Intent == protocol.OwnershipIntentRelease {
			out = append(out, protocol.OwnershipStatusReleased)
		} else {
			out = append(out, protocol.OwnershipStatusOwned)
		}
	}
	return out
}

type startedServer struct {
	runDir  string
	service string
}

// startServer runs server until the test ends and waits until it listens.
func startServer(t *testing.T, newServer func(runDir, service string) *Server) startedServer {
	t.Helper()
	runDir := shortTempDir(t)
	service := fmt.Sprintf("go_ownership_%d", time.Now().UnixNano())
	server := newServer(runDir, service)
	done := make(chan error, 1)
	go func() { done <- server.Run() }()
	t.Cleanup(func() {
		server.Stop()
		if err := <-done; err != nil {
			t.Errorf("server run: %v", err)
		}
	})
	select {
	case <-server.Listening():
	case <-time.After(10 * time.Second):
		t.Fatal("server not listening after 10s")
	}
	return startedServer{runDir: runDir, service: service}
}

func connectClient(t *testing.T, srv startedServer) *Client {
	t.Helper()
	client := NewClient(srv.runDir, srv.service, ownershipTestConfig())
	t.Cleanup(client.Close)
	client.Refresh()
	if !client.Ready() {
		t.Fatalf("client not ready after one refresh; status=%+v", client.Status())
	}
	return client
}

func TestCollectionOwnershipCall(t *testing.T) {
	srv := startServer(t, func(runDir, service string) *Server {
		return NewServerWithWorkers(runDir, service, ownershipServerConfig(), Handler{Handle: answerOwned}, 2)
	})
	client := connectClient(t, srv)
	client.SetCallTimeout(5000)
	client.Abort()
	client.ClearAbort()
	if client.Status().State != StateReady {
		t.Fatalf("status = %+v, want ready", client.Status())
	}

	tests := map[string]*protocol.OwnershipRequest{
		"probe":             ownershipRequest(0),
		"renew and release": ownershipRequest(2),
		// 200 items answer with 1632 bytes, above the initial 1024-byte
		// response capacity.
		"response above initial capacity": ownershipRequest(200),
	}

	for name, req := range tests {
		t.Run(name, func(t *testing.T) {
			before := client.Status().ReconnectCount
			view, err := client.CallWithTimeout(req, 5000)
			if err != nil {
				t.Fatalf("call: %v", err)
			}
			if view.ProviderInstance != testProviderInstance || view.LeaseMs != testLeaseMs || view.RenewMs != testRenewMs {
				t.Fatalf("response header = %+v", view)
			}
			var got []uint16
			for i := range view.ItemCount {
				status, err := view.Status(i)
				if err != nil {
					t.Fatalf("status %d: %v", i, err)
				}
				got = append(got, status)
			}
			if len(req.Items) == 200 && client.Status().ReconnectCount != before+1 {
				t.Fatalf("expected one response resize, got %+v", client.Status())
			}
			want := wantStatuses(req)
			if fmt.Sprint(got) != fmt.Sprint(want) {
				t.Fatalf("statuses = %v, want %v", got, want)
			}
		})
	}
}

func TestCollectionOwnershipEighthOverflowRetry(t *testing.T) {
	const capacity = 2 << 20
	srv := startServer(t, func(runDir, service string) *Server {
		cfg := ownershipServerConfig()
		cfg.MaxRequestPayloadBytes = capacity
		return NewServer(runDir, service, cfg, Handler{Handle: answerOwned})
	})
	cfg := ownershipTestConfig()
	cfg.MaxRequestPayloadBytes = capacity
	client := NewClient(srv.runDir, srv.service, cfg)
	defer client.Close()
	client.Refresh()

	// 131104 bytes first fit after eight doublings from 1024 to 262144.
	req := ownershipRequest(16384)
	view, err := client.Call(req)
	if err != nil {
		t.Fatalf("eighth retry: %v, status %+v", err, client.Status())
	}
	if view.ItemCount != 16384 || client.Status().ReconnectCount != 8 {
		t.Fatalf("items %d, status %+v", view.ItemCount, client.Status())
	}
}

func TestCollectionOwnershipCallRejectsInvalidRequest(t *testing.T) {
	srv := startServer(t, func(runDir, service string) *Server {
		return NewServer(runDir, service, ownershipServerConfig(), Handler{Handle: answerOwned})
	})
	client := connectClient(t, srv)

	req := ownershipRequest(1)
	req.ConsumerID = 0
	if _, err := client.Call(req); !errors.Is(err, protocol.ErrBadLayout) {
		t.Fatalf("err = %v, want ErrBadLayout", err)
	}
	if !client.Ready() {
		t.Fatalf("client not ready after a rejected request; status=%+v", client.Status())
	}
}

func TestCollectionOwnershipCallRejectsOversizedRequest(t *testing.T) {
	srv := startServer(t, func(runDir, service string) *Server {
		return NewServer(runDir, service, ownershipServerConfig(), Handler{Handle: answerOwned})
	})
	client := connectClient(t, srv)

	req := ownershipRequest(400)
	if size, _ := protocol.OwnershipRequestSize(req); size <= int(ownershipTestConfig().MaxRequestPayloadBytes) {
		t.Fatalf("request of %d bytes fits the configured limit", size)
	}
	if _, err := client.Call(req); !errors.Is(err, protocol.ErrOverflow) {
		t.Fatalf("err = %v, want ErrOverflow", err)
	}
	if !client.Ready() {
		t.Fatalf("client not ready after an oversized request; status=%+v", client.Status())
	}
	if _, err := client.Call(ownershipRequest(2)); err != nil {
		t.Fatalf("call after an oversized request: %v", err)
	}
}

func TestCollectionOwnershipHandlerMistakesFailTheCall(t *testing.T) {
	tests := map[string]HandlerFunc{
		"handler failure": func(*protocol.OwnershipRequestView, *protocol.OwnershipBuilder) bool { return false },
		"renew answered released": func(req *protocol.OwnershipRequestView, b *protocol.OwnershipBuilder) bool {
			b.SetHeader(testProviderInstance, testLeaseMs, testRenewMs)
			for i := range req.ItemCount {
				_ = b.SetStatus(i, protocol.OwnershipStatusReleased)
			}
			return true
		},
		"status left unset": func(req *protocol.OwnershipRequestView, b *protocol.OwnershipBuilder) bool {
			b.SetHeader(testProviderInstance, testLeaseMs, testRenewMs)
			return true
		},
	}

	for name, handle := range tests {
		t.Run(name, func(t *testing.T) {
			srv := startServer(t, func(runDir, service string) *Server {
				return NewServer(runDir, service, ownershipServerConfig(), Handler{Handle: handle})
			})
			client := connectClient(t, srv)
			// The server answers INTERNAL_ERROR, which the client reports
			// as a layout error.
			if _, err := client.CallWithTimeout(ownershipRequest(2), 5000); !errors.Is(err, protocol.ErrBadLayout) {
				t.Fatalf("err = %v, want ErrBadLayout", err)
			}
		})
	}
}

// TestCollectionOwnershipClientRejectsProviderBugs serves well-formed
// responses that do not answer the request, below the typed server checks.
func TestCollectionOwnershipClientRejectsProviderBugs(t *testing.T) {
	tests := map[string]struct {
		statuses func(req *protocol.OwnershipRequestView) []uint16
		wantErr  error
	}{
		"item count differs": {
			statuses: func(req *protocol.OwnershipRequestView) []uint16 {
				return make([]uint16, req.ItemCount+1)
			},
			wantErr: protocol.ErrBadItemCount,
		},
		"release answered owned": {
			statuses: func(req *protocol.OwnershipRequestView) []uint16 {
				return make([]uint16, req.ItemCount)
			},
			wantErr: protocol.ErrBadLayout,
		},
		"renew answered released": {
			statuses: func(req *protocol.OwnershipRequestView) []uint16 {
				out := make([]uint16, req.ItemCount)
				for i := range out {
					out[i] = protocol.OwnershipStatusReleased
				}
				return out
			},
			wantErr: protocol.ErrBadLayout,
		},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			dispatch := func(request []byte, responseBuf []byte) (int, error) {
				req, err := protocol.DecodeOwnershipRequest(request)
				if err != nil {
					return 0, err
				}
				return protocol.EncodeOwnershipResponse(&protocol.OwnershipResponse{
					ProviderInstance: testProviderInstance,
					LeaseMs:          testLeaseMs,
					RenewMs:          testRenewMs,
					Statuses:         tc.statuses(req),
				}, responseBuf)
			}
			srv := startServer(t, func(runDir, service string) *Server {
				return &Server{inner: raw.NewServer(runDir, service, serverConfigToTransport(ownershipServerConfig()), protocol.MethodCollectionOwnership, dispatch)}
			})
			client := connectClient(t, srv)
			if _, err := client.CallWithTimeout(ownershipRequest(2), 5000); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
		})
	}
}

// shortTempDir is a per-test run directory. t.TempDir() follows $TMPDIR,
// which on macOS is long enough to push a socket path past the 104-byte
// sun_path limit.
func shortTempDir(t *testing.T) string {
	t.Helper()
	if runtime.GOOS == "windows" {
		return t.TempDir()
	}
	dir, err := os.MkdirTemp("/tmp", "nipc_go_")
	if err != nil {
		t.Fatalf("create temp dir: %v", err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(dir) })
	return dir
}
