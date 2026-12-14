package protocol

import (
	"bytes"
	"errors"
	"reflect"
	"strconv"
	"testing"
)

// itemCountTooLargeErr is the decode error for item count 0xFFFFFFFF: the
// buffer is too short on 64-bit platforms, while the size arithmetic
// overflows first on 32-bit platforms.
var itemCountTooLargeErr = func() error {
	if strconv.IntSize >= 64 {
		return ErrTruncated
	}
	return ErrBadItemCount
}()

func ownershipTestRequest() *OwnershipRequest {
	return &OwnershipRequest{
		ConsumerID:   0x1122334455667788,
		ConsumerName: []byte("go.d"),
		Items: []OwnershipRequestItem{
			{
				Intent: OwnershipIntentRenew,
				Flags:  OwnershipFlagCollecting,
				NodeID: [16]byte{1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16},
				Group:  []byte("dc1"),
				Unit:   []byte("snmp:10.0.0.1"),
				Module: []byte("snmp"),
				Job:    []byte("core-switch"),
			},
			{
				Intent: OwnershipIntentRelease,
				Unit:   []byte("k8s:cluster-a"),
				Module: []byte("k8s_state"),
				Job:    []byte("local"),
			},
		},
	}
}

func encodeOwnershipTestRequest(t *testing.T, req *OwnershipRequest) []byte {
	t.Helper()
	size, err := OwnershipRequestSize(req)
	if err != nil {
		t.Fatalf("request size: %v", err)
	}
	buf := make([]byte, size)
	n, err := EncodeOwnershipRequest(req, buf)
	if err != nil {
		t.Fatalf("encode request: %v", err)
	}
	if n != size {
		t.Fatalf("encoded %d bytes, size said %d", n, size)
	}
	return buf
}

// ownershipRequestFromView copies a decoded request back into the owned
// encode input, with nil for empty strings.
func ownershipRequestFromView(t *testing.T, view *OwnershipRequestView) *OwnershipRequest {
	t.Helper()
	owned := func(v CStringView) []byte {
		if v.Len() == 0 {
			return nil
		}
		return bytes.Clone(v.Bytes())
	}
	req := &OwnershipRequest{ConsumerID: view.ConsumerID, ConsumerName: owned(view.ConsumerName)}
	for i := range view.ItemCount {
		item, err := view.Item(i)
		if err != nil {
			t.Fatalf("item %d: %v", i, err)
		}
		req.Items = append(req.Items, OwnershipRequestItem{
			Intent: item.Intent,
			Flags:  item.Flags,
			NodeID: item.NodeID,
			Group:  owned(item.Group),
			Unit:   owned(item.Unit),
			Module: owned(item.Module),
			Job:    owned(item.Job),
		})
	}
	return req
}

func TestOwnershipRequestRoundTrip(t *testing.T) {
	maxItem := OwnershipRequestItem{
		Group:  bytes.Repeat([]byte("g"), OwnershipGroupMax),
		Unit:   bytes.Repeat([]byte("u"), OwnershipUnitMax),
		Module: bytes.Repeat([]byte("m"), OwnershipModuleMax),
		Job:    bytes.Repeat([]byte("j"), OwnershipJobMax),
	}
	minItem := OwnershipRequestItem{Unit: []byte("u"), Module: []byte("m"), Job: []byte("j")}

	tests := map[string]*OwnershipRequest{
		"probe without items": {ConsumerID: 1, ConsumerName: []byte("x")},
		"renew and release":   ownershipTestRequest(),
		"maximum lengths": {
			ConsumerID:   ^uint64(0),
			ConsumerName: bytes.Repeat([]byte("n"), OwnershipConsumerNameMax),
			Items:        []OwnershipRequestItem{maxItem, maxItem},
		},
		"minimum lengths": {
			ConsumerID:   7,
			ConsumerName: []byte("c"),
			Items:        []OwnershipRequestItem{minItem, minItem, minItem},
		},
	}

	for name, req := range tests {
		t.Run(name, func(t *testing.T) {
			buf := encodeOwnershipTestRequest(t, req)
			view, err := DecodeOwnershipRequest(buf)
			if err != nil {
				t.Fatalf("decode: %v", err)
			}
			got := ownershipRequestFromView(t, view)
			if !reflect.DeepEqual(got, req) {
				t.Fatalf("round trip mismatch:\n got %+v\nwant %+v", got, req)
			}
			if _, err := view.Item(view.ItemCount); !errors.Is(err, ErrOutOfBounds) {
				t.Fatalf("item past the end: err = %v, want ErrOutOfBounds", err)
			}
		})
	}
}

