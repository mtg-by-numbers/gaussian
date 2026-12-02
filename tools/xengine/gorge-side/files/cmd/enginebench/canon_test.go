// Tests for the canonical-policy row of cmd/enginebench: canonical start
// lines load, and a short game from a two-line start plays to its end twice
// with byte-equal traces.
//
// NOTE: Numbers collected on a loaded machine are not valid benchmark results.
// Measure only on an idle machine through scripts/perf-compare.sh.
package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/events"
	"github.com/adams-shaun/gorge/engine/rules"
	"github.com/adams-shaun/gorge/engine/state"
	"github.com/adams-shaun/gorge/internal/xcanon"
	"github.com/adams-shaun/gorge/testkit/testutil"
)

// canonTestPod stages four of the repo's Commander decks as deck-1..4.json in
// a temporary directory (no card or deck names embedded here) and loads them
// as the fdc-common pod. testutil.CorpusRegistry skips with an ENV message
// when the corpus is absent.
func canonTestPod(t *testing.T) (workload, *fdc) {
	t.Helper()
	reg := testutil.CorpusRegistry(t)
	deckDir := t.TempDir()
	for i := 0; i < 4; i++ {
		f, err := testutil.LoadRepoDeckFile(fdcDecks[i])
		if err != nil {
			t.Fatal(err)
		}
		b, err := json.Marshal(f)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(deckDir, "deck-"+strconv.Itoa(i+1)+".json"), b, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	w := workload{reg: reg, deckDir: deckDir, paidManaCensus: true}
	pod, err := w.podForCanon("fdc-common")
	if err != nil {
		t.Fatal(err)
	}
	return w, pod
}

// canonTestStarts deals n games of the pod's first four decks, one per seat,
// every card dealt: the commanders, a seven-card hand, the rest as the
// library, shuffled by a fixed SplitMix64 stream.
func canonTestStarts(pod *fdc, n int) []xcanon.StartGame {
	out := make([]xcanon.StartGame, n)
	for g := range out {
		sg := xcanon.StartGame{Schema: 1, Game: uint32(g), Seed: uint64(g), First: uint8(g % 4), Life: 40}
		stream := xcanon.Mix(uint64(g), 0x5eed)
		for s := 0; s < 4; s++ {
			deck := len(pod.decks[s])
			isCmd := make([]bool, deck)
			seat := xcanon.StartSeat{Deck: pod.names[s] + ".json"}
			for _, c := range pod.cmds[s] {
				isCmd[c] = true
				seat.Commanders = append(seat.Commanders, uint16(c))
			}
			var rest []uint16
			for i := 0; i < deck; i++ {
				if !isCmd[i] {
					rest = append(rest, uint16(i))
				}
			}
			for i := len(rest) - 1; i > 0; i-- {
				stream = xcanon.SplitMix64(stream)
				j := int(xcanon.Reduce(stream, uint32(i+1)))
				rest[i], rest[j] = rest[j], rest[i]
			}
			seat.Hand, seat.Library = rest[:7], rest[7:]
			sg.Seats = append(sg.Seats, seat)
		}
		out[g] = sg
	}
	return out
}

func writeCanonStarts(t *testing.T, path string, games []xcanon.StartGame) {
	t.Helper()
	var b []byte
	for i := range games {
		b = xcanon.AppendStart(b, &games[i])
		b = append(b, '\n')
	}
	if err := os.WriteFile(path, b, 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestCanonStartFileLoads(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "start.jsonl")
	lines := `{"schema":1,"game":0,"seed":7,"first":2,"life":40,"seats":[` +
		`{"deck":"a.json","commanders":[0],"hand":[1,2],"library":[3]},` +
		`{"deck":"b.json","commanders":[0],"hand":[2,1],"library":[3]}]}` + "\n" +
		`{"schema":1,"game":1,"seed":8,"first":0,"life":40,"seats":[` +
		`{"deck":"a.json","commanders":[3],"hand":[1,2],"library":[0]},` +
		`{"deck":"b.json","commanders":[3],"hand":[2,1],"library":[0]}]}` + "\n"
	if err := os.WriteFile(path, []byte(lines), 0o644); err != nil {
		t.Fatal(err)
	}
	sf, err := loadStartFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if sf.canon == nil || len(sf.canon.games) != 2 || len(sf.entries) != 2 {
		t.Fatalf("canonical file: canon=%v entries=%d", sf.canon, len(sf.entries))
	}
	spec, first := sf.forGame(0, 8)
	if first == nil || *first != 0 || len(spec.Seats) != 2 || spec.Seats[0].Library[0] != 0 {
		t.Fatalf("forGame by seed: spec=%+v first=%v", spec, first)
	}
	// The older formats keep loading, and carry no canonical lines.
	old := filepath.Join(dir, "old.json")
	if err := os.WriteFile(old, []byte(`{"seats":[{"hand":[1],"library":[2]}]}`), 0o644); err != nil {
		t.Fatal(err)
	}
	if sf, err = loadStartFile(old); err != nil || sf.canon != nil || len(sf.entries) != 1 {
		t.Fatalf("old format: sf=%+v err=%v", sf, err)
	}
}

func TestCanonGameDeterministicTrace(t *testing.T) {
	w, pod := canonTestPod(t)
	dir := t.TempDir()
	startPath := filepath.Join(dir, "start.jsonl")
	writeCanonStarts(t, startPath, canonTestStarts(pod, 2))
	sf, err := loadStartFile(startPath)
	if err != nil {
		t.Fatal(err)
	}
	for _, policy := range []string{"canon-fixed", "canon-random"} {
		var traces [2][]byte
		var hashes [2]string
		for i := range traces {
			path := filepath.Join(dir, policy+"-"+strconv.Itoa(i)+".trace")
			var r result
			err := runCanon(&r, w, canonRunOpts{pair: "fdc-common", policy: policy, start: sf.canon, games: 1, trace: path, verbose: i == 0})
			if err != nil {
				t.Fatal(err)
			}
			if traces[i], err = os.ReadFile(path); err != nil {
				t.Fatal(err)
			}
			hashes[i] = r.TraceHash
		}
		// The verbose run adds O and P records only: the plain run's records
		// are the verbose run's with those removed.
		var plain []string
		for _, l := range strings.Split(string(traces[0]), "\n") {
			if !strings.HasPrefix(l, "O\t") && !strings.HasPrefix(l, "P\t") {
				plain = append(plain, l)
			}
		}
		if got := strings.Join(plain, "\n"); got != string(traces[1]) {
			t.Fatalf("%s: the verbose trace minus O and P differs from the plain trace", policy)
		}
		if hashes[0] != hashes[1] || len(hashes[0]) != 16 {
			t.Fatalf("%s: trace_hash %q vs %q", policy, hashes[0], hashes[1])
		}
		// Byte-equal across two independent plain runs of the same game.
		path := filepath.Join(dir, policy+"-again.trace")
		var r result
		if err := runCanon(&r, w, canonRunOpts{pair: "fdc-common", policy: policy, start: sf.canon, games: 1, trace: path}); err != nil {
			t.Fatal(err)
		}
		again, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if string(again) != string(traces[1]) {
			t.Fatalf("%s: two runs of one game wrote different traces", policy)
		}
		checkCanonTrace(t, policy, string(again), 1)
	}
}

// checkCanonTrace checks the shape of a trace of the given number of games:
// a header, an opening S, decisions, and one E per game, with no error
// records.
func checkCanonTrace(t *testing.T, policy, trace string, games int) {
	t.Helper()
	lines := strings.Split(strings.TrimRight(trace, "\n"), "\n")
	if !strings.HasPrefix(lines[0], "# engine=gorge ") || !strings.Contains(lines[0], " policy="+policy+" view=masked ") {
		t.Fatalf("%s: header %q", policy, lines[0])
	}
	var d, s, e int
	for _, l := range lines[1:] {
		switch {
		case strings.HasPrefix(l, "D\t"):
			d++
		case strings.HasPrefix(l, "S\t"):
			s++
		case strings.HasPrefix(l, "E\t"):
			e++
			if f := strings.Split(l, "\t"); len(f) != 7 {
				t.Fatalf("%s: E record %q", policy, l)
			}
		case strings.HasPrefix(l, "X\t") && strings.Contains(l, "\terror\t"):
			t.Fatalf("%s: %s", policy, l)
		}
	}
	if !strings.HasPrefix(lines[1], "S\t0\t0\t") || e != games || d < 20 || s < 2 {
		t.Fatalf("%s: trace has %d D, %d S and %d E records (want %d games):\n%s", policy, d, s, e, games, trace)
	}
	t.Logf("%s: %d D, %d S, %d E records", policy, d, s, e)
}

func newTestCanonGame(nDealt int) (*canonGame, *bytes.Buffer) {
	g := state.NewGame([]string{"p0", "p1"})
	g.Turn = 1
	g.Step = state.StepMain2
	g.Active = 0
	g.Priority = 0
	dealt := make([]uint16, nDealt)
	for i := 0; i < nDealt; i++ {
		dealt[i] = xcanon.DealtRef(0, uint8(i))
	}
	var buf bytes.Buffer
	pol := []xcanon.CanonPolicy{xcanon.NewCanonFixed(), xcanon.NewCanonFixed()}
	for s := range pol {
		pol[s].Reset(1, uint8(s))
	}
	c := &canonGame{
		deal:    &canonDeal{nDealt: nDealt, dealt: dealt},
		e:       &rules.Engine{G: g, L: events.NewLog(1)},
		game:    0,
		seed:    1,
		pol:     pol,
		sink:    &canonSink{w: bufio.NewWriter(&buf)},
		verbose: true,
		st:      &canonStats{},
	}
	return c, &buf
}

// TestCanonSingleOpeningSync checks that a game trace emits exactly one S g 0
// record (and one P g 0 in verbose mode), never a duplicate opening sync.
func TestCanonSingleOpeningSync(t *testing.T) {
	w, pod := canonTestPod(t)
	dir := t.TempDir()
	startPath := filepath.Join(dir, "start.jsonl")
	writeCanonStarts(t, startPath, canonTestStarts(pod, 1))
	sf, err := loadStartFile(startPath)
	if err != nil {
		t.Fatal(err)
	}
	tracePath := filepath.Join(dir, "single-s0.trace")
	var r result
	if err := runCanon(&r, w, canonRunOpts{
		pair: "fdc-common", policy: "canon-fixed", start: sf.canon,
		games: 1, trace: tracePath, verbose: true,
	}); err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(tracePath)
	if err != nil {
		t.Fatal(err)
	}
	var s0, p0 int
	for _, line := range strings.Split(strings.TrimRight(string(raw), "\n"), "\n") {
		if strings.HasPrefix(line, "S\t0\t0\t") {
			s0++
		}
		if strings.HasPrefix(line, "P\t0\t0\t") {
			p0++
		}
	}
	if s0 != 1 || p0 != 1 {
		t.Fatalf("opening sync at k=0: got %d S and %d P records, want 1 and 1", s0, p0)
	}
}

// TestCanonPriorityUncoveredZeroCostCast checks that a "cast" priority option
// with no covering PaymentAction (e.g. a {0}-cost spell) is offered as ActCast
// instead of being silently dropped, while a covered cast is not duplicated.
func TestCanonPriorityUncoveredZeroCostCast(t *testing.T) {
	c, buf := newTestCanonGame(2)
	d := &decision.Decision{
		Seq:    1,
		Player: 0,
		Kind:   decision.KPriority,
		Min:    1,
		Max:    1,
		Options: []decision.Option{
			{Index: 0, Kind: "pass"},
			{Index: 1, Kind: "cast", Obj: 1, AltCostIndex: 0},
		},
	}
	c.priority(d)
	_ = c.sink.w.Flush()
	wantCast := xcanon.Pack(xcanon.ActCast, xcanon.DealtRef(0, 0), 0, 0, 0)
	wantHex := strconv.FormatUint(wantCast, 16)
	for len(wantHex) < 16 {
		wantHex = "0" + wantHex
	}
	trace := buf.String()
	if c.canon != 1 {
		t.Fatalf("uncovered {0}-cost cast: posed %d canonical decisions (elided=%d), want 1; trace:\n%s", c.canon, c.elided, trace)
	}
	if !strings.Contains(trace, "O\t0\t0\t") || !strings.Contains(trace, wantHex) {
		t.Fatalf("uncovered {0}-cost cast: options line missing ActCast %s; trace:\n%s", wantHex, trace)
	}
	if c.ctxAct != xcanon.ActCast || c.ctxSrc != 1 {
		t.Fatalf("uncovered {0}-cost cast: ctx=(act=%#x, src=%d), want (ActCast, 1)", c.ctxAct, c.ctxSrc)
	}

	// A cast option already covered by a non-empty PaymentAction must not be
	// offered a second time (which would collide in pose).
	c2, buf2 := newTestCanonGame(2)
	baseIdx := 1
	d2 := &decision.Decision{
		Seq:    1,
		Player: 0,
		Kind:   decision.KPriority,
		Min:    1,
		Max:    1,
		Options: []decision.Option{
			{Index: 0, Kind: "pass"},
			{Index: 1, Kind: "cast", Obj: 1, AltCostIndex: 0},
		},
		PaymentActions: []decision.PaymentAction{
			{
				ID:              "pa-1",
				Cast:            decision.PlannedCast{Object: 1, Origin: "hand"},
				BaseOptionIndex: &baseIdx,
				Plans:           []decision.PaymentPlan{{ID: "p0"}},
			},
		},
	}
	c2.priority(d2)
	_ = c2.sink.w.Flush()
	if c2.canon != 1 {
		t.Fatalf("covered cast: posed %d canonical decisions, want 1; trace:\n%s", c2.canon, buf2.String())
	}
}

// TestCanonCanonicalPlanMultiManaAndFloat checks that canonicalPlan retains
// surplus and secondary colours from multi-mana sources, spends floating pool
// mana first, and that an unmatched fallback does not emit an X unencodable
// record mid-game.
func TestCanonCanonicalPlanMultiManaAndFloat(t *testing.T) {
	// 1. Multi-mana {C}{C} source paying {C}{1} (surplus {C} pays generic {1})
	// and {2}.
	c, _ := newTestCanonGame(4)
	paCC := &decision.PaymentAction{
		ID:   "cc",
		Cast: decision.PlannedCast{Object: 4, Origin: "hand"},
		Plans: []decision.PaymentPlan{
			{
				ID:   "two-lands",
				Cost: decision.PaymentCost{Generic: 1, Mana: decision.ManaAmount{0, 0, 0, 0, 0, 1}},
				Activations: []decision.PaymentActivation{
					{Source: 2, Produces: decision.ManaAmount{0, 0, 0, 0, 0, 1}},
					{Source: 3, Produces: decision.ManaAmount{0, 0, 0, 0, 0, 1}},
				},
			},
			{
				ID:   "double-source",
				Cost: decision.PaymentCost{Generic: 1, Mana: decision.ManaAmount{0, 0, 0, 0, 0, 1}},
				Activations: []decision.PaymentActivation{
					{Source: 1, Produces: decision.ManaAmount{0, 0, 0, 0, 0, 2}},
				},
			},
		},
	}
	if pi, ok := c.canonicalPlan(paCC); !ok || pi != 1 {
		t.Fatalf("2-mana {C}{C} for {C}{1}: got (pi=%d, ok=%v), want (1, true)", pi, ok)
	}

	// 2. Dual-mana {W}{U} source paying {W}{U} (secondary colour preserved).
	paDual := &decision.PaymentAction{
		ID:   "dual",
		Cast: decision.PlannedCast{Object: 4, Origin: "hand"},
		Plans: []decision.PaymentPlan{
			{
				ID:   "two-basics",
				Cost: decision.PaymentCost{Mana: decision.ManaAmount{1, 1, 0, 0, 0, 0}},
				Activations: []decision.PaymentActivation{
					{Source: 2, Produces: decision.ManaAmount{1, 0, 0, 0, 0, 0}},
					{Source: 3, Produces: decision.ManaAmount{0, 1, 0, 0, 0, 0}},
				},
			},
			{
				ID:   "one-dual",
				Cost: decision.PaymentCost{Mana: decision.ManaAmount{1, 1, 0, 0, 0, 0}},
				Activations: []decision.PaymentActivation{
					{Source: 1, Produces: decision.ManaAmount{1, 1, 0, 0, 0, 0}},
				},
			},
		},
	}
	if pi, ok := c.canonicalPlan(paDual); !ok || pi != 1 {
		t.Fatalf("dual {W}{U} for {W}{U}: got (pi=%d, ok=%v), want (1, true)", pi, ok)
	}

	// 3. Floating pool {R} pays {R} pip before tapping sources for {1}.
	c.e.G.Players[0].Pool[state.MR] = 1
	paFloat := &decision.PaymentAction{
		ID:   "float",
		Cast: decision.PlannedCast{Object: 4, Origin: "hand"},
		Plans: []decision.PaymentPlan{
			{
				ID:   "tap-two",
				Cost: decision.PaymentCost{Generic: 1, Mana: decision.ManaAmount{0, 0, 0, 1, 0, 0}},
				Activations: []decision.PaymentActivation{
					{Source: 1, Produces: decision.ManaAmount{0, 0, 0, 1, 0, 0}},
					{Source: 2, Produces: decision.ManaAmount{0, 0, 0, 0, 1, 0}},
				},
			},
			{
				ID:   "use-float-and-lowest",
				Cost: decision.PaymentCost{Generic: 1, Mana: decision.ManaAmount{0, 0, 0, 1, 0, 0}},
				Activations: []decision.PaymentActivation{
					{Source: 1, Produces: decision.ManaAmount{0, 0, 0, 1, 0, 0}},
				},
			},
		},
	}
	if pi, ok := c.canonicalPlan(paFloat); !ok || pi != 1 {
		t.Fatalf("floating {R} for {R}{1}: got (pi=%d, ok=%v), want (1, true)", pi, ok)
	}

	// 4. Unmatched plan fallback increments PaymentNotes without emitting a
	// mid-game X unencodable record.
	cUnm, bufUnm := newTestCanonGame(5)
	dUnm := &decision.Decision{
		Seq:     1,
		Player:  0,
		Kind:    decision.KPriority,
		Min:     1,
		Max:     1,
		Options: []decision.Option{{Index: 0, Kind: "pass"}},
		PaymentActions: []decision.PaymentAction{
			{
				ID:   "unmatched",
				Cast: decision.PlannedCast{Object: 5, Origin: "hand"},
				Plans: []decision.PaymentPlan{
					{
						ID:   "p0",
						Cost: decision.PaymentCost{Mana: decision.ManaAmount{1, 1, 0, 0, 0, 0}},
						Activations: []decision.PaymentActivation{
							{Source: 1, Produces: decision.ManaAmount{1, 0, 0, 0, 0, 0}},
							{Source: 3, Produces: decision.ManaAmount{0, 1, 0, 0, 0, 0}},
						},
					},
					{
						ID:   "p1",
						Cost: decision.PaymentCost{Mana: decision.ManaAmount{1, 1, 0, 0, 0, 0}},
						Activations: []decision.PaymentActivation{
							{Source: 2, Produces: decision.ManaAmount{0, 1, 0, 0, 0, 0}},
							{Source: 4, Produces: decision.ManaAmount{1, 0, 0, 0, 0, 0}},
						},
					},
				},
			},
		},
	}
	cUnm.priority(dUnm)
	_ = cUnm.sink.w.Flush()
	if cUnm.st.PaymentNotes != 1 {
		t.Fatalf("unmatched fallback: PaymentNotes=%d, want 1", cUnm.st.PaymentNotes)
	}
	if strings.Contains(bufUnm.String(), "payment-plan:") {
		t.Fatalf("unmatched fallback emitted X payment-plan record mid-game:\n%s", bufUnm.String())
	}
}

// TestCanonCanonicalPlanRule checks that canonicalPlan orders offered plans by
// (creatures on battlefield, distinct sources, ascending refs lexicographic),
// and falls back to the minimal offered plan with ok=false when the union of
// offered sources admits a strictly better canonical subset.
func TestCanonCanonicalPlanRule(t *testing.T) {
	type srcSpec struct {
		ref   uint16
		types []string
		zone  state.Zone // zero defaults to ZBattlefield
	}
	type actSpec struct {
		srcIdx int
		prod   decision.ManaAmount
	}
	type planSpec struct {
		id   string
		acts []actSpec
	}
	cases := []struct {
		name     string
		sources  []srcSpec
		cost     decision.PaymentCost
		plans    []planSpec
		wantPlan int
		wantOK   bool
	}{
		{
			name: "land_beats_lower_ref_creature_for_G",
			sources: []srcSpec{
				{ref: 0x0097, types: []string{"Creature"}},
				{ref: 0x0099, types: []string{"Land"}},
			},
			cost: decision.PaymentCost{Mana: decision.ManaAmount{0, 0, 0, 0, 1, 0}},
			plans: []planSpec{
				{id: "A-creature", acts: []actSpec{{0, decision.ManaAmount{0, 0, 0, 0, 1, 0}}}},
				{id: "B-land", acts: []actSpec{{1, decision.ManaAmount{0, 0, 0, 0, 1, 0}}}},
			},
			wantPlan: 1,
			wantOK:   true,
		},
		{
			name: "two_lands_beat_one_creature_adding_two_mana",
			sources: []srcSpec{
				{ref: 0x0010, types: []string{"Creature"}},
				{ref: 0x0020, types: []string{"Land"}},
				{ref: 0x0021, types: []string{"Land"}},
			},
			cost: decision.PaymentCost{Mana: decision.ManaAmount{0, 0, 0, 0, 2, 0}},
			plans: []planSpec{
				{id: "one-creature-GG", acts: []actSpec{{0, decision.ManaAmount{0, 0, 0, 0, 2, 0}}}},
				{id: "two-lands", acts: []actSpec{
					{1, decision.ManaAmount{0, 0, 0, 0, 1, 0}},
					{2, decision.ManaAmount{0, 0, 0, 0, 1, 0}},
				}},
			},
			wantPlan: 1,
			wantOK:   true,
		},
		{
			name: "equal_creatures_and_sources_refs_3_9_beats_5_6",
			sources: []srcSpec{
				{ref: 3, types: []string{"Land"}},
				{ref: 5, types: []string{"Land"}},
				{ref: 6, types: []string{"Land"}},
				{ref: 9, types: []string{"Land"}},
			},
			cost: decision.PaymentCost{Mana: decision.ManaAmount{1, 1, 0, 0, 1, 0}},
			plans: []planSpec{
				{id: "refs-5-6", acts: []actSpec{
					{1, decision.ManaAmount{1, 1, 0, 0, 0, 0}},
					{2, decision.ManaAmount{0, 0, 0, 0, 1, 0}},
				}},
				{id: "refs-3-9", acts: []actSpec{
					{0, decision.ManaAmount{1, 0, 0, 0, 0, 0}},
					{3, decision.ManaAmount{0, 1, 0, 0, 1, 0}},
				}},
			},
			wantPlan: 1,
			wantOK:   true,
		},
		{
			name: "unmatched_picks_minimal_offered_not_plan_0",
			sources: []srcSpec{
				{ref: 1, types: []string{"Land"}},
				{ref: 2, types: []string{"Land"}},
				{ref: 3, types: []string{"Land"}},
				{ref: 4, types: []string{"Land"}},
			},
			cost: decision.PaymentCost{Mana: decision.ManaAmount{1, 1, 0, 0, 0, 0}},
			plans: []planSpec{
				{id: "refs-2-4", acts: []actSpec{
					{1, decision.ManaAmount{0, 1, 0, 0, 0, 0}},
					{3, decision.ManaAmount{1, 0, 0, 0, 0, 0}},
				}},
				{id: "refs-1-3", acts: []actSpec{
					{0, decision.ManaAmount{1, 0, 0, 0, 0, 0}},
					{2, decision.ManaAmount{0, 1, 0, 0, 0, 0}},
				}},
			},
			wantPlan: 1,
			wantOK:   false,
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			c, _ := newTestCanonGame(0)
			ids := make([]state.ObjID, len(tc.sources))
			var bf []state.ObjID
			for i, s := range tc.sources {
				obj := c.e.G.AddObject(&cards.Card{Faces: []*cards.Face{{Types: s.types}}}, 0)
				zone := s.zone
				if zone == 0 {
					zone = state.ZBattlefield
				}
				obj.Zone = zone
				if zone == state.ZBattlefield {
					bf = append(bf, obj.ID)
				}
				c.deal.dealt = append(c.deal.dealt, s.ref)
				c.deal.nDealt = len(c.deal.dealt)
				ids[i] = obj.ID
			}
			c.e.G.SetZone(state.ZBattlefield, 0, bf)
			pa := &decision.PaymentAction{
				ID:   tc.name,
				Cast: decision.PlannedCast{Object: state.ObjID(len(tc.sources) + 1), Origin: "hand"},
			}
			for _, ps := range tc.plans {
				p := decision.PaymentPlan{ID: ps.id, Cost: tc.cost}
				for _, a := range ps.acts {
					p.Activations = append(p.Activations, decision.PaymentActivation{
						Source:   ids[a.srcIdx],
						Produces: a.prod,
					})
				}
				pa.Plans = append(pa.Plans, p)
			}
			pi, ok := c.canonicalPlan(pa)
			if pi != tc.wantPlan || ok != tc.wantOK {
				t.Fatalf("canonicalPlan = (pi=%d, ok=%v), want (%d, %v)", pi, ok, tc.wantPlan, tc.wantOK)
			}
		})
	}
}

// TestCanonPickListUnlimitedMax checks that pickList treats d.Max == 0 as
// unlimited (len(d.Options)), and that attackers/blockers enforce GroupAdmits
// and blockers enforces d.Max > 0.
func TestCanonPickListUnlimitedMax(t *testing.T) {
	c, buf := newTestCanonGame(3)
	d := &decision.Decision{
		Seq:    1,
		Player: 0,
		Kind:   decision.KTarget,
		Min:    0,
		Max:    0, // unlimited
		Options: []decision.Option{
			{Index: 0, Kind: "target", Obj: 1},
			{Index: 1, Kind: "target", Obj: 2},
		},
	}
	c.pickList(d, func(i int) (uint64, bool) {
		o := &d.Options[i]
		return xcanon.Pack(xcanon.ActTarget, 0, c.ref(o.Obj), 0, c.ownerFlags(o.Obj)), true
	})
	_ = c.sink.w.Flush()
	if c.canon == 0 {
		t.Fatalf("pickList with d.Max==0 posed 0 canonical decisions, want >= 1; trace:\n%s", buf.String())
	}

	// Attackers with a shared exclusivity Group: after creature 1 attacks in
	// group "g1", creature 2 must not be offered ActAttack in group "g1".
	cAtk, bufAtk := newTestCanonGame(3)
	dAtk := &decision.Decision{
		Seq:    1,
		Player: 0,
		Kind:   decision.KAttackers,
		Min:    0,
		Max:    2,
		Options: []decision.Option{
			{Index: 0, Kind: "attack", Obj: 1, Player: 1, Group: "g1"},
			{Index: 1, Kind: "attack", Obj: 2, Player: 1, Group: "g1"},
		},
	}
	cAtk.attackers(dAtk)
	_ = cAtk.sink.w.Flush()
	// Creature 1 is posed (ActAttack vs ActNoAttack, canon-fixed attacks);
	// creature 2 then has only ActNoAttack (elided!).
	if cAtk.canon != 1 || cAtk.elided != 1 {
		t.Fatalf("attackers GroupAdmits: got canon=%d elided=%d, want 1 and 1; trace:\n%s", cAtk.canon, cAtk.elided, bufAtk.String())
	}

	// Blockers with d.Max == 1 and required first blocker: creature 1 blocks
	// (elided because BlockMust), then creature 2 must only see ActNoBlock
	// (elided because d.Max == 1 is reached).
	cBlk, bufBlk := newTestCanonGame(4)
	dBlk := &decision.Decision{
		Seq:    1,
		Player: 0,
		Kind:   decision.KBlockers,
		Min:    0,
		Max:    1,
		Options: []decision.Option{
			{Index: 0, Kind: "block", Obj: 1, Attacker: 3, BlockMust: true},
			{Index: 1, Kind: "block", Obj: 2, Attacker: 3},
		},
	}
	cBlk.blockers(dBlk)
	_ = cBlk.sink.w.Flush()
	if cBlk.canon != 0 || cBlk.elided != 2 {
		t.Fatalf("blockers d.Max==1: got canon=%d elided=%d, want 0 and 2; trace:\n%s", cBlk.canon, cBlk.elided, bufBlk.String())
	}
}

// TestCanonStartFileLoadsWithLeadingComment checks that loadStartFile skips
// leading '#' comment lines and blank lines when detecting canonical start files.
func TestCanonStartFileLoadsWithLeadingComment(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "commented-start.jsonl")
	lines := "# generated canonical start file\n\n" +
		`{"schema":1,"game":0,"seed":7,"first":0,"life":40,"seats":[` +
		`{"deck":"a.json","commanders":[0],"hand":[1,2],"library":[3]},` +
		`{"deck":"b.json","commanders":[0],"hand":[2,1],"library":[3]}]}` + "\n"
	if err := os.WriteFile(path, []byte(lines), 0o644); err != nil {
		t.Fatal(err)
	}
	sf, err := loadStartFile(path)
	if err != nil {
		t.Fatalf("loadStartFile with leading comment: %v", err)
	}
	if sf.canon == nil || len(sf.canon.games) != 1 || len(sf.entries) != 1 {
		t.Fatalf("commented canonical file: canon=%v entries=%d", sf.canon, len(sf.entries))
	}
}

// TestCanonDealRefInvalidObjID checks that invalid high-bit non-player ObjIDs
// (such as the uint32 bit-pattern of -999) and out-of-range player refs return
// (xcanon.RefNone, false) instead of panicking or aliasing dealt/seat refs.
func TestCanonDealRefInvalidObjID(t *testing.T) {
	d := &canonDeal{
		nDealt: 2,
		dealt:  []uint16{xcanon.DealtRef(0, 0), xcanon.DealtRef(0, 1)},
	}
	badIDs := []state.ObjID{
		^state.ObjID(998), // 0xFFFFFC19 (two's-complement -999)
		state.PlayerRef(state.PlayerID(xcanon.MaxSeats)), // seat 8 out of 0..7
	}
	for _, id := range badIDs {
		r, ok := d.ref(id)
		if ok || r != xcanon.RefNone {
			t.Fatalf("d.ref(%#x) = (%#x, %v), want (%#x, false)", uint32(id), r, ok, xcanon.RefNone)
		}
	}
}
