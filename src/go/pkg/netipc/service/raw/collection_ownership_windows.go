//go:build windows

package raw

import (
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
	windows "github.com/netdata/plugin-ipc/src/go/pkg/netipc/transport/windows"
)

// NewCollectionOwnershipClient creates a raw client bound to the collection-ownership service kind.
func NewCollectionOwnershipClient(runDir, serviceName string, config windows.ClientConfig) *Client {
	return newClient(runDir, serviceName, config, protocol.MethodCollectionOwnership)
}
