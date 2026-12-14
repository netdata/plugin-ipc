//go:build unix

package raw

import (
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/transport/posix"
)

// NewCollectionOwnershipClient creates a raw client bound to the collection-ownership service kind.
func NewCollectionOwnershipClient(runDir, serviceName string, config posix.ClientConfig) *Client {
	return newClient(runDir, serviceName, config, protocol.MethodCollectionOwnership)
}
