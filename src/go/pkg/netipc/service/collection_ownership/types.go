// Package collection_ownership provides the public single-kind L2 surface
// for the collection-ownership service.
package collection_ownership

import (
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/service/internal/transportconfig"
	raw "github.com/netdata/plugin-ipc/src/go/pkg/netipc/service/raw"
)

type ClientState = raw.ClientState

const (
	StateDisconnected = raw.StateDisconnected
	StateConnecting   = raw.StateConnecting
	StateReady        = raw.StateReady
	StateNotFound     = raw.StateNotFound
	StateAuthFailed   = raw.StateAuthFailed
	StateIncompatible = raw.StateIncompatible
	StateBroken       = raw.StateBroken
)

type ClientStatus = raw.ClientStatus

type ClientConfig transportconfig.TypedConfig

type ServerConfig transportconfig.TypedConfig

// HandlerFunc is the typed callback used by the collection-ownership
// service. The request borrows the receive buffer and the builder writes
// into the response buffer; both are valid only during the call, so copy
// what you keep. The handler sets the response header and one status per
// request item.
type HandlerFunc = func(*protocol.OwnershipRequestView, *protocol.OwnershipBuilder) bool

type Handler struct {
	Handle HandlerFunc
}
