// COLLECTION_OWNERSHIP codec (method 6). The wire layout and its
// validation rules are defined in docs/codec-collection-ownership.md.

package protocol

import "bytes"

const (
	OwnershipReqHdrSize     = 32
	OwnershipReqItemHdrSize = 56
	OwnershipRespHdrSize    = 32
	OwnershipRespItemSize   = 8
	OwnershipNodeIDSize     = 16

	OwnershipConsumerNameMax = 64
	OwnershipGroupMax        = 64
	OwnershipUnitMax         = 255
	OwnershipModuleMax       = 64
	OwnershipJobMax          = 255

	OwnershipIntentRenew   uint16 = 0
	OwnershipIntentRelease uint16 = 1

	OwnershipFlagCollecting uint16 = 0x0001

	OwnershipStatusOwned       uint16 = 0
	OwnershipStatusStandby     uint16 = 1
	OwnershipStatusPending     uint16 = 2
	OwnershipStatusReleased    uint16 = 3
	OwnershipStatusNoGroup     uint16 = 4
	OwnershipStatusInvalidUnit uint16 = 5

	// ownershipStatusUnset marks a response item the handler has not set.
	ownershipStatusUnset uint16 = 0xffff
)

// OwnershipRequestItem is one unit of an owned COLLECTION_OWNERSHIP request.
type OwnershipRequestItem struct {
	Intent uint16
	Flags  uint16
	NodeID [OwnershipNodeIDSize]byte
	Group  []byte
	Unit   []byte
	Module []byte
	Job    []byte
}

// OwnershipRequest is the owned encode input of a COLLECTION_OWNERSHIP
// request.
type OwnershipRequest struct {
	ConsumerID   uint64
	ConsumerName []byte
	Items        []OwnershipRequestItem
}

// OwnershipRequestView is a decoded, validated request. It borrows the
// request buffer. Copy what you keep before the buffer is reused or the
// service handler returns.
type OwnershipRequestView struct {
	ConsumerID   uint64
	ConsumerName CStringView
	ItemCount    uint32
	packedStart  int
	payload      []byte
}

// OwnershipRequestItemView is one decoded request item. Its strings borrow
// the request buffer. Copy them before that buffer is reused or the
// service handler returns.
type OwnershipRequestItemView struct {
	Intent uint16
	Flags  uint16
	NodeID [OwnershipNodeIDSize]byte
	Group  CStringView
	Unit   CStringView
	Module CStringView
	Job    CStringView
}

// OwnershipResponse is the owned encode input of a COLLECTION_OWNERSHIP
// response.
type OwnershipResponse struct {
	ProviderInstance uint64
	LeaseMs          uint32
	RenewMs          uint32
	Statuses         []uint16
}

// OwnershipResponseView is a decoded, validated response. It borrows the
// response buffer. Copy what you keep before the buffer is reused or
// the next call on the same client.
type OwnershipResponseView struct {
	ProviderInstance uint64
	LeaseMs          uint32
	RenewMs          uint32
	ItemCount        uint32
	payload          []byte
}

func validOwnershipIntent(intent, flags uint16) bool {
	switch intent {
	case OwnershipIntentRenew:
		return flags&^OwnershipFlagCollecting == 0
	case OwnershipIntentRelease:
		return flags == 0
	default:
		return false
	}
}

func validOwnershipStatus(status uint16) bool {
	return status <= OwnershipStatusInvalidUnit
}

// OwnershipStatusMatchesIntent reports whether status is a valid answer to
// a request item with intent: RELEASED for RELEASE, any other defined status for RENEW.
func OwnershipStatusMatchesIntent(intent, status uint16) bool {
	if intent == OwnershipIntentRelease {
		return status == OwnershipStatusReleased
	}
	return intent == OwnershipIntentRenew && validOwnershipStatus(status) && status != OwnershipStatusReleased
}