func TestOwnershipRequestPacking(t *testing.T) {
	buf := encodeOwnershipTestRequest(t, ownershipTestRequest())
	packedStart := OwnershipReqHdrSize + 2*LookupDirEntrySize
	// "go.d\0" is 5 bytes, so the first item starts at the next 8-byte
	// boundary of the packed area.
	off0, len0 := ne.Uint32(buf[32:36]), ne.Uint32(buf[36:40])
	off1, len1 := ne.Uint32(buf[40:44]), ne.Uint32(buf[44:48])
	want0 := uint32(OwnershipReqItemHdrSize + len("dc1") + len("snmp:10.0.0.1") + len("snmp") + len("core-switch") + 4)
	if off0 != 8 || len0 != want0 {
		t.Fatalf("item 0 at %d len %d, want 8 len %d", off0, len0, want0)
	}
	if off1 != uint32(Align8(int(off0+len0))) {
		t.Fatalf("item 1 at %d, want %d", off1, Align8(int(off0+len0)))
	}
	if len(buf) != packedStart+int(off1+len1) {
		t.Fatalf("payload length %d, want %d", len(buf), packedStart+int(off1+len1))
	}
	for i := packedStart + 5; i < packedStart+8; i++ {
		if buf[i] != 0 {
			t.Fatalf("padding byte %d = %d, want 0", i, buf[i])
		}
	}
}

func TestOwnershipRequestEncodeRejects(t *testing.T) {
	tests := map[string]struct {
		mutate  func(*OwnershipRequest)
		bufSize int
		wantErr error
	}{
		"zero consumer id":          {mutate: func(r *OwnershipRequest) { r.ConsumerID = 0 }, wantErr: ErrBadLayout},
		"empty consumer name":       {mutate: func(r *OwnershipRequest) { r.ConsumerName = nil }, wantErr: ErrBadLayout},
		"consumer name too long":    {mutate: func(r *OwnershipRequest) { r.ConsumerName = bytes.Repeat([]byte("n"), OwnershipConsumerNameMax+1) }, wantErr: ErrBadLayout},
		"consumer name with NUL":    {mutate: func(r *OwnershipRequest) { r.ConsumerName = []byte("go\x00d") }, wantErr: ErrBadLayout},
		"group too long":            {mutate: func(r *OwnershipRequest) { r.Items[0].Group = bytes.Repeat([]byte("g"), OwnershipGroupMax+1) }, wantErr: ErrBadLayout},
		"empty unit":                {mutate: func(r *OwnershipRequest) { r.Items[0].Unit = nil }, wantErr: ErrBadLayout},
		"unit too long":             {mutate: func(r *OwnershipRequest) { r.Items[0].Unit = bytes.Repeat([]byte("u"), OwnershipUnitMax+1) }, wantErr: ErrBadLayout},
		"unit with NUL":             {mutate: func(r *OwnershipRequest) { r.Items[0].Unit = []byte("snmp:\x00") }, wantErr: ErrBadLayout},
		"empty module":              {mutate: func(r *OwnershipRequest) { r.Items[1].Module = nil }, wantErr: ErrBadLayout},
		"module too long":           {mutate: func(r *OwnershipRequest) { r.Items[1].Module = bytes.Repeat([]byte("m"), OwnershipModuleMax+1) }, wantErr: ErrBadLayout},
		"empty job":                 {mutate: func(r *OwnershipRequest) { r.Items[1].Job = nil }, wantErr: ErrBadLayout},
		"job too long":              {mutate: func(r *OwnershipRequest) { r.Items[1].Job = bytes.Repeat([]byte("j"), OwnershipJobMax+1) }, wantErr: ErrBadLayout},
		"unknown intent":            {mutate: func(r *OwnershipRequest) { r.Items[0].Intent = 2 }, wantErr: ErrBadLayout},
		"unknown flag":              {mutate: func(r *OwnershipRequest) { r.Items[0].Flags = 0x0002 }, wantErr: ErrBadLayout},
		"collecting on release":     {mutate: func(r *OwnershipRequest) { r.Items[1].Flags = OwnershipFlagCollecting }, wantErr: ErrBadLayout},
		"buffer one byte too small": {bufSize: -1, wantErr: ErrOverflow},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			req := ownershipTestRequest()
			if tc.mutate != nil {
				tc.mutate(req)
			}
			size := 4096
			if tc.bufSize < 0 {
				valid, err := OwnershipRequestSize(req)
				if err != nil {
					t.Fatalf("request size: %v", err)
				}
				size = valid + tc.bufSize
			}
			if _, err := EncodeOwnershipRequest(req, make([]byte, size)); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
		})
	}
}

