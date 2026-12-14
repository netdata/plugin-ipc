// Package ownershipfixture holds the COLLECTION_OWNERSHIP interop data. The
// C and Rust interop binaries use the same values, so encoded messages are
// byte-identical across languages.
package ownershipfixture

import (
	"bytes"
	"fmt"

	"github.com/netdata/plugin-ipc/src/go/pkg/netipc/protocol"
)

const (
	ConsumerID       uint64 = 0x0102030405060708
	ConsumerName            = "interop-consumer"
	ProviderInstance uint64 = 0x1122334455667788
	LeaseMs          uint32 = 30000
	RenewMs          uint32 = 5000
)

type row struct {
	item   protocol.OwnershipRequestItem
	status uint16
}

var rows = []row{
	{protocol.OwnershipRequestItem{Intent: protocol.OwnershipIntentRenew, Flags: protocol.OwnershipFlagCollecting,
		NodeID: [16]byte{1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16},
		Unit:   []byte("snmp:owned"), Module: []byte("snmp"), Job: []byte("job-owned")}, protocol.OwnershipStatusOwned},
	{protocol.OwnershipRequestItem{Intent: protocol.OwnershipIntentRenew,
		Group: []byte("dc1"), Unit: []byte("snmp:standby"), Module: []byte("snmp"), Job: []byte("job-standby")}, protocol.OwnershipStatusStandby},
	{protocol.OwnershipRequestItem{Intent: protocol.OwnershipIntentRenew,
		Group: []byte("dc1"), Unit: []byte("snmp:pending"), Module: []byte("snmp"), Job: []byte("job-pending")}, protocol.OwnershipStatusPending},
	{protocol.OwnershipRequestItem{Intent: protocol.OwnershipIntentRenew,
		Group: []byte("missing"), Unit: []byte("snmp:any"), Module: []byte("snmp"), Job: []byte("job-no-group")}, protocol.OwnershipStatusNoGroup},
	{protocol.OwnershipRequestItem{Intent: protocol.OwnershipIntentRenew, Flags: protocol.OwnershipFlagCollecting,
		Unit: []byte("bad"), Module: []byte("snmp"), Job: []byte("job-invalid")}, protocol.OwnershipStatusInvalidUnit},
	{protocol.OwnershipRequestItem{Intent: protocol.OwnershipIntentRelease,
		Unit: []byte("snmp:released"), Module: []byte("snmp"), Job: []byte("job-released")}, protocol.OwnershipStatusReleased},
}

// Request returns the six-item request.
func Request() *protocol.OwnershipRequest {
	req := Probe()
	for _, r := range rows {
		req.Items = append(req.Items, r.item)
	}
	return req
}

// Probe returns the request without items.
func Probe() *protocol.OwnershipRequest {
	return &protocol.OwnershipRequest{ConsumerID: ConsumerID, ConsumerName: []byte(ConsumerName)}
}

// Response returns the answer to Request, or to Probe when probe is true.
func Response(probe bool) *protocol.OwnershipResponse {
	resp := &protocol.OwnershipResponse{ProviderInstance: ProviderInstance, LeaseMs: LeaseMs, RenewMs: RenewMs}
	if !probe {
		resp.Statuses = Statuses()
	}
	return resp
}

// Statuses returns the expected status of every request item.
func Statuses() []uint16 {
	out := make([]uint16, len(rows))
	for i, r := range rows {
		out[i] = r.status
	}
	return out
}

// CheckRequest verifies that view is Request or Probe, field by field.
func CheckRequest(view *protocol.OwnershipRequestView) error {
	if view.ConsumerID != ConsumerID || view.ConsumerName.String() != ConsumerName {
		return fmt.Errorf("consumer = %#x %q", view.ConsumerID, view.ConsumerName.String())
	}
	if view.ItemCount != 0 && int(view.ItemCount) != len(rows) {
		return fmt.Errorf("item count = %d", view.ItemCount)
	}
	for i := range view.ItemCount {
		item, err := view.Item(i)
		if err != nil {
			return fmt.Errorf("item %d: %w", i, err)
		}
		want := rows[i].item
		if item.Intent != want.Intent || item.Flags != want.Flags || item.NodeID != want.NodeID ||
			!bytes.Equal(item.Group.Bytes(), want.Group) || !bytes.Equal(item.Unit.Bytes(), want.Unit) ||
			!bytes.Equal(item.Module.Bytes(), want.Module) || !bytes.Equal(item.Job.Bytes(), want.Job) {
			return fmt.Errorf("item %d differs", i)
		}
	}
	return nil
}

// CheckResponse verifies that view answers Request, or Probe when probe is
// true.
func CheckResponse(view *protocol.OwnershipResponseView, probe bool) error {
	if view.ProviderInstance != ProviderInstance || view.LeaseMs != LeaseMs || view.RenewMs != RenewMs {
		return fmt.Errorf("header = %#x %d %d", view.ProviderInstance, view.LeaseMs, view.RenewMs)
	}
	want := Response(probe).Statuses
	if int(view.ItemCount) != len(want) {
		return fmt.Errorf("item count = %d, want %d", view.ItemCount, len(want))
	}
	for i, status := range want {
		got, err := view.Status(uint32(i)) // #nosec G115 -- fixture has six items.
		if err != nil || got != status {
			return fmt.Errorf("status %d = %d (err %v), want %d", i, got, err, status)
		}
	}
	return nil
}

// Handle is the typed server handler: it answers Request and Probe and
// fails any other request.
func Handle(view *protocol.OwnershipRequestView, builder *protocol.OwnershipBuilder) bool {
	if CheckRequest(view) != nil {
		return false
	}
	builder.SetHeader(ProviderInstance, LeaseMs, RenewMs)
	for i := range view.ItemCount {
		if builder.SetStatus(i, rows[i].status) != nil {
			return false
		}
	}
	return true
}
