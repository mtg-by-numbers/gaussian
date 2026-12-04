// Tests for the canonical forms of gorge's "division" and "unless"/"ordinary"
// chooses: a hand-built decision stands in for the engine's ask, so no card
// corpus or live game is needed.
package main

import (
	"strings"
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

// chose returns the canonical action the policy chose, for a one-decision test.
func chose(t *testing.T, got parsedCanonDec) xcanon.Unpacked {
	t.Helper()
	return xcanon.Unpack(got.action)
}

// TestArrangePosesPicks feeds gorge's scry/surveil arrange (two cards offered,
// pile B "graveyard", Min == Max == 1: exactly one card stays on top) and
// checks the pick list gaussian poses for the same rule. A canonical PICK names
// the card that LEAVES the top -- pile B, the graveyard here, the set gaussian's
// own pick denotes (scenarios/701/surveil-puts-the-chosen-cards-into-the-
// graveyard.scn) -- so the gorge answer is pile A, the UNPICKED card.
// Min == Max == 1 bounds pile A to one card, so exactly one card leaves: the
// single canonical decision offers both PICKs and no DONE, and the highest PICK
// (card 2) leaves, leaving card 1 (gorge option 0) on top.
func TestArrangePosesPicks(t *testing.T) {
	c, buf := newTestCanonGame(2)
	c.pol[0] = highestPolicy{}
	d := &decision.Decision{
		Player: 0, Kind: decision.KArrange, Min: 1, Max: 1,
		Options: []decision.Option{
			{Index: 0, Kind: "graveyard", Obj: state.ObjID(1)},
			{Index: 1, Kind: "graveyard", Obj: state.ObjID(2)},
		},
	}
	keep, ok := c.arrange(d)
	_ = c.sink.w.Flush()
	if !ok {
		t.Fatalf("arrange stopped: %s", c.st.StopDetails)
	}

	decs := parseCanonDecisionsWithOpts(t, buf.String())
	if len(decs) != 1 {
		t.Fatalf("posed %d canonical decisions, want 1:\n%s", len(decs), buf.String())
	}
	got := decs[0]
	if got.kind != xcanon.KindChoose {
		t.Fatalf("decision kind = %d, want CHOOSE", got.kind)
	}
	if len(got.opts) != 2 {
		t.Fatalf("options = %d, want 2 (one PICK per card, no DONE: Min == Max == 1)", len(got.opts))
	}
	for i, o := range got.opts {
		if u := xcanon.Unpack(o); u.Act != xcanon.ActPick || u.A != xcanon.DealtRef(0, uint8(i)) {
			t.Fatalf("option %d = %+v, want PICK of dealt card %d", i, u, i)
		}
	}
	if u := chose(t, got); u.Act != xcanon.ActPick || u.A != xcanon.DealtRef(0, 1) {
		t.Fatalf("chosen = %+v, want the PICK of card 2 (pile B)", u)
	}
	// Pile A = the offer the pick did not take: gorge option 0, in offered order.
	if len(keep) != 1 || keep[0] != 0 {
		t.Fatalf("native answer = %v, want [0] (the unpicked card stays on top)", keep)
	}
}

// TestArrangeDoneKeepsEveryCard feeds a scry-2 shape (Min 0, Max 2, pile B
// "bottom") and answers DONE: nothing leaves, so every card stays on top in the
// order gorge offered them and the decision lists the two PICKs and DONE.
func TestArrangeDoneKeepsEveryCard(t *testing.T) {
	c, buf := newTestCanonGame(2)
	c.pol[0] = highestPolicy{} // DONE sorts above every PICK
	d := &decision.Decision{
		Player: 0, Kind: decision.KArrange, Min: 0, Max: 2,
		Options: []decision.Option{
			{Index: 0, Kind: "bottom", Obj: state.ObjID(1)},
			{Index: 1, Kind: "bottom", Obj: state.ObjID(2)},
		},
	}
	keep, ok := c.arrange(d)
	_ = c.sink.w.Flush()
	if !ok {
		t.Fatalf("arrange stopped: %s", c.st.StopDetails)
	}

	decs := parseCanonDecisionsWithOpts(t, buf.String())
	if len(decs) != 1 {
		t.Fatalf("posed %d canonical decisions, want 1:\n%s", len(decs), buf.String())
	}
	got := decs[0]
	if len(got.opts) != 3 {
		t.Fatalf("options = %d, want 3 (two PICKs and DONE)", len(got.opts))
	}
	if u := chose(t, got); u.Act != xcanon.ActDone {
		t.Fatalf("chosen = %+v, want DONE", u)
	}
	if len(keep) != 2 || keep[0] != 0 || keep[1] != 1 {
		t.Fatalf("native answer = %v, want [0 1] (both cards, offered order)", keep)
	}
}

// TestArrangeUnencodableKinds keeps the stop for the arranges a pick list
// cannot pose: another pile B destination, and a full ordering (Min == Max ==
// the cards offered), whose answer is the order of every card.
func TestArrangeUnencodableKinds(t *testing.T) {
	cases := []struct {
		name string
		kind string
		min  int
		max  int
		want string
	}{
		{"dig bottom", "dig_bottom", 2, 2, "pile B \"dig_bottom\""},
		{"hideaway bottom", "hideaway_bottom", 2, 2, "pile B \"hideaway_bottom\""},
		{"exile", "exile", 1, 1, "pile B \"exile\""},
		{"hand", "hand", 1, 1, "pile B \"hand\""},
		{"rearrange", "bottom", 2, 2, "Min == Max == 2 is a full order"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			c, _ := newTestCanonGame(2)
			d := &decision.Decision{
				Player: 0, Kind: decision.KArrange, Min: tc.min, Max: tc.max,
				Options: []decision.Option{
					{Index: 0, Kind: tc.kind, Obj: state.ObjID(1)},
					{Index: 1, Kind: tc.kind, Obj: state.ObjID(2)},
				},
			}
			if _, ok := c.arrange(d); ok || !c.stopped {
				t.Fatalf("arrange = %v, stopped = %v; want an unencodable stop", ok, c.stopped)
			}
			detail := strings.Join(c.st.StopDetails, "; ")
			if !strings.Contains(detail, tc.want) {
				t.Fatalf("stop detail = %q, want it to name %q", detail, tc.want)
			}
		})
	}
}