// ownershipItemBase returns the payload offset of request item index.
func ownershipItemBase(buf []byte, itemCount, index int) int {
	dir := OwnershipReqHdrSize + index*LookupDirEntrySize
	return OwnershipReqHdrSize + itemCount*LookupDirEntrySize + int(ne.Uint32(buf[dir:dir+4]))
}

func TestOwnershipRequestDecodeRejects(t *testing.T) {
	item0 := func(buf []byte) int { return ownershipItemBase(buf, 2, 0) }
	item1 := func(buf []byte) int { return ownershipItemBase(buf, 2, 1) }

	tests := map[string]struct {
		mutate  func([]byte) []byte
		wantErr error
	}{
		"layout version":         {func(b []byte) []byte { ne.PutUint16(b[0:2], 2); return b }, ErrBadLayout},
		"header flags":           {func(b []byte) []byte { ne.PutUint16(b[2:4], 1); return b }, ErrBadLayout},
		"zero consumer id":       {func(b []byte) []byte { ne.PutUint64(b[8:16], 0); return b }, ErrBadLayout},
		"consumer name offset":   {func(b []byte) []byte { ne.PutUint32(b[16:20], 8); return b }, ErrBadLayout},
		"empty consumer name":    {func(b []byte) []byte { ne.PutUint32(b[20:24], 0); return b }, ErrBadLayout},
		"consumer name too long": {func(b []byte) []byte { ne.PutUint32(b[20:24], OwnershipConsumerNameMax+1); return b }, ErrBadLayout},
		"consumer name no NUL":   {func(b []byte) []byte { b[OwnershipReqHdrSize+16+4] = 'x'; return b }, ErrMissingNul},
		"header reserved0":       {func(b []byte) []byte { ne.PutUint32(b[24:28], 1); return b }, ErrBadLayout},
		"header reserved1":       {func(b []byte) []byte { ne.PutUint32(b[28:32], 1); return b }, ErrBadLayout},
		"item count too large":   {func(b []byte) []byte { ne.PutUint32(b[4:8], 0xffffffff); return b }, itemCountTooLargeErr},
		"misaligned item":        {func(b []byte) []byte { ne.PutUint32(b[32:36], 9); return b }, ErrBadAlignment},
		"item over the name": {func(b []byte) []byte {
			ne.PutUint32(b[32:36], 0)
			return b
		}, ErrBadLayout},
		"non-zero padding": {func(b []byte) []byte { b[OwnershipReqHdrSize+16+6] = 1; return b }, ErrBadLayout},
		"gap before an item": {func(b []byte) []byte {
			// Move item 1 one alignment step later and keep the payload
			// length consistent.
			off1, len1 := ne.Uint32(b[40:44]), ne.Uint32(b[44:48])
			start := OwnershipReqHdrSize + 16 + int(off1)
			item := bytes.Clone(b[start : start+int(len1)])
			b = append(b[:start], make([]byte, 8)...)
			b = append(b, item...)
			ne.PutUint32(b[40:44], off1+8)
			return b
		}, ErrBadLayout},
		"items out of order": {func(b []byte) []byte {
			off0, off1 := ne.Uint32(b[32:36]), ne.Uint32(b[40:44])
			len0, len1 := ne.Uint32(b[36:40]), ne.Uint32(b[44:48])
			ne.PutUint32(b[32:36], off1)
			ne.PutUint32(b[36:40], len1)
			ne.PutUint32(b[40:44], off0)
			ne.PutUint32(b[44:48], len0)
			return b
		}, ErrBadLayout},
		"item shorter than header": {func(b []byte) []byte { ne.PutUint32(b[36:40], OwnershipReqItemHdrSize-8); return b }, ErrBadLayout},
		"trailing bytes":           {func(b []byte) []byte { return append(b, make([]byte, 8)...) }, ErrBadLayout},
		"item layout version":      {func(b []byte) []byte { ne.PutUint16(b[item0(b):], 0); return b }, ErrBadLayout},
		"unknown intent":           {func(b []byte) []byte { ne.PutUint16(b[item0(b)+2:], 2); return b }, ErrBadLayout},
		"unknown flag":             {func(b []byte) []byte { ne.PutUint16(b[item0(b)+4:], 0x8001); return b }, ErrBadLayout},
		"collecting on release":    {func(b []byte) []byte { ne.PutUint16(b[item1(b)+4:], OwnershipFlagCollecting); return b }, ErrBadLayout},
		"item reserved":            {func(b []byte) []byte { ne.PutUint16(b[item0(b)+6:], 1); return b }, ErrBadLayout},
		"group offset":             {func(b []byte) []byte { ne.PutUint32(b[item0(b)+24:], 64); return b }, ErrBadLayout},
		"group too long":           {func(b []byte) []byte { ne.PutUint32(b[item0(b)+28:], OwnershipGroupMax+1); return b }, ErrBadLayout},
		"unit offset gap":          {func(b []byte) []byte { ne.PutUint32(b[item0(b)+32:], ne.Uint32(b[item0(b)+32:])+1); return b }, ErrBadLayout},
		"empty unit":               {func(b []byte) []byte { ne.PutUint32(b[item0(b)+36:], 0); return b }, ErrBadLayout},
		"empty module":             {func(b []byte) []byte { ne.PutUint32(b[item1(b)+44:], 0); return b }, ErrBadLayout},
		"empty job":                {func(b []byte) []byte { ne.PutUint32(b[item1(b)+52:], 0); return b }, ErrBadLayout},
		"unit interior NUL":        {func(b []byte) []byte { b[item0(b)+OwnershipReqItemHdrSize+len("dc1")+1+2] = 0; return b }, ErrBadLayout},
		"job missing NUL": {func(b []byte) []byte {
			base := item0(b)
			end := base + int(ne.Uint32(b[36:40]))
			b[end-1] = 'x'
			return b
		}, ErrMissingNul},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			buf := tc.mutate(encodeOwnershipTestRequest(t, ownershipTestRequest()))
			if _, err := DecodeOwnershipRequest(buf); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
		})
	}
}

