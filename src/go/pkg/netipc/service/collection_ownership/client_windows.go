//go:build windows

package collection_ownership

import (
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/service/internal/transportconfig"
	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/transport/windows"
)

func clientConfigToTransport(config ClientConfig) windows.ClientConfig {
	return transportconfig.WindowsClient(transportconfig.TypedConfig(config))
}

func serverConfigToTransport(config ServerConfig) windows.ServerConfig {
	return transportconfig.WindowsServer(transportconfig.TypedConfig(config))
}
