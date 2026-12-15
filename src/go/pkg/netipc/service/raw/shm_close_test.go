//go:build linux || (freebsd && (amd64 || 386)) || windows

package raw

import (
	"errors"
	"testing"
	"time"

	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
)

// The server publishes a terminal reply and closes after an idle SHM
// slice but before the client checks its session socket or pipe.
func TestShmReplyBeforePeerClose(t *testing.T) {
	for _, tc := range []struct {
		name          string
		failure, want error
	}{
		{"limit", protocol.ErrOverflow, protocol.ErrOverflow},
		{"bad envelope", protocol.ErrBadLayout, protocol.ErrBadLayout},
		{"internal error", errHandlerFailed, protocol.ErrBadLayout},
	} {
		t.Run(tc.name, func(t *testing.T) {
			release := make(chan struct{})
			server, client := newShmClosePair(t, func(_, _ []byte) (int, error) {
				waitClosed(release, "client idle slice")
				return 0, tc.failure
			})
			if client.shm == nil {
				t.Fatal("expected an SHM session")
			}
			client.beforeShmProbe = func() {
				close(release)
				waitSessionExits(server, 1)
			}
			var req [protocol.IncrementPayloadSize]byte
			protocol.IncrementEncode(9, req[:])
			_, _, err := client.doRawCallWithTimeout(protocol.MethodIncrement, req[:], uint32(testWaitLimit.Milliseconds()))
			if !errors.Is(err, tc.want) {
				t.Fatalf("request after peer close: got %v, want %v", err, tc.want)
			}
			client.beforeShmProbe = nil
			// The final read consumes the reply exactly once.
			if _, _, err = client.transportReceive(); !errors.Is(err, protocol.ErrDisconnected) {
				t.Fatalf("next receive: got %v, want disconnected", err)
			}
		})
	}
}

// A valid reply sent during shutdown cannot revive an aborted or expired call.
func TestShmCloseRespectsCallControls(t *testing.T) {
	for _, tc := range []struct {
		name  string
		abort bool
		want  error
	}{
		{"abort", true, protocol.ErrAborted},
		{"deadline", false, protocol.ErrTimeout},
	} {
		t.Run(tc.name, func(t *testing.T) {
			entered, release := make(chan struct{}), make(chan struct{})
			server, client := newShmClosePair(t, func(_, resp []byte) (int, error) {
				close(entered)
				waitClosed(release, "client idle slice")
				return protocol.IncrementEncode(42, resp), nil
			})
			if client.shm == nil {
				t.Fatal("expected an SHM session")
			}
			hdr := protocol.Header{Kind: protocol.KindRequest, Code: protocol.MethodIncrement, ItemCount: 1, MessageID: 1}
			var req [protocol.IncrementPayloadSize]byte
			protocol.IncrementEncode(41, req[:])
			if err := client.transportSend(&hdr, req[:], 1000); err != nil {
				t.Fatal(err)
			}
			waitClosed(entered, "handler entry")
			timeoutMs := uint32(10)
			if tc.abort {
				timeoutMs = uint32(testWaitLimit.Milliseconds())
			}
			probed := false
			client.beforeShmProbe = func() {
				probed = true
				if tc.abort {
					client.Abort()
				} else {
					// A Windows wait slice can end on a coarser clock tick.
					// Expire the Go deadline before allowing the reply.
					<-time.After(time.Duration(timeoutMs) * time.Millisecond)
				}
				server.Stop()
				close(release)
				waitSessionExits(server, 1)
			}
			_, _, err := client.transportReceiveWithControl(timeoutMs, client.abortSignal())
			if !probed {
				t.Fatal("receive did not reach the idle probe")
			}
			if !errors.Is(err, tc.want) {
				t.Fatalf("got %v after close, want %v", err, tc.want)
			}
		})
	}
}
