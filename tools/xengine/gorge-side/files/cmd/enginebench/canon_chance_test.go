package main

import (
	"testing"

	"github.com/adams-shaun/gorge/engine/rules"
	"github.com/adams-shaun/gorge/engine/state"
)

func TestParseShuffleLine(t *testing.T) {
	g, r, err := parseShuffleLine("R\t7\t3\t1\t3\t2,0,1")
	if err != nil || g != 7 || r.seat != 1 || len(r.perm) != 3 || r.perm[0] != 2 {
		t.Fatalf("got %d %+v %v", g, r, err)
	}
	if _, r, err = parseShuffleLine("R\t7\t3\t0\t0\t"); err != nil || len(r.perm) != 0 {
		t.Fatalf("empty: %+v %v", r, err)
	}
	if _, _, err = parseShuffleLine("R\t7\t3\t0\t2\t1"); err == nil {
		t.Fatal("length mismatch accepted")
	}
	if _, _, err = parseShuffleLine("R\t7"); err == nil {
		t.Fatal("short line accepted")
	}
}

func lib(n int) []rules.ShuffleCard {
	out := make([]rules.ShuffleCard, n)
	for i := range out {
		out[i] = rules.ShuffleCard{ID: state.ObjID(10 + i)}
	}
	return out
}

func TestPlannerArmsAndReplaysPerSeat(t *testing.T) {
	gs := &gameShuffles{queue: map[int][]shufRec{
		1: {{seat: 1, perm: []int{2, 0, 1}}},
	}}
	ctx := rules.ShuffleContext{Player: 1, Library: lib(3)}
	if d, _ := gs.plan(ctx); d != nil {
		t.Fatal("planned before the deal was over")
	}
	gs.arm()
	d, err := gs.plan(ctx)
	if err != nil || len(d) != 3 || d[0] != 12 || d[1] != 10 || d[2] != 11 {
		t.Fatalf("got %v %v", d, err)
	}
	if gs.planned != 2 || gs.unreproduced != 0 {
		t.Fatalf("planned %d unreproduced %d", gs.planned, gs.unreproduced)
	}
	// The queue is spent: the next shuffle of the seat is unreproduced.
	if d, _ = gs.plan(ctx); d != nil || gs.unreproduced != 1 {
		t.Fatalf("spent queue: %v %d", d, gs.unreproduced)
	}
}

func TestPlannerRefusesMismatches(t *testing.T) {
	gs := &gameShuffles{queue: map[int][]shufRec{
		0: {{seat: 0, perm: []int{0, 1}}, {seat: 0, perm: []int{0, 0, 1}}},
	}, armed: true}
	if d, err := gs.plan(rules.ShuffleContext{Player: 0, Library: lib(3)}); d != nil || err != nil || gs.unreproduced != 1 {
		t.Fatalf("length mismatch: %v %v %d", d, err, gs.unreproduced)
	}
	if d, err := gs.plan(rules.ShuffleContext{Player: 0, Library: lib(3)}); d != nil || err != nil || gs.unreproduced != 2 {
		t.Fatalf("not a permutation: %v %v %d", d, err, gs.unreproduced)
	}
}

func TestNilGameShufflesIsInert(t *testing.T) {
	var gs *gameShuffles
	gs.arm()
	s := &shufScript{byGame: map[uint32][]shufRec{}}
	if s.game(0) != nil {
		t.Fatal("a game with no records got planner state")
	}
}

func TestPlannerRelabelsByPosition(t *testing.T) {
	// Objects 10, 11, 12 hold refs 0x20, 0x21, 0x22 at library positions 0..2.
	d := &canonDeal{nDealt: 13, dealt: make([]uint16, 13)}
	for i := 0; i < 3; i++ {
		d.dealt[9+i] = uint16(0x20 + i)
	}
	gs := &gameShuffles{deal: d, armed: true, queue: map[int][]shufRec{
		0: {{seat: 0, perm: []int{2, 0, 1}}},
	}}
	got, _ := gs.plan(rules.ShuffleContext{Player: 0, Library: lib(3)})
	if len(got) != 3 || got[0] != 12 || got[1] != 10 || got[2] != 11 {
		t.Fatalf("order %v", got)
	}
	// The card now on top (12) carries the old top's ref, and so on.
	for k, id := range got {
		if r := d.dealt[int(id)-1]; r != uint16(0x20+k) {
			t.Fatalf("position %d object %d ref %#x", k, id, r)
		}
	}
}
