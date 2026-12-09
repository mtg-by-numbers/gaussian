// Tests for the canonical form of a resolution "you may" (CR 608.2d; free
// casts CR 601.2, 118.9): gorge's optional one-option pick of a resolving
// effect is the contract's YES / NO, as gaussian poses it (issue #3116).
package main

import (
	"testing"

	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/state"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

func mayDecision(kind decision.Kind, resume string, min, max, n int, params map[string]string) *decision.Decision {
	d := &decision.Decision{Player: 0, Kind: kind, Min: min, Max: max, Source: state.ObjID(9),
		ResumeKind: resume, ResumeSA: &cards.SA{Params: params}}
	for i := 0; i < n; i++ {
		k := "mode"
		if kind == decision.KChoose {
			k = resume
		}
		d.Options = append(d.Options, decision.Option{Index: i, Kind: k, Obj: state.ObjID(i + 1), Player: 0})
	}
	return d
}

func posedActs(t *testing.T, c *canonGame, buf interface{ String() string }) []uint8 {
	t.Helper()
	_ = c.sink.w.Flush()
	decs := parseCanonDecisionsWithOpts(t, buf.String())
	if len(decs) != 1 {
		t.Fatalf("posed %d canonical decisions, want 1:\n%s", len(decs), buf.String())
	}
	var acts []uint8
	for _, o := range decs[0].opts {
		acts = append(acts, xcanon.Unpack(o).Act)
	}
	return acts
}

// A resolving "play" ask (free cast of an exiled card or a card in hand, a
// hideaway card), optional with one option, is YES / NO.
func TestResolutionMayIsYesNo(t *testing.T) {
	for name, d := range map[string]*decision.Decision{
		"play": mayDecision(decision.KModes, "play", 0, 1, 1, nil),
	} {
		t.Run(name, func(t *testing.T) {
			c, buf := newTestCanonGame(1)
			c.pol[0] = highestPolicy{}
			c.handle(d)
			acts := posedActs(t, c, buf)
			if len(acts) != 2 || acts[0] != xcanon.ActYes || acts[1] != xcanon.ActNo {
				t.Fatalf("options %v, want [YES NO]", acts)
			}
		})
	}
}

// firstPolicy picks the first sorted canonical option (YES for a "may").
type firstPolicy struct{}

func (firstPolicy) Reset(uint64, uint8) {}

func (firstPolicy) Pick([]uint64, uint8, uint64, *xcanon.CanonCtx) uint16 { return 0 }

// A free cast a resolving "may" offers is still a cast (CR 601.2): after YES
// the cast's own decisions (targets, CR 601.2c) name it as their purpose,
// exactly as a cast announced from priority does (#3155); after NO nothing is
// in progress.
func TestResolutionMayYesOpensTheCast(t *testing.T) {
	c, _ := newTestCanonGame(1)
	c.pol[0] = firstPolicy{}
	c.handle(mayDecision(decision.KModes, "play", 0, 1, 1, nil))
	if c.ctxAct != xcanon.ActCast || c.ctxSrc != state.ObjID(1) {
		t.Fatalf("after YES: ctx act %d src %d, want CAST of object 1", c.ctxAct, c.ctxSrc)
	}

	c, _ = newTestCanonGame(1)
	c.pol[0] = highestPolicy{}
	c.handle(mayDecision(decision.KModes, "play", 0, 1, 1, nil))
	if c.ctxAct != 0 || c.ctxSrc != 0 {
		t.Fatalf("after NO: ctx act %d src %d, want none", c.ctxAct, c.ctxSrc)
	}
}

// A pick that is not one resolution "may" keeps its form: a mandatory ask, a
// list of several objects, a modal ask, and a dig (one card or several, any
// destination): gaussian poses a dig as PICK of the card + DONE (#3116).
func TestResolutionMayIsNarrow(t *testing.T) {
	for name, d := range map[string]*decision.Decision{
		"play min 1":    mayDecision(decision.KModes, "play", 1, 1, 1, nil),
		"play two":      mayDecision(decision.KModes, "play", 0, 1, 2, nil),
		"modes one":     mayDecision(decision.KModes, "modes", 0, 1, 1, nil),
		"dig two":       mayDecision(decision.KChoose, "dig", 0, 1, 2, map[string]string{"DestinationZone": "Battlefield"}),
		"dig to bottom": mayDecision(decision.KChoose, "dig", 0, 1, 1, map[string]string{"DestinationZone": "Library"}),
		"dig one":       mayDecision(decision.KChoose, "dig", 0, 1, 1, map[string]string{"DestinationZone": "Battlefield"}),
	} {
		t.Run(name, func(t *testing.T) {
			c, buf := newTestCanonGame(1)
			c.pol[0] = highestPolicy{}
			c.handle(d)
			_ = c.sink.w.Flush()
			for _, dec := range parseCanonDecisionsWithOpts(t, buf.String()) {
				for _, o := range dec.opts {
					if a := xcanon.Unpack(o).Act; a == xcanon.ActYes || a == xcanon.ActNo {
						t.Fatalf("%s posed as YES/NO", name)
					}
				}
			}
		})
	}
}

// An optional one-option self-sacrifice ("you may sacrifice this permanent",
// CR 608.2d) is YES / NO and does not open a cast; an optional sacrifice of a
// different permanent keeps PICK / DONE.
func TestResolutionMaySelfSacrificeIsYesNo(t *testing.T) {
	self := mayDecision(decision.KChoose, "sacrifice", 0, 1, 1, nil)
	self.Options[0].Obj = self.Source
	c, buf := newTestCanonGame(1)
	c.pol[0] = firstPolicy{}
	c.handle(self)
	acts := posedActs(t, c, buf)
	if len(acts) != 2 || acts[0] != xcanon.ActYes || acts[1] != xcanon.ActNo {
		t.Fatalf("self-sacrifice options %v, want [YES NO]", acts)
	}
	if c.ctxAct != 0 || c.ctxSrc != 0 {
		t.Fatalf("self-sacrifice YES opened cast ctx act=%d src=%d, want 0", c.ctxAct, c.ctxSrc)
	}

	other := mayDecision(decision.KChoose, "sacrifice", 0, 1, 1, nil)
	c, buf = newTestCanonGame(1)
	c.pol[0] = highestPolicy{}
	c.handle(other)
	acts = posedActs(t, c, buf)
	if len(acts) != 2 || acts[0] != xcanon.ActPick || acts[1] != xcanon.ActDone {
		t.Fatalf("other-permanent sacrifice options %v, want [PICK DONE]", acts)
	}
}

// Single-card discard trigger cost labels match only an uncombined 1-card
// chosen discard (never multi-card, random, whole-hand, or mana+discard).
func TestSingleDiscardLabel(t *testing.T) {
	cases := []struct {
		label string
		want  bool
	}{
		{"Discard 1 card", true},
		{"Discard a card", true},
		{"Discard an artifact card", true},
		{"Discard 2 card", false},
		{"Discard 1 card at random", false},
		{"Discard your hand", false},
		{"Pay 1 and discard 1 card", false},
		{"Discard 1 card and pay 1", false},
		{"Pay 4", false},
	}
	for _, tc := range cases {
		if got := isSingleDiscardLabel(tc.label); got != tc.want {
			t.Errorf("isSingleDiscardLabel(%q) = %v, want %v", tc.label, got, tc.want)
		}
	}
}

// mayHandPickObjs recognizes a one-card hand_move or discard pick whose hand
// has not changed since the confirmation ask, and rejects draws, battlefield
// picks, searches, and multi-card picks; mayPickAnswer then answers the
// inner ask without posing a second canonical decision.
func TestMayHandPickObjsAndAnswer(t *testing.T) {
	hand := []state.ObjID{state.ObjID(11), state.ObjID(12)}
	handMove := &decision.Decision{
		Player: 0, Kind: decision.KChoose, Min: 0, Max: 1, ResumeKind: "hand_move",
		Options: []decision.Option{
			{Index: 0, Kind: "hand_move", Obj: state.ObjID(11), Player: 0},
			{Index: 1, Kind: "hand_move", Obj: state.ObjID(12), Player: 0},
		},
	}
	if got := mayHandPickObjs(0, "yes", hand, hand, handMove); len(got) != 2 {
		t.Fatalf("hand_move objs = %v, want 2", got)
	}
	hidden := &decision.Decision{Player: 0, Kind: decision.KChoose, Min: 0, Max: 1, Options: []decision.Option{
		{Index: 0, Kind: "hidden_pick", Obj: state.ObjID(11), Player: 0},
		{Index: 1, Kind: "hidden_pick", Obj: state.ObjID(12), Player: 0},
	}}
	if got := mayHandPickObjs(0, "yes", hand, hand, hidden); len(got) != 2 {
		t.Fatalf("hidden_pick objs = %v, want 2", got)
	}
	discard := &decision.Decision{
		Player: 0, Kind: decision.KChoose, Min: 1, Max: 1,
		Options: []decision.Option{
			{Index: 0, Kind: "discard", Obj: state.ObjID(11), Player: 0},
			{Index: 1, Kind: "discard", Obj: state.ObjID(12), Player: 0},
		},
	}
	if got := mayHandPickObjs(0, "trigger_cost_pay", hand, hand, discard); len(got) != 2 {
		t.Fatalf("discard objs = %v, want 2", got)
	}
	// Plain "yes" -> "discard" ("you may have target player discard a card")
	// stays YES / NO followed by PICK.
	if got := mayHandPickObjs(0, "yes", hand, hand, discard); got != nil {
		t.Fatalf("yes->discard objs = %v, want nil", got)
	}
	// Hand changed (e.g., "you may draw a card; if you do, discard a card"):
	// must NOT collapse.
	drawn := []state.ObjID{state.ObjID(11), state.ObjID(12), state.ObjID(13)}
	if got := mayHandPickObjs(0, "trigger_cost_pay", hand, drawn, discard); got != nil {
		t.Fatalf("changed hand objs = %v, want nil", got)
	}
	// Battlefield object or search must NOT collapse.
	bf := &decision.Decision{
		Player: 0, Kind: decision.KChoose, Min: 1, Max: 1,
		Options: []decision.Option{{Index: 0, Kind: "sacrifice", Obj: state.ObjID(11), Player: 0}},
	}
	if got := mayHandPickObjs(0, "yes", hand, hand, bf); got != nil {
		t.Fatalf("sacrifice objs = %v, want nil", got)
	}
	// mayPickAnswer answers the inner pick silently (0 canonical decisions).
	c, buf := newTestCanonGame(1)
	c.mayPick = state.ObjID(12)
	c.handle(discard)
	if c.mayPick != 0 {
		t.Fatalf("mayPick = %d after answer, want 0", c.mayPick)
	}
	_ = c.sink.w.Flush()
	if got := len(parseCanonDecisionsWithOpts(t, buf.String())); got != 0 {
		t.Fatalf("mayPickAnswer posed %d canonical decisions, want 0", got)
	}
}