func validOwnershipHeaderValues(providerInstance uint64, leaseMs, renewMs uint32) bool {
	return providerInstance != 0 && leaseMs != 0 && renewMs != 0 && renewMs <= leaseMs
}

func ownershipStringLenValid(s []byte, minLen, maxLen int) bool {
	return len(s) >= minLen && len(s) <= maxLen && bytes.IndexByte(s, 0) < 0
}

func validateOwnershipItemInput(item *OwnershipRequestItem) error {
	if !validOwnershipIntent(item.Intent, item.Flags) {
		return ErrBadLayout
	}
	if !ownershipStringLenValid(item.Group, 0, OwnershipGroupMax) ||
		!ownershipStringLenValid(item.Unit, 1, OwnershipUnitMax) ||
		!ownershipStringLenValid(item.Module, 1, OwnershipModuleMax) ||
		!ownershipStringLenValid(item.Job, 1, OwnershipJobMax) {
		return ErrBadLayout
	}
	return nil
}

// ownershipItemSize is the encoded length of an item with the given string
// lengths. The limits keep it far below any overflow.
func ownershipItemSize(groupLen, unitLen, moduleLen, jobLen int) int {
	return OwnershipReqItemHdrSize + groupLen + unitLen + moduleLen + jobLen + 4
}

// OwnershipRequestSize validates req and returns its encoded length.
func OwnershipRequestSize(req *OwnershipRequest) (int, error) {
	if req.ConsumerID == 0 || !ownershipStringLenValid(req.ConsumerName, 1, OwnershipConsumerNameMax) {
		return 0, ErrBadLayout
	}
	if _, ok := checkedU32Int(len(req.Items)); !ok {
		return 0, ErrOverflow
	}
	dirSize, ok := checkedMulInt(len(req.Items), LookupDirEntrySize)
	if !ok {
		return 0, ErrOverflow
	}
	packedStart, ok := checkedAddInt(OwnershipReqHdrSize, dirSize)
	if !ok {
		return 0, ErrOverflow
	}
	next := len(req.ConsumerName) + 1
	for i := range req.Items {
		item := &req.Items[i]
		if err := validateOwnershipItemInput(item); err != nil {
			return 0, err
		}
		start, ok := checkedAlign8(next)
		if !ok {
			return 0, ErrOverflow
		}
		next, ok = checkedAddInt(start, ownershipItemSize(len(item.Group), len(item.Unit), len(item.Module), len(item.Job)))
		if !ok {
			return 0, ErrOverflow
		}
	}
	total, ok := checkedAddInt(packedStart, next)
	if !ok {
		return 0, ErrOverflow
	}
	if _, ok := checkedU32Int(total); !ok {
		return 0, ErrOverflow
	}
	return total, nil
}

// EncodeOwnershipRequest writes req into buf and returns the encoded length.
func EncodeOwnershipRequest(req *OwnershipRequest, buf []byte) (int, error) {
	total, err := OwnershipRequestSize(req)
	if err != nil {
		return 0, err
	}
	if total > len(buf) {
		return 0, ErrOverflow
	}
	out := buf[:total]
	clear(out)
	itemCount := uint32(len(req.Items)) // #nosec G115 -- bounded by OwnershipRequestSize.
	packedStart := OwnershipReqHdrSize + len(req.Items)*LookupDirEntrySize

	ne.PutUint16(out[0:2], 1)
	ne.PutUint32(out[4:8], itemCount)
	ne.PutUint64(out[8:16], req.ConsumerID)
	ne.PutUint32(out[20:24], uint32(len(req.ConsumerName))) // #nosec G115 -- bounded by OwnershipConsumerNameMax.
	copy(out[packedStart:], req.ConsumerName)

	next := len(req.ConsumerName) + 1
	for i := range req.Items {
		item := &req.Items[i]
		start := Align8(next)
		size := ownershipItemSize(len(item.Group), len(item.Unit), len(item.Module), len(item.Job))
		dir := OwnershipReqHdrSize + i*LookupDirEntrySize
		ne.PutUint32(out[dir:dir+4], uint32(start))  // #nosec G115 -- bounded by OwnershipRequestSize.
		ne.PutUint32(out[dir+4:dir+8], uint32(size)) // #nosec G115 -- bounded by OwnershipRequestSize.
		encodeOwnershipItem(item, out[packedStart+start:packedStart+start+size])
		next = start + size
	}
	return total, nil
}