func TestOwnershipRequestDecodeRejectsEveryTruncation(t *testing.T) {
	buf := encodeOwnershipTestRequest(t, ownershipTestRequest())
	for n := range len(buf) {
		if _, err := DecodeOwnershipRequest(buf[:n]); err == nil {
			t.Fatalf("decode of %d of %d bytes succeeded", n, len(buf))
		}
	}
}

func TestOwnershipResponseRoundTrip(t *testing.T) {
	tests := map[string]*OwnershipResponse{
		"probe answer": {ProviderInstance: 1, LeaseMs: 30000, RenewMs: 5000},
		"every status": {
			ProviderInstance: 0xfeedface,
			LeaseMs:          30000,
			RenewMs:          30000,
			Statuses: []uint16{
				OwnershipStatusOwned, OwnershipStatusStandby, OwnershipStatusPending,
				OwnershipStatusReleased, OwnershipStatusNoGroup, OwnershipStatusInvalidUnit,
			},
		},
	}

	for name, resp := range tests {
		t.Run(name, func(t *testing.T) {
			size, err := OwnershipResponseSize(len(resp.Statuses))
			if err != nil {
				t.Fatalf("response size: %v", err)
			}
			buf := make([]byte, size)
			n, err := EncodeOwnershipResponse(resp, buf)
			if err != nil || n != size {
				t.Fatalf("encode: n=%d err=%v, want n=%d", n, err, size)
			}
			view, err := DecodeOwnershipResponse(buf)
			if err != nil {
				t.Fatalf("decode: %v", err)
			}
			got := &OwnershipResponse{ProviderInstance: view.ProviderInstance, LeaseMs: view.LeaseMs, RenewMs: view.RenewMs}
			for i := range view.ItemCount {
				status, err := view.Status(i)
				if err != nil {
					t.Fatalf("status %d: %v", i, err)
				}
				got.Statuses = append(got.Statuses, status)
			}
			if !reflect.DeepEqual(got, resp) {
				t.Fatalf("round trip mismatch:\n got %+v\nwant %+v", got, resp)
			}
			if _, err := view.Status(view.ItemCount); !errors.Is(err, ErrOutOfBounds) {
				t.Fatalf("status past the end: err = %v, want ErrOutOfBounds", err)
			}
		})
	}
}

