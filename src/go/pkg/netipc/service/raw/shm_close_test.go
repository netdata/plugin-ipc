//go:build linux || (freebsd && (amd64 || 386)) || windows

package raw

import (
	"errors"
	"testing"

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
