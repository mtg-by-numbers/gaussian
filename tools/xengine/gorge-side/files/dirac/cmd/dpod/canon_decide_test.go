// Tests for the canonical forms of dirac's "division" and "unless"/"ordinary"
// chooses: a hand-built decision stands in for the kernel's ask, so no card
// corpus or live game is needed.
package main

import (
	"bufio"
	"bytes"
	"testing"

	"github.com/adams-shaun/gorge/dirac"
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

func newTestDiracCanonGame() (*canonGame, *bytes.Buffer) {
	var buf bytes.Buffer
	c := &canonGame{
		deal: &canonDeal{
			start:  &xcanon.StartGame{Seats: make([]xcanon.StartSeat, 2)},
			nSeats: 2,
			ct:     &canonTable{},
		},
		pol:     []xcanon.CanonPolicy{highestPolicy{}, highestPolicy{}},
		sink:    &canonSink{w: bufio.NewWriter(&buf)},
		verbose: true,
		st:      &canonStats{},
	}
	return c, &buf
}

// TestChooseDividePosesRecipients feeds a hand-built 3-damage/two-recipient
// division (four kernel options) and checks the canonical sequence: one
// NUMBER decision over 0..3 for the first recipient, the last recipient elided
// with the rest, and the native answer naming split index 3 (3/0).
func TestChooseDividePosesRecipients(t *testing.T) {
	c, buf := newTestDiracCanonGame()
	c.d = dirac.Decision{Kind: dirac.DkChoose, Sub: dirac.ChDivide, Player: 0, N: 4}
	for i := 0; i < 4; i++ {
		c.d.Options[i] = dirac.MakeAction(dirac.AkChoose, 0, 0, uint8(i))
	}
	rank, ok := c.poseDivision(2, 3)
	if !ok {
		t.Fatalf("poseDivision stopped: %s", c.st.StopDetails)
	}
	_ = c.sink.w.Flush()

	decs := parseDiracDecisionsWithOpts(t, buf.String())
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
	if rank != 3 {
		t.Fatalf("split rank = %d, want 3", rank)
	}
	a, ok := divisionOption(&c.d, rank)
	if !ok || int(a.Mode()) != 3 {
		t.Fatalf("native option for rank 3 = %d, %v; want mode 3", a.Mode(), ok)
	}
	var split [dirac.MaxPerm]uint8
	dirac.SplitAt(3, 2, int(a.Mode()), split[:2])
	if split[0] != 3 || split[1] != 0 {
		t.Fatalf("native split = %v, want [3 0]", split[:2])
	}
}

// TestChooseUnlessIsYesNo feeds dirac's discard-unless election and checks the
// canonical pair: "unless" is YES, "ordinary" is NO.
func TestChooseUnlessIsYesNo(t *testing.T) {
	c, _ := newTestDiracCanonGame()
	c.d = dirac.Decision{Kind: dirac.DkChoose, Sub: dirac.ChGenDiscUnless, Player: 0, N: 2}
	c.d.Options[0] = dirac.MakeAction(dirac.AkChoose, 0, 0, 1) // unless
	c.d.Options[1] = dirac.MakeAction(dirac.AkChoose, 0, 0, 0) // ordinary
	cands, ok := c.chooseCands()
	if !ok {
		t.Fatalf("chooseCands stopped: %s", c.st.StopDetails)
	}
	if len(cands) != 2 {
		t.Fatalf("candidates = %d, want 2 (YES and NO)", len(cands))
	}
	if u := xcanon.Unpack(cands[0].code); u.Act != xcanon.ActYes {
		t.Fatalf("unless = %+v, want YES", u)
	}
	if u := xcanon.Unpack(cands[1].code); u.Act != xcanon.ActNo {
		t.Fatalf("ordinary = %+v, want NO", u)
	}
}
