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
// CR 608.2d) is YES / NO and does not open a cast; sacrificing another keeps PICK / DONE.
func TestResolutionMaySelfSacrificeIsYesNo(t *testing.T) {
	self := mayDecision(decision.KChoose, "sacrifice", 0, 1, 1, nil)
	self.Options[0].Obj = self.Source
	c, buf := newTestCanonGame(1)
	c.pol[0] = firstPolicy{}
	c.handle(self)
	if acts := posedActs(t, c, buf); len(acts) != 2 || acts[0] != xcanon.ActYes || acts[1] != xcanon.ActNo || c.ctxAct != 0 {
		t.Fatalf("self-sacrifice acts=%v ctx=%d, want [YES NO] ctx=0", acts, c.ctxAct)
	}
	c, buf = newTestCanonGame(1)
	c.pol[0] = highestPolicy{}
	c.handle(mayDecision(decision.KChoose, "sacrifice", 0, 1, 1, nil))
	if acts := posedActs(t, c, buf); len(acts) != 2 || acts[0] != xcanon.ActPick || acts[1] != xcanon.ActDone {
		t.Fatalf("other-sacrifice acts=%v, want [PICK DONE]", acts)
	}
}

// Single-card discard cost labels/specs match only an uncombined 1-card chosen discard.
func TestSingleDiscardLabel(t *testing.T) {
	for _, tc := range []struct{ s string; want bool }{
		{"Discard 1 card", true}, {"Discard a card", true}, {"Discard an artifact card", true},
		{"Discard 2 card", false}, {"Discard 1 card at random", false}, {"Discard your hand", false},
		{"Pay 1 and discard 1 card", false}, {"Discard 1 card and pay 1", false}, {"Pay 4", false},
	} {
		if got := isSingleDiscardLabel(tc.s); got != tc.want {
			t.Errorf("isSingleDiscardLabel(%q) = %v, want %v", tc.s, got, tc.want)
		}
	}
	for _, tc := range []struct{ s string; want bool }{
		{"Discard<1/Card>", true}, {"Discard<1/Creature>", true}, {"Discard<1/Card.nonCreature>", true},
		{"Discard<2/Card>", false}, {"Discard<1/Random>", false}, {"Discard<1/Hand>", false},
		{"1 Discard<1/Card>", false}, {"Sac<1/Forest>", false}, {"2", false},
	} {
		if got := isSingleDiscardUnlessCost(tc.s); got != tc.want {
			t.Errorf("isSingleDiscardUnlessCost(%q) = %v, want %v", tc.s, got, tc.want)
		}
	}
}

// mayHandPickObjs recognizes a one-card hand_move, hidden_pick, or discard pick
// when the zone is unchanged, and mayPickAnswer answers it silently.
func TestMayHandPickObjsAndAnswer(t *testing.T) {
	hand := []state.ObjID{11, 12}
	mk := func(kind string, min int) *decision.Decision {
		return &decision.Decision{Player: 0, Kind: decision.KChoose, Min: min, Max: 1, Options: []decision.Option{
			{Index: 0, Kind: kind, Obj: 11}, {Index: 1, Kind: kind, Obj: 12},
		}}
	}
	if len(mayHandPickObjs(0, "yes", hand, hand, mk("hand_move", 0))) != 2 {
		t.Fatal("hand_move not recognized")
	}
	if len(mayHandPickObjs(0, "yes", hand, hand, mk("hidden_pick", 0))) != 2 {
		t.Fatal("hidden_pick not recognized")
	}
	disc := mk("discard", 1)
	if len(mayHandPickObjs(0, "trigger_cost_pay", hand, hand, disc)) != 2 || len(mayHandPickObjs(0, "unless", hand, hand, disc)) != 2 {
		t.Fatal("discard not recognized for trigger_cost_pay / unless")
	}
	if mayHandPickObjs(0, "yes", hand, hand, disc) != nil || mayHandPickObjs(0, "trigger_cost_pay", hand, []state.ObjID{11, 12, 13}, disc) != nil || mayHandPickObjs(0, "yes", hand, hand, mk("sacrifice", 1)) != nil {
		t.Fatal("disallowed case collapsed")
	}
	c, buf := newTestCanonGame(1)
	c.mayPick = 12
	c.handle(disc)
	_ = c.sink.w.Flush()
	if c.mayPick != 0 || len(parseCanonDecisionsWithOpts(t, buf.String())) != 0 {
		t.Fatalf("mayPickAnswer failed: mayPick=%d", c.mayPick)
	}
}