func encodeOwnershipItem(item *OwnershipRequestItem, out []byte) {
	ne.PutUint16(out[0:2], 1)
	ne.PutUint16(out[2:4], item.Intent)
	ne.PutUint16(out[4:6], item.Flags)
	copy(out[8:24], item.NodeID[:])
	off := OwnershipReqItemHdrSize
	for i, s := range [4][]byte{item.Group, item.Unit, item.Module, item.Job} {
		field := 24 + i*8
		ne.PutUint32(out[field:field+4], uint32(off))      // #nosec G115 -- item strings are length-limited.
		ne.PutUint32(out[field+4:field+8], uint32(len(s))) // #nosec G115 -- item strings are length-limited.
		copy(out[off:], s)
		off += len(s) + 1
	}
}

// DecodeOwnershipRequest decodes and fully validates a request. The view
// borrows buf.
func DecodeOwnershipRequest(buf []byte) (*OwnershipRequestView, error) {
	view := &OwnershipRequestView{}
	if err := decodeOwnershipRequestInto(buf, view); err != nil {
		return nil, err
	}
	return view, nil
}

func decodeOwnershipRequestInto(buf []byte, view *OwnershipRequestView) error {
	if len(buf) < OwnershipReqHdrSize {
		return ErrTruncated
	}
	if ne.Uint16(buf[0:2]) != 1 || ne.Uint16(buf[2:4]) != 0 ||
		ne.Uint32(buf[24:28]) != 0 || ne.Uint32(buf[28:32]) != 0 {
		return ErrBadLayout
	}
	consumerID := ne.Uint64(buf[8:16])
	if consumerID == 0 || ne.Uint32(buf[16:20]) != 0 {
		return ErrBadLayout
	}
	nameLen32 := ne.Uint32(buf[20:24])
	if nameLen32 < 1 || nameLen32 > OwnershipConsumerNameMax {
		return ErrBadLayout
	}
	nameLen := int(nameLen32)
	itemCount := ne.Uint32(buf[4:8])
	packedStart, ok := checkedInt(uint64(OwnershipReqHdrSize) + uint64(itemCount)*uint64(LookupDirEntrySize))
	if !ok {
		return ErrBadItemCount
	}
	if packedStart > len(buf) {
		return ErrTruncated
	}
	packed := buf[packedStart:]
	var name CStringView
	nameEnd, err := lookupStringInto(packed, 0, 0, nameLen, &name)
	if err != nil {
		return err
	}
	if err := validateLookupDir(buf, OwnershipReqHdrSize, itemCount, len(packed), OwnershipReqItemHdrSize, -1); err != nil {
		return err
	}
	end := nameEnd
	for i := range itemCount {
		off, length, err := lookupDirEntry(buf, OwnershipReqHdrSize+int(i)*LookupDirEntrySize)
		if err != nil {
			return err
		}
		// Packing is canonical: each item starts at the first aligned
		// offset after the previous field, and the padding is zero.
		if off != Align8(end) || !allZero(packed[end:off]) {
			return ErrBadLayout
		}
		if err := decodeOwnershipItemInto(packed[off:off+length], nil); err != nil {
			return err
		}
		end = off + length
	}
	if end != len(packed) {
		return ErrBadLayout
	}
	*view = OwnershipRequestView{
		ConsumerID:   consumerID,
		ConsumerName: name,
		ItemCount:    itemCount,
		packedStart:  packedStart,
		payload:      buf,
	}
	return nil
}