func TestOwnershipResponseEncodeRejects(t *testing.T) {
	tests := map[string]struct {
		resp    OwnershipResponse
		bufSize int
		wantErr error
	}{
		"zero provider instance": {resp: OwnershipResponse{LeaseMs: 2, RenewMs: 1}, bufSize: 64, wantErr: ErrBadLayout},
		"zero lease":             {resp: OwnershipResponse{ProviderInstance: 1, RenewMs: 1}, bufSize: 64, wantErr: ErrBadLayout},
		"zero renew":             {resp: OwnershipResponse{ProviderInstance: 1, LeaseMs: 1}, bufSize: 64, wantErr: ErrBadLayout},
		"renew after lease":      {resp: OwnershipResponse{ProviderInstance: 1, LeaseMs: 1, RenewMs: 2}, bufSize: 64, wantErr: ErrBadLayout},
		"unknown status":         {resp: OwnershipResponse{ProviderInstance: 1, LeaseMs: 2, RenewMs: 1, Statuses: []uint16{6}}, bufSize: 64, wantErr: ErrBadLayout},
		"buffer too small":       {resp: OwnershipResponse{ProviderInstance: 1, LeaseMs: 2, RenewMs: 1, Statuses: []uint16{0}}, bufSize: 39, wantErr: ErrOverflow},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			if _, err := EncodeOwnershipResponse(&tc.resp, make([]byte, tc.bufSize)); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
		})
	}
}

func encodeOwnershipTestResponse(t *testing.T) []byte {
	t.Helper()
	buf := make([]byte, 48)
	if _, err := EncodeOwnershipResponse(&OwnershipResponse{
		ProviderInstance: 9, LeaseMs: 30000, RenewMs: 5000,
		Statuses: []uint16{OwnershipStatusOwned, OwnershipStatusReleased},
	}, buf); err != nil {
		t.Fatalf("encode response: %v", err)
	}
	return buf
}

func TestOwnershipResponseDecodeRejectsEveryTruncation(t *testing.T) {
	buf := encodeOwnershipTestResponse(t)
	for n := range len(buf) {
		if _, err := DecodeOwnershipResponse(buf[:n]); !errors.Is(err, ErrTruncated) {
			t.Fatalf("prefix %d: got %v, want ErrTruncated", n, err)
		}
	}
}

