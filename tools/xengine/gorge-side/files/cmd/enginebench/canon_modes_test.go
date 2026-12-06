package main

import (
	"testing"

	"github.com/adams-shaun/gorge/engine/decision"
)

// A ward trigger's election names no source and no object; the generic
// "unless" ask names its source, and stays a MODE pair.
func TestWardElectionIsTheSourcelessUnlessPair(t *testing.T) {
	ward := &decision.Decision{Kind: decision.KModes, ResumeKind: "unless_pay", Options: []decision.Option{
		{Index: 0, Kind: "mode", Mode: decision.ModeUnlessPay},
		{Index: 1, Kind: "mode", Mode: decision.ModeUnlessDecline},
	}}
	if !wardElection(ward) {
		t.Fatal("a sourceless unless_pay pair is a ward election")
	}
	generic := &decision.Decision{Kind: decision.KModes, ResumeKind: "unless_pay", Source: 7, Options: []decision.Option{
		{Index: 0, Kind: "mode", Obj: 7, Mode: decision.ModeUnlessPay},
		{Index: 1, Kind: "mode", Obj: 7, Mode: decision.ModeUnlessDecline},
	}}
	if wardElection(generic) {
		t.Fatal("an unless ask with a source is not a ward election")
	}
}

// A mode index is the printed ordinal only for an unfiltered ask; a filtered
// "modes" ask maps through its eligible list.
func TestModeOrdinalWithoutResumeKeepsIndex(t *testing.T) {
	d := &decision.Decision{Kind: decision.KModes}
	o := &decision.Option{Index: 2, Kind: "mode"}
	if got := modeOrdinal(d, o); got != 2 {
		t.Fatalf("modeOrdinal = %d, want 2", got)
	}
}

func TestAltAddPayTotal(t *testing.T) {
	for _, tc := range []struct {
		label string
		n     int64
		pay   bool
	}{
		{"Pay 3 B", 4, true},
		{"Pay WW", 2, true},
		{"Sacrifice 1 creature", 0, false},
		{"Pay 2 life", 0, false},
	} {
		n, pay := altAddPayTotal(tc.label)
		if n != tc.n || pay != tc.pay {
			t.Errorf("altAddPayTotal(%q) = %d, %v; want %d, %v", tc.label, n, pay, tc.n, tc.pay)
		}
	}
}