func decodeOwnershipItemInto(item []byte, out *OwnershipRequestItemView) error {
	if len(item) < OwnershipReqItemHdrSize {
		return ErrTruncated
	}
	intent := ne.Uint16(item[2:4])
	flags := ne.Uint16(item[4:6])
	if ne.Uint16(item[0:2]) != 1 || ne.Uint16(item[6:8]) != 0 || !validOwnershipIntent(intent, flags) {
		return ErrBadLayout
	}
	limits := [4][2]uint32{
		{0, OwnershipGroupMax},
		{1, OwnershipUnitMax},
		{1, OwnershipModuleMax},
		{1, OwnershipJobMax},
	}
	var views [4]CStringView
	next := OwnershipReqItemHdrSize
	for i := range limits {
		field := 24 + i*8
		off := ne.Uint32(item[field : field+4])
		length := ne.Uint32(item[field+4 : field+8])
		if uint64(off) != uint64(next) {
			return ErrBadLayout
		}
		if length < limits[i][0] || length > limits[i][1] {
			return ErrBadLayout
		}
		end, err := lookupStringInto(item, OwnershipReqItemHdrSize, next, int(length), &views[i])
		if err != nil {
			return err
		}
		next = end
	}
	if next != len(item) {
		return ErrBadLayout
	}
	if out != nil {
		*out = OwnershipRequestItemView{
			Intent: intent,
			Flags:  flags,
			Group:  views[0],
			Unit:   views[1],
			Module: views[2],
			Job:    views[3],
		}
		copy(out.NodeID[:], item[8:24])
	}
	return nil
}

// Item returns request item index. The request was validated by the
// decoder, so an error means index is out of range.
func (v *OwnershipRequestView) Item(index uint32) (OwnershipRequestItemView, error) {
	var out OwnershipRequestItemView
	if index >= v.ItemCount {
		return out, ErrOutOfBounds
	}
	off, length, err := lookupDirEntry(v.payload, OwnershipReqHdrSize+int(index)*LookupDirEntrySize)
	if err != nil {
		return out, err
	}
	item, err := lookupPayloadSlice(v.payload, v.packedStart, off, length)
	if err != nil {
		return out, err
	}
	err = decodeOwnershipItemInto(item, &out)
	return out, err
}

// itemIntent returns the intent of a validated request item.
func (v *OwnershipRequestView) itemIntent(index uint32) uint16 {
	off, _, _ := lookupDirEntry(v.payload, OwnershipReqHdrSize+int(index)*LookupDirEntrySize)
	base := v.packedStart + off
	return ne.Uint16(v.payload[base+2 : base+4])
}

// OwnershipResponseSize returns the encoded length of a response with
// itemCount items.
func OwnershipResponseSize(itemCount int) (int, error) {
	if itemCount < 0 {
		return 0, ErrOverflow
	}
	items, ok := checkedMulInt(itemCount, OwnershipRespItemSize)
	if !ok {
		return 0, ErrOverflow
	}
	total, ok := checkedAddInt(OwnershipRespHdrSize, items)
	if !ok {
		return 0, ErrOverflow
	}
	if _, ok := checkedU32Int(total); !ok {
		return 0, ErrOverflow
	}
	return total, nil
}

// EncodeOwnershipResponse writes resp into buf and returns the encoded
// length.
func EncodeOwnershipResponse(resp *OwnershipResponse, buf []byte) (int, error) {
	if !validOwnershipHeaderValues(resp.ProviderInstance, resp.LeaseMs, resp.RenewMs) {
		return 0, ErrBadLayout
	}
	for _, status := range resp.Statuses {
		if !validOwnershipStatus(status) {
			return 0, ErrBadLayout
		}
	}
	total, err := OwnershipResponseSize(len(resp.Statuses))
	if err != nil {
		return 0, err
	}
	if total > len(buf) {
		return 0, ErrOverflow
	}
	out := buf[:total]
	clear(out)
	writeOwnershipResponseHeader(out, uint32(len(resp.Statuses)), resp.ProviderInstance, resp.LeaseMs, resp.RenewMs) // #nosec G115 -- bounded by OwnershipResponseSize.
	for i, status := range resp.Statuses {
		base := OwnershipRespHdrSize + i*OwnershipRespItemSize
		ne.PutUint16(out[base:base+2], status)
	}
	return total, nil
}