func TestOwnershipResponseDecodeRejects(t *testing.T) {
	tests := map[string]struct {
		mutate  func([]byte) []byte
		wantErr error
	}{
		"truncated header":       {func(b []byte) []byte { return b[:OwnershipRespHdrSize-1] }, ErrTruncated},
		"truncated item":         {func(b []byte) []byte { return b[:len(b)-1] }, ErrTruncated},
		"trailing bytes":         {func(b []byte) []byte { return append(b, 0) }, ErrBadLayout},
		"layout version":         {func(b []byte) []byte { ne.PutUint16(b[0:2], 0); return b }, ErrBadLayout},
		"header flags":           {func(b []byte) []byte { ne.PutUint16(b[2:4], 1); return b }, ErrBadLayout},
		"item count too large":   {func(b []byte) []byte { ne.PutUint32(b[4:8], 0xffffffff); return b }, itemCountTooLargeErr},
		"zero provider instance": {func(b []byte) []byte { ne.PutUint64(b[8:16], 0); return b }, ErrBadLayout},
		"zero lease":             {func(b []byte) []byte { ne.PutUint32(b[16:20], 0); return b }, ErrBadLayout},
		"zero renew":             {func(b []byte) []byte { ne.PutUint32(b[20:24], 0); return b }, ErrBadLayout},
		"renew after lease":      {func(b []byte) []byte { ne.PutUint32(b[20:24], 30001); return b }, ErrBadLayout},
		"header reserved0":       {func(b []byte) []byte { ne.PutUint32(b[24:28], 1); return b }, ErrBadLayout},
		"header reserved1":       {func(b []byte) []byte { ne.PutUint32(b[28:32], 1); return b }, ErrBadLayout},
		"unknown status":         {func(b []byte) []byte { ne.PutUint16(b[32:34], 6); return b }, ErrBadLayout},
		"item reserved0":         {func(b []byte) []byte { ne.PutUint16(b[42:44], 1); return b }, ErrBadLayout},
		"item reserved1":         {func(b []byte) []byte { ne.PutUint32(b[44:48], 1); return b }, ErrBadLayout},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			buf := tc.mutate(encodeOwnershipTestResponse(t))
			if _, err := DecodeOwnershipResponse(buf); !errors.Is(err, tc.wantErr) {
				t.Fatalf("err = %v, want %v", err, tc.wantErr)
			}
		})
	}
}

func TestOwnershipBuilder(t *testing.T) {
	tests := map[string]struct {
		build   func(*OwnershipBuilder)
		wantErr error
	}{
		"complete": {build: func(b *OwnershipBuilder) {
			b.SetHeader(1, 30000, 5000)
			_ = b.SetStatus(0, OwnershipStatusOwned)
			_ = b.SetStatus(1, OwnershipStatusStandby)
		}},
		"unset status": {build: func(b *OwnershipBuilder) {
			b.SetHeader(1, 30000, 5000)
			_ = b.SetStatus(0, OwnershipStatusOwned)
		}, wantErr: ErrBadLayout},
		"unknown status": {build: func(b *OwnershipBuilder) {
			b.SetHeader(1, 30000, 5000)
			_ = b.SetStatus(0, OwnershipStatusOwned)
			_ = b.SetStatus(1, 0xfffe)
		}, wantErr: ErrBadLayout},
		"index out of range": {build: func(b *OwnershipBuilder) {
			b.SetHeader(1, 30000, 5000)
			_ = b.SetStatus(0, OwnershipStatusOwned)
			_ = b.SetStatus(1, OwnershipStatusOwned)
			_ = b.SetStatus(2, OwnershipStatusOwned)
		}, wantErr: ErrBadLayout},
		"header not set": {build: func(b *OwnershipBuilder) {
			_ = b.SetStatus(0, OwnershipStatusOwned)
			_ = b.SetStatus(1, OwnershipStatusOwned)
		}, wantErr: ErrBadLayout},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			buf := make([]byte, 64)
			b := NewOwnershipBuilder(buf, 2)
			tc.build(b)
			n, err := b.Finish()
			if !errors.Is(err, tc.wantErr) {
				t.Fatalf("finish err = %v, want %v", err, tc.wantErr)
			}
			if err != nil {
				return
			}
			view, err := DecodeOwnershipResponse(buf[:n])
			if err != nil {
				t.Fatalf("decode built response: %v", err)
			}
			if view.ItemCount != 2 || view.ProviderInstance != 1 || view.LeaseMs != 30000 || view.RenewMs != 5000 {
				t.Fatalf("built header = %+v", view)
			}
		})
	}
}

func TestOwnershipBuilderZeroValue(t *testing.T) {
	var b OwnershipBuilder
	b.SetHeader(1, 30000, 5000)
	if _, err := b.Finish(); !errors.Is(err, ErrBadLayout) {
		t.Fatalf("finish err = %v, want ErrBadLayout", err)
	}
}

