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
// hideaway card) and a "dig" ask with one eligible card (put a revealed card
// onto the battlefield), optional with one option, are YES / NO.
func TestResolutionMayIsYesNo(t *testing.T) {
	for name, d := range map[string]*decision.Decision{
		"play": mayDecision(decision.KModes, "play", 0, 1, 1, nil),
		"dig":  mayDecision(decision.KChoose, "dig", 0, 1, 1, map[string]string{"DestinationZone": "Battlefield"}),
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

// A pick that is not one resolution "may" keeps its form: a mandatory ask, a
// list of several objects, a modal ask, and a dig that puts a card on the
// library's bottom (a placement choice, not a "may play").
func TestResolutionMayIsNarrow(t *testing.T) {
	for name, d := range map[string]*decision.Decision{
		"play min 1":    mayDecision(decision.KModes, "play", 1, 1, 1, nil),
		"play two":      mayDecision(decision.KModes, "play", 0, 1, 2, nil),
		"modes one":     mayDecision(decision.KModes, "modes", 0, 1, 1, nil),
		"dig two":       mayDecision(decision.KChoose, "dig", 0, 1, 2, map[string]string{"DestinationZone": "Battlefield"}),
		"dig to bottom": mayDecision(decision.KChoose, "dig", 0, 1, 1, map[string]string{"DestinationZone": "Library"}),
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
