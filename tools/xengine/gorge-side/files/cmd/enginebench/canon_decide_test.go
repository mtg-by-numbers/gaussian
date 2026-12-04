// Tests for the canonical forms of gorge's "division" and "unless"/"ordinary"
// chooses: a hand-built decision stands in for the engine's ask, so no card
// corpus or live game is needed.
package main

import (
	"testing"

	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/state"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

// highestPolicy picks the last sorted canonical option, so a division can give
// all of its damage to the first recipient in a test.
type highestPolicy struct{}

func (highestPolicy) Reset(uint64, uint8) {}

func (highestPolicy) Pick(options []uint64, kind uint8, purpose uint64, cx *xcanon.CanonCtx) uint16 {
	if len(options) == 0 {
		return 0
	}
	return uint16(len(options) - 1)
}

// TestChooseDivisionPosesRecipients feeds a hand-built 3-damage/two-recipient
// division (gorge's four options) and checks the canonical sequence: one
// NUMBER decision over 0..3 for the first recipient, the last recipient elided
// with the rest, and the native answer naming the split 3/0.
func TestChooseDivisionPosesRecipients(t *testing.T) {
	c, buf := newTestCanonGame(0)
	c.pol[0] = highestPolicy{}
	d := &decision.Decision{
		Player: 0, Kind: decision.KChoose, Min: 1, Max: 1,
		Options: []decision.Option{
			{Index: 0, Kind: "division", Obj: state.ObjID(1), Amount: 0},
			{Index: 1, Kind: "division", Obj: state.ObjID(1), Amount: 1},
			{Index: 2, Kind: "division", Obj: state.ObjID(1), Amount: 2},
			{Index: 3, Kind: "division", Obj: state.ObjID(1), Amount: 3},
		},
	}
	c.choosing(d)
	_ = c.sink.w.Flush()

	decs := parseCanonDecisionsWithOpts(t, buf.String())
	if len(decs) != 1 {
		t.Fatalf("posed %d canonical decisions, want 1 (the last recipient is elided):\n%s", len(decs), buf.String())
	}
	got := decs[0]
	if got.kind != xcanon.KindChoose {
		t.Fatalf("decision kind = %d, want CHOOSE", got.kind)
	}
	if len(got.opts) != 4 {
		t.Fatalf("options = %d, want 4 (numbers 0..3)", len(got.opts))
	}
	for i, o := range got.opts {
		u := xcanon.Unpack(o)
		if u.Act != xcanon.ActNumber || int(u.X) != i {
			t.Fatalf("option %d = %+v, want NUMBER %d", i, u, i)
		}
	}
	if u := xcanon.Unpack(got.action); u.Act != xcanon.ActNumber || u.X != 3 {
		t.Fatalf("chosen = %+v, want NUMBER 3 (3 damage to the first recipient)", u)
	}
	if c.elided != 1 {
		t.Fatalf("elided = %d, want 1 (the last recipient takes the rest)", c.elided)
	}
	if d.Options[3].Amount != 3 {
		t.Fatalf("native option 3 carries Amount %d, want 3", d.Options[3].Amount)
	}
	if n, total, ok := divisionShape(d); !ok || n != 2 || total != 3 {
		t.Fatalf("divisionShape = %d, %d, %v; want 2, 3, true", n, total, ok)
	}
	if rank := splitRank([]int{3, 0}, 3); rank != 3 {
		t.Fatalf("splitRank([3 0], 3) = %d, want 3", rank)
	}
}

// TestChooseUnlessIsYesNo feeds gorge's discard-unless election and checks the
// canonical pair: "unless" is YES, "ordinary" is NO.
func TestChooseUnlessIsYesNo(t *testing.T) {
	c, buf := newTestCanonGame(0)
	c.pol[0] = highestPolicy{}
	d := &decision.Decision{
		Player: 0, Kind: decision.KChoose, Min: 1, Max: 1,
		Options: []decision.Option{
			{Index: 0, Kind: "unless", Player: 0},
			{Index: 1, Kind: "ordinary", Player: 0},
		},
	}
	c.choosing(d)
	_ = c.sink.w.Flush()

	decs := parseCanonDecisionsWithOpts(t, buf.String())
	if len(decs) != 1 {
		t.Fatalf("posed %d canonical decisions, want 1:\n%s", len(decs), buf.String())
	}
	got := decs[0]
	if len(got.opts) != 2 {
		t.Fatalf("options = %d, want 2 (YES and NO)", len(got.opts))
	}
	if u := xcanon.Unpack(got.opts[0]); u.Act != xcanon.ActYes {
		t.Fatalf("option 0 = %+v, want YES (unless)", u)
	}
	if u := xcanon.Unpack(got.opts[1]); u.Act != xcanon.ActNo {
		t.Fatalf("option 1 = %+v, want NO (ordinary)", u)
	}
	if u := xcanon.Unpack(got.action); u.Act != xcanon.ActNo {
		t.Fatalf("chosen = %+v, want NO (ordinary)", u)
	}
}
