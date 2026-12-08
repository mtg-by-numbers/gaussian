package main

import (
	"testing"

	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
)

// TestResPayCost reads gorge's mana cost phrase and refuses any other clause.
func TestResPayCost(t *testing.T) {
	for _, tc := range []struct {
		label string
		want  decision.PaymentCost
		ok    bool
	}{
		{"Pay 1", decision.PaymentCost{Generic: 1}, true},
		{"Pay 2 W U", decision.PaymentCost{Generic: 2, Mana: decision.ManaAmount{1, 1, 0, 0, 0, 0}}, true},
		{"Pay G G", decision.PaymentCost{Mana: decision.ManaAmount{0, 0, 0, 0, 2, 0}}, true},
		{"Pay X", decision.PaymentCost{}, false},
		{"Pay 1, pay 2 life", decision.PaymentCost{}, false},
		{"Pay W/U", decision.PaymentCost{}, false},
		{"Sacrifice a creature", decision.PaymentCost{}, false},
		{"Pay ", decision.PaymentCost{}, false},
	} {
		got, ok := resPayCost(tc.label)
		if ok != tc.ok || got != tc.want {
			t.Errorf("resPayCost(%q) = %+v, %v; want %+v, %v", tc.label, got, ok, tc.want, tc.ok)
		}
	}
}

// TestResWindow tells the manual payment window from the colour ask.
func TestResWindow(t *testing.T) {
	win := &decision.Decision{Kind: decision.KChoose, Options: []decision.Option{{Kind: "activate"}, {Kind: "activate"}, {Kind: "done"}}}
	col := &decision.Decision{Kind: decision.KChoose, Options: []decision.Option{{Kind: "mana"}, {Kind: "mana"}}}
	if !resWindow(win) || resWindow(col) || resColourAsk(win) || !resColourAsk(col) {
		t.Fatalf("resWindow/resColourAsk: window %v/%v, colour %v/%v", resWindow(win), resColourAsk(win), resWindow(col), resColourAsk(col))
	}
}

// TestElectedUnlessCostArmsTheCanonicalPayment: a PAY election of a ward or
// "unless" cost (CR 702.21a, 118.12) arms the -pay-min window answer with the
// election's UnlessCost$ when it is mana, and leaves any other cost, or a run
// without -pay-min, to the window's own answers.
func TestElectedUnlessCostArmsTheCanonicalPayment(t *testing.T) {
	for _, tc := range []struct {
		raw    string
		payMin bool
		want   bool
	}{
		{"2", true, true},
		{"1 U", true, true},
		{"Discard<1/Card>", true, false},
		{"2", false, false},
	} {
		c, _ := newTestCanonGame(1)
		c.payMin = tc.payMin
		d := &decision.Decision{Kind: decision.KModes, ResumeKind: "unless_pay",
			ResumeSA: &cards.SA{Params: map[string]string{"UnlessCost": tc.raw}}}
		c.resPayArmUnless(d)
		if c.res.on != tc.want {
			t.Fatalf("%q pay-min=%v: armed %v, want %v", tc.raw, tc.payMin, c.res.on, tc.want)
		}
	}
}