func writeOwnershipResponseHeader(out []byte, itemCount uint32, providerInstance uint64, leaseMs, renewMs uint32) {
	ne.PutUint16(out[0:2], 1)
	ne.PutUint16(out[2:4], 0)
	ne.PutUint32(out[4:8], itemCount)
	ne.PutUint64(out[8:16], providerInstance)
	ne.PutUint32(out[16:20], leaseMs)
	ne.PutUint32(out[20:24], renewMs)
	ne.PutUint32(out[24:28], 0)
	ne.PutUint32(out[28:32], 0)
}

// DecodeOwnershipResponse decodes and fully validates a response. The view
// borrows buf.
func DecodeOwnershipResponse(buf []byte) (*OwnershipResponseView, error) {
	if len(buf) < OwnershipRespHdrSize {
		return nil, ErrTruncated
	}
	if ne.Uint16(buf[0:2]) != 1 || ne.Uint16(buf[2:4]) != 0 ||
		ne.Uint32(buf[24:28]) != 0 || ne.Uint32(buf[28:32]) != 0 {
		return nil, ErrBadLayout
	}
	providerInstance := ne.Uint64(buf[8:16])
	leaseMs := ne.Uint32(buf[16:20])
	renewMs := ne.Uint32(buf[20:24])
	if !validOwnershipHeaderValues(providerInstance, leaseMs, renewMs) {
		return nil, ErrBadLayout
	}
	itemCount := ne.Uint32(buf[4:8])
	total, ok := checkedInt(uint64(OwnershipRespHdrSize) + uint64(itemCount)*uint64(OwnershipRespItemSize))
	if !ok {
		return nil, ErrBadItemCount
	}
	if len(buf) < total {
		return nil, ErrTruncated
	}
	if len(buf) != total {
		return nil, ErrBadLayout
	}
	for i := range int(itemCount) {
		base := OwnershipRespHdrSize + i*OwnershipRespItemSize
		if !validOwnershipStatus(ne.Uint16(buf[base:base+2])) ||
			ne.Uint16(buf[base+2:base+4]) != 0 || ne.Uint32(buf[base+4:base+8]) != 0 {
			return nil, ErrBadLayout
		}
	}
	return &OwnershipResponseView{
		ProviderInstance: providerInstance,
		LeaseMs:          leaseMs,
		RenewMs:          renewMs,
		ItemCount:        itemCount,
		payload:          buf,
	}, nil
}

// Status returns the status of response item index.
func (v *OwnershipResponseView) Status(index uint32) (uint16, error) {
	if index >= v.ItemCount {
		return 0, ErrOutOfBounds
	}
	base := OwnershipRespHdrSize + int(index)*OwnershipRespItemSize
	return ne.Uint16(v.payload[base : base+2]), nil
}

// OwnershipBuilder builds a COLLECTION_OWNERSHIP response with a fixed
// number of items in a caller-owned buffer. The handler sets the header
// values and one status per item.
type OwnershipBuilder struct {
	buf              []byte
	itemCount        uint32
	providerInstance uint64
	leaseMs          uint32
	renewMs          uint32
	err              error
}

// NewOwnershipBuilder prepares a builder for itemCount items. It panics if
// buf cannot hold them; size buf with OwnershipResponseSize.
func NewOwnershipBuilder(buf []byte, itemCount uint32) *OwnershipBuilder {
	b := &OwnershipBuilder{}
	if err := b.reset(buf, itemCount); err != nil {
		panic("OwnershipBuilder buffer too small")
	}
	return b
}