func TestDispatchCollectionOwnership(t *testing.T) {
	answerAll := func(renew uint16) func(*OwnershipRequestView, *OwnershipBuilder) bool {
		return func(req *OwnershipRequestView, b *OwnershipBuilder) bool {
			b.SetHeader(42, 30000, 5000)
			for i := range req.ItemCount {
				item, err := req.Item(i)
				if err != nil {
					return false
				}
				status := renew
				if item.Intent == OwnershipIntentRelease {
					status = OwnershipStatusReleased
				}
				if b.SetStatus(i, status) != nil {
					return false
				}
			}
			return true
		}
	}

	tests := map[string]struct {
		request      []byte
		respSize     int
		handler      func(*OwnershipRequestView, *OwnershipBuilder) bool
		wantStatuses []uint16
		wantErr      error
	}{
		"valid answer": {
			handler:      answerAll(OwnershipStatusOwned),
			wantStatuses: []uint16{OwnershipStatusOwned, OwnershipStatusReleased},
		},
		"renew answered released": {
			handler: answerAll(OwnershipStatusReleased),
			wantErr: ErrHandlerFailed,
		},
		"release answered owned": {
			handler: func(req *OwnershipRequestView, b *OwnershipBuilder) bool {
				b.SetHeader(42, 30000, 5000)
				_ = b.SetStatus(0, OwnershipStatusOwned)
				_ = b.SetStatus(1, OwnershipStatusOwned)
				return true
			},
			wantErr: ErrHandlerFailed,
		},
		"status left unset": {
			handler: func(req *OwnershipRequestView, b *OwnershipBuilder) bool {
				b.SetHeader(42, 30000, 5000)
				_ = b.SetStatus(1, OwnershipStatusReleased)
				return true
			},
			wantErr: ErrHandlerFailed,
		},
		"handler failure": {
			handler: func(*OwnershipRequestView, *OwnershipBuilder) bool { return false },
			wantErr: ErrHandlerFailed,
		},
		"malformed request": {
			request: []byte{1, 0},
			handler: answerAll(OwnershipStatusOwned),
			wantErr: ErrTruncated,
		},
		"response buffer too small": {
			respSize: OwnershipRespHdrSize + OwnershipRespItemSize,
			handler:  answerAll(OwnershipStatusOwned),
			wantErr:  ErrOverflow,
		},
	}

	for name, tc := range tests {
		t.Run(name, func(t *testing.T) {
			req := tc.request
			if req == nil {
				req = encodeOwnershipTestRequest(t, ownershipTestRequest())
			}
			respSize := tc.respSize
			if respSize == 0 {
				respSize = 1024
			}
			resp := make([]byte, respSize)
			n, err := DispatchCollectionOwnership(req, resp, tc.handler)
			if !errors.Is(err, tc.wantErr) {
				t.Fatalf("dispatch err = %v, want %v", err, tc.wantErr)
			}
			if err != nil {
				return
			}
			view, err := DecodeOwnershipResponse(resp[:n])
			if err != nil {
				t.Fatalf("decode response: %v", err)
			}
			var got []uint16
			for i := range view.ItemCount {
				status, _ := view.Status(i)
				got = append(got, status)
			}
			if !reflect.DeepEqual(got, tc.wantStatuses) {
				t.Fatalf("statuses = %v, want %v", got, tc.wantStatuses)
			}
		})
	}
}

func TestOwnershipStatusMatchesIntent(t *testing.T) {
	if OwnershipStatusMatchesIntent(0xffff, OwnershipStatusOwned) ||
		OwnershipStatusMatchesIntent(OwnershipIntentRenew, 0xffff) {
		t.Fatal("unknown intent or status accepted")
	}
	for status := range OwnershipStatusInvalidUnit + 1 {
		if got, want := OwnershipStatusMatchesIntent(OwnershipIntentRelease, status), status == OwnershipStatusReleased; got != want {
			t.Fatalf("release answered %d: got %v, want %v", status, got, want)
		}
		if got, want := OwnershipStatusMatchesIntent(OwnershipIntentRenew, status), status != OwnershipStatusReleased; got != want {
			t.Fatalf("renew answered %d: got %v, want %v", status, got, want)
		}
	}
}
