package collection_ownership

import (
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/service/internal/transportconfig"
	raw "github.com/netdata/plugin-ipc/src/go/pkg/netipc/service/raw"
)

type Client struct {
	inner *raw.Client
}

func NewClient(runDir, serviceName string, config ClientConfig) *Client {
	inner := raw.NewCollectionOwnershipClient(runDir, serviceName, clientConfigToTransport(config))
	inner.SetCallTimeout(transportconfig.TypedConfig(config).CallTimeoutMs)
	return &Client{inner: inner}
}

func (c *Client) Refresh() bool { return c.inner.Refresh() }
func (c *Client) Ready() bool   { return c.inner.Ready() }
func (c *Client) Status() ClientStatus {
	return c.inner.Status()
}
func (c *Client) SetCallTimeout(timeoutMs uint32) { c.inner.SetCallTimeout(timeoutMs) }
func (c *Client) Abort()                          { c.inner.Abort() }
func (c *Client) ClearAbort()                     { c.inner.ClearAbort() }

// Call may resend the whole request on reconnect. Copy any data you need
// from the returned view before the next call on this client.
func (c *Client) Call(req *protocol.OwnershipRequest) (*protocol.OwnershipResponseView, error) {
	return c.CallWithTimeout(req, 0)
}
func (c *Client) CallWithTimeout(req *protocol.OwnershipRequest, timeoutMs uint32) (*protocol.OwnershipResponseView, error) {
	return c.inner.CallCollectionOwnershipWithTimeout(req, timeoutMs)
}
func (c *Client) Close() { c.inner.Close() }

type Server struct {
	inner *raw.Server
}

func NewServer(runDir, serviceName string, config ServerConfig, handler Handler) *Server {
	return &Server{inner: raw.NewServer(runDir, serviceName, serverConfigToTransport(config), protocol.MethodCollectionOwnership, raw.CollectionOwnershipDispatch(handler.Handle))}
}

func NewServerWithWorkers(runDir, serviceName string, config ServerConfig, handler Handler, workerCount int) *Server {
	return &Server{inner: raw.NewServerWithWorkers(runDir, serviceName, serverConfigToTransport(config), protocol.MethodCollectionOwnership, raw.CollectionOwnershipDispatch(handler.Handle), workerCount)}
}

func (s *Server) Run() error { return s.inner.Run() }
func (s *Server) Stop()      { s.inner.Stop() }

// Listening returns a channel closed once Run has bound the listener and
// clients can connect.
func (s *Server) Listening() <-chan struct{} { return s.inner.Listening() }