func (b *OwnershipBuilder) reset(buf []byte, itemCount uint32) error {
	total, err := OwnershipResponseSize(int(itemCount))
	if err != nil || len(buf) < total {
		return ErrOverflow
	}
	*b = OwnershipBuilder{buf: buf[:total], itemCount: itemCount}
	for i := range int(itemCount) {
		base := OwnershipRespHdrSize + i*OwnershipRespItemSize
		ne.PutUint16(b.buf[base:base+2], ownershipStatusUnset)
		ne.PutUint16(b.buf[base+2:base+4], 0)
		ne.PutUint32(b.buf[base+4:base+8], 0)
	}
	return nil
}

// ItemCount returns the number of response items.
func (b *OwnershipBuilder) ItemCount() uint32 {
	return b.itemCount
}

// SetHeader sets the provider instance and the lease timing of the response.
func (b *OwnershipBuilder) SetHeader(providerInstance uint64, leaseMs, renewMs uint32) {
	b.providerInstance = providerInstance
	b.leaseMs = leaseMs
	b.renewMs = renewMs
}

// SetStatus sets the status of response item index.
func (b *OwnershipBuilder) SetStatus(index uint32, status uint16) error {
	if index >= b.itemCount || !validOwnershipStatus(status) {
		b.err = ErrBadLayout
		return ErrBadLayout
	}
	base := OwnershipRespHdrSize + int(index)*OwnershipRespItemSize
	ne.PutUint16(b.buf[base:base+2], status)
	return nil
}

// Error returns the first error recorded by the builder.
func (b *OwnershipBuilder) Error() error {
	return b.err
}

// Finish validates the response and writes its header. It returns the
// encoded length.
func (b *OwnershipBuilder) Finish() (int, error) {
	if b.err != nil {
		return 0, b.err
	}
	if b.buf == nil {
		return 0, ErrBadLayout
	}
	if !validOwnershipHeaderValues(b.providerInstance, b.leaseMs, b.renewMs) {
		return 0, ErrBadLayout
	}
	for i := range int(b.itemCount) {
		base := OwnershipRespHdrSize + i*OwnershipRespItemSize
		if ne.Uint16(b.buf[base:base+2]) == ownershipStatusUnset {
			return 0, ErrBadLayout
		}
	}
	writeOwnershipResponseHeader(b.buf, b.itemCount, b.providerInstance, b.leaseMs, b.renewMs)
	return len(b.buf), nil
}

// DispatchCollectionOwnership decodes req, calls handler with the request
// view and a response builder, and validates the response. The view and the
// builder are valid only during the call. A malformed request returns its
// decode error; a handler that fails, or that leaves a status unset or
// answers an item against its intent, returns ErrHandlerFailed.
func DispatchCollectionOwnership(req []byte, resp []byte, handler func(*OwnershipRequestView, *OwnershipBuilder) bool) (int, error) {
	scratch, ok := ownershipScratchPool.Get().(*ownershipScratch)
	if !ok {
		scratch = new(ownershipScratch)
	}
	defer scratch.release()
	request := &scratch.view
	if err := decodeOwnershipRequestInto(req, request); err != nil {
		return 0, err
	}
	builder := &scratch.builder
	if err := builder.reset(resp, request.ItemCount); err != nil {
		return 0, err
	}
	if !handler(request, builder) {
		return 0, ErrHandlerFailed
	}
	n, err := builder.Finish()
	if err != nil {
		return 0, ErrHandlerFailed
	}
	for i := range request.ItemCount {
		base := OwnershipRespHdrSize + int(i)*OwnershipRespItemSize
		status := ne.Uint16(builder.buf[base : base+2])
		if !OwnershipStatusMatchesIntent(request.itemIntent(i), status) {
			return 0, ErrHandlerFailed
		}
	}
	return n, nil
}

func allZero(b []byte) bool {
	for _, c := range b {
		if c != 0 {
			return false
		}
	}
	return true
}
