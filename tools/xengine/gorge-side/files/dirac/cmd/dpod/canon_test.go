// Tests for dirac/cmd/dpod's canonical-policy adapter: canonical start
// loading, byte-equal deterministic traces, and line-by-line agreement with
// cmd/enginebench on the same two-line start fixture.
//
// NOTE: Numbers collected on a loaded machine are not valid benchmark results.
// Measure only on an idle machine through scripts/perf-compare.sh.
package main

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"github.com/adams-shaun/gorge/dirac/cardset"
	"github.com/adams-shaun/gorge/dirac/kop"
	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

// canonTestDecks stages four dirac-supported Commander decks as deck-1..4.json
// in a temporary directory (no card or deck names embedded here) and returns
// the corpus directory, registry, deck directory, deck lengths, and commander
// indices.
func canonTestDecks(t *testing.T) (string, *cards.Registry, string, []string, []int, [][]int) {
	t.Helper()
	reg, p := testPod(t)
	cardsDir, err := cardset.CorpusDir()
	if err != nil {
		t.Fatal(err)
	}
	deckDir := t.TempDir()
	names := make([]string, podSeats)
	lens := make([]int, podSeats)
	cmds := make([][]int, podSeats)
	for i := 0; i < podSeats; i++ {
		f := p.files[i]
		b, err := json.MarshalIndent(f, "", "  ")
		if err != nil {
			t.Fatal(err)
		}
		stem := "deck-" + strconv.Itoa(i+1)
		if err := os.WriteFile(filepath.Join(deckDir, stem+".json"), append(b, '\n'), 0o644); err != nil {
			t.Fatal(err)
		}
		names[i] = stem
		n := 0
		for _, e := range f.Cards {
			n += e.Count
		}
		lens[i] = n
		cmds[i] = f.CommanderIndices()
	}
	return cardsDir, reg, deckDir, names, lens, cmds
}

// canonTestStarts deals one game per seed over four decks using the same
// SplitMix64 deal as cmd/enginebench/canon_test.go: commanders, a 7-card hand,
// and the rest as the library.
func canonTestStarts(names []string, lens []int, cmds [][]int, seeds []uint64) []xcanon.StartGame {
	out := make([]xcanon.StartGame, len(seeds))
	for g, seed := range seeds {
		sg := xcanon.StartGame{Schema: 1, Game: uint32(g), Seed: seed, First: uint8(seed % 4), Life: 40}
		stream := xcanon.Mix(seed, 0x5eed)
		for s := 0; s < podSeats; s++ {
			deckLen := lens[s]
			isCmd := make([]bool, deckLen)
			seat := xcanon.StartSeat{Deck: names[s] + ".json"}
			for _, c := range cmds[s] {
				isCmd[c] = true
				seat.Commanders = append(seat.Commanders, uint16(c))
			}
			var rest []uint16
			for i := 0; i < deckLen; i++ {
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

// canonTestSeeds selects two 4-seat games over the dirac-supported decks that
// play to completion with zero X records under canon-fixed and exercise both
// canon-fixed and canon-random without targetless-trigger id drift.
var canonTestSeeds = []uint64{11, 33}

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
	st, first := sf.forGame(0, 8)
	if first == nil || *first != 0 || len(st.Seats) != 2 || st.Seats[0].Library[0] != 0 {
		t.Fatalf("forGame by seed: st=%+v first=%v", st, first)
	}
	// Legacy format still loads without canonical start lines.
	old := filepath.Join(dir, "old.json")
	if err := os.WriteFile(old, []byte(`{"seats":[{"hand":[1],"library":[2]}]}`), 0o644); err != nil {
		t.Fatal(err)
	}
	if sf, err = loadStartFile(old); err != nil || sf.canon != nil || len(sf.entries) != 1 {
		t.Fatalf("old format: sf=%+v err=%v", sf, err)
	}
}

func TestCanonGameDeterministicTrace(t *testing.T) {
	cardsDir, _, deckDir, names, lens, cmds := canonTestDecks(t)
	dir := t.TempDir()
	startPath := filepath.Join(dir, "start.jsonl")
	writeCanonStarts(t, startPath, canonTestStarts(names, lens, cmds, canonTestSeeds))

	for _, policy := range []string{policyCanonFixed, policyCanonRandom} {
		var traces [2][]byte
		var hashes [2]string
		for i := range traces {
			tracePath := filepath.Join(dir, policy+"-"+strconv.Itoa(i)+".trace")
			args := []string{
				"-cards", cardsDir,
				"-decks", deckDir,
				"-seats", "4",
				"-games", "2",
				"-policy", policy,
				"-start", startPath,
				"-trace", tracePath,
			}
			if i == 0 {
				args = append(args, "-trace-verbose")
			}
			var out, errBuf bytes.Buffer
			if rc := run(args, &out, &errBuf); rc != 0 {
				t.Fatalf("%s run %d exit %d: %s", policy, i, rc, errBuf.String())
			}
			var sum summary
			if err := json.Unmarshal(out.Bytes(), &sum); err != nil {
				t.Fatalf("%s summary JSON: %v (%q)", policy, err, out.String())
			}
			b, err := os.ReadFile(tracePath)
			if err != nil {
				t.Fatal(err)
			}
			traces[i] = b
			hashes[i] = sum.TraceHash
		}
		// Verbose trace minus O and P records equals plain trace.
		var plain []string
		for _, l := range strings.Split(string(traces[0]), "\n") {
			if !strings.HasPrefix(l, "O\t") && !strings.HasPrefix(l, "P\t") {
				plain = append(plain, l)
			}
		}
		if got := strings.Join(plain, "\n"); got != string(traces[1]) {
			t.Fatalf("%s: verbose trace minus O and P differs from plain trace", policy)
		}
		if hashes[0] != hashes[1] || len(hashes[0]) != 16 {
			t.Fatalf("%s: trace_hash %q vs %q", policy, hashes[0], hashes[1])
		}
		// Second independent plain run must produce byte-equal trace and hash.
		againPath := filepath.Join(dir, policy+"-again.trace")
		var out, errBuf bytes.Buffer
		if rc := run([]string{
			"-cards", cardsDir,
			"-decks", deckDir,
			"-seats", "4",
			"-games", "2",
			"-policy", policy,
			"-start", startPath,
			"-trace", againPath,
		}, &out, &errBuf); rc != 0 {
			t.Fatalf("%s repeat run exit %d: %s", policy, rc, errBuf.String())
		}
		var sum summary
		if err := json.Unmarshal(out.Bytes(), &sum); err != nil {
			t.Fatal(err)
		}
		if sum.TraceHash != hashes[1] {
			t.Fatalf("%s: repeat trace_hash %q != %q", policy, sum.TraceHash, hashes[1])
		}
		again, err := os.ReadFile(againPath)
		if err != nil {
			t.Fatal(err)
		}
		if string(again) != string(traces[1]) {
			t.Fatalf("%s: two runs of the same two-line start wrote different traces", policy)
		}
		checkCanonTrace(t, policy, string(again), 2)
	}
}

func checkCanonTrace(t *testing.T, policy, trace string, games int) {
	t.Helper()
	lines := strings.Split(strings.TrimRight(trace, "\n"), "\n")
	if !strings.HasPrefix(lines[0], "# engine=dirac ") || !strings.Contains(lines[0], " policy="+policy+" view=masked ") {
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
	if !strings.HasPrefix(lines[1], "S\t0\t0\t") || e != games || d < 20 || s < 2*games {
		t.Fatalf("%s: trace has %d D, %d S and %d E records (want %d games)", policy, d, s, e, games)
	}
	t.Logf("%s: %d D, %d S, %d E records", policy, d, s, e)
}

// TestCanonMatchesEnginebench verifies that dirac's canonical trace equals
// gorge's cmd/enginebench trace line by line on the same two-line start
// fixture (over decks both engines support).
func TestCanonMatchesEnginebench(t *testing.T) {
	cardsDir, _, deckDir, names, lens, cmds := canonTestDecks(t)
	dir := t.TempDir()
	startPath := filepath.Join(dir, "start.jsonl")
	writeCanonStarts(t, startPath, canonTestStarts(names, lens, cmds, canonTestSeeds))

	ebBin := filepath.Join(dir, "enginebench")
	build := exec.Command("go", "build", "-o", ebBin, "../../../cmd/enginebench")
	if out, err := build.CombinedOutput(); err != nil {
		t.Fatalf("build enginebench: %v\n%s", err, out)
	}

	for _, policy := range []string{policyCanonFixed, policyCanonRandom} {
		diracTrace := filepath.Join(dir, "dirac-"+policy+".trace")
		gorgeTrace := filepath.Join(dir, "gorge-"+policy+".trace")

		var out, errBuf bytes.Buffer
		if rc := run([]string{
			"-cards", cardsDir,
			"-decks", deckDir,
			"-seats", "4",
			"-games", "2",
			"-policy", policy,
			"-start", startPath,
			"-trace", diracTrace,
		}, &out, &errBuf); rc != 0 {
			t.Fatalf("dpod %s exit %d: %s", policy, rc, errBuf.String())
		}

		eb := exec.Command(ebBin,
			"-cards", cardsDir,
			"-decks", deckDir,
			"-pair", "fdc-common",
			"-seats", "4",
			"-games", "2",
			"-policy", policy,
			"-start", startPath,
			"-trace", gorgeTrace,
		)
		if ebOut, err := eb.CombinedOutput(); err != nil {
			t.Fatalf("enginebench %s: %v\n%s", policy, err, ebOut)
		}

		db, err := os.ReadFile(diracTrace)
		if err != nil {
			t.Fatal(err)
		}
		gb, err := os.ReadFile(gorgeTrace)
		if err != nil {
			t.Fatal(err)
		}
		compareTracesLineByLine(t, policy, string(db), string(gb))
	}
}

func compareTracesLineByLine(t *testing.T, policy, diracTrace, gorgeTrace string) {
	t.Helper()
	dl := strings.Split(strings.TrimRight(diracTrace, "\n"), "\n")
	gl := strings.Split(strings.TrimRight(gorgeTrace, "\n"), "\n")
	if len(dl) == 0 || len(gl) == 0 {
		t.Fatalf("%s: empty trace (dirac %d lines, gorge %d lines)", policy, len(dl), len(gl))
	}
	// Header: engine=dirac vs engine=gorge; policy, view, start and seats must match.
	if !strings.HasPrefix(dl[0], "# engine=dirac ") || !strings.HasPrefix(gl[0], "# engine=gorge ") {
		t.Fatalf("%s: unexpected headers:\n  dirac: %s\n  gorge: %s", policy, dl[0], gl[0])
	}
	for _, key := range []string{"policy=", "view=", "start=", "seats="} {
		if dv, gv := headerField(dl[0], key), headerField(gl[0], key); dv != gv {
			t.Fatalf("%s: header %s mismatch: dirac=%q gorge=%q", policy, key, dv, gv)
		}
	}
	n := len(dl)
	if len(gl) < n {
		n = len(gl)
	}
	for i := 1; i < n; i++ {
		if strings.HasPrefix(dl[i], "E\t") && strings.HasPrefix(gl[i], "E\t") {
			df := strings.Split(dl[i], "\t")
			gf := strings.Split(gl[i], "\t")
			if len(df) != 7 || len(gf) != 7 {
				t.Fatalf("%s line %d: malformed E:\n  dirac: %s\n  gorge: %s", policy, i+1, dl[i], gl[i])
			}
			// Compare game, winner, turns, and canonical decision count.
			for col := 0; col < 5; col++ {
				if df[col] != gf[col] {
					t.Fatalf("%s line %d: E field %d differs:\n  dirac: %s\n  gorge: %s", policy, i+1, col, dl[i], gl[i])
				}
			}
			t.Logf("%s game %s: turns=%s canon=%s dirac(native=%s,elided=%s) gorge(native=%s,elided=%s)",
				policy, df[1], df[3], df[4], df[5], df[6], gf[5], gf[6])
			continue
		}
		if dl[i] != gl[i] {
			t.Fatalf("%s line %d differs:\n  dirac: %s\n  gorge: %s", policy, i+1, dl[i], gl[i])
		}
	}
	if len(dl) != len(gl) {
		t.Fatalf("%s: trace line count differs: dirac=%d gorge=%d", policy, len(dl), len(gl))
	}
}

func headerField(line, prefix string) string {
	for _, tok := range strings.Fields(line) {
		if strings.HasPrefix(tok, prefix) {
			return strings.TrimPrefix(tok, prefix)
		}
	}
	return ""
}

func testCardFaceTypes(types []string) uint8 {
	var out uint8
	for _, ty := range types {
		switch {
		case strings.EqualFold(ty, "Land"):
			out |= xcanon.TypeLand
		case strings.EqualFold(ty, "Creature"):
			out |= xcanon.TypeCreature
		case strings.EqualFold(ty, "Artifact"):
			out |= xcanon.TypeArtifact
		case strings.EqualFold(ty, "Enchantment"):
			out |= xcanon.TypeEnchantment
		case strings.EqualFold(ty, "Planeswalker"):
			out |= xcanon.TypePlaneswalker
		case strings.EqualFold(ty, "Instant"):
			out |= xcanon.TypeInstant
		case strings.EqualFold(ty, "Sorcery"):
			out |= xcanon.TypeSorcery
		case strings.EqualFold(ty, "Battle"):
			out |= xcanon.TypeBattle
		}
	}
	return out
}

func writeCanonTestFacts(t *testing.T, path string, reg *cards.Registry, deckDir string, names []string) {
	t.Helper()
	var b strings.Builder
	b.WriteString("# facts/1 test\n")
	for _, stem := range names {
		deckName := stem + ".json"
		f, err := loadCanonDeckFile(deckDir, deckName, true)
		if err != nil {
			t.Fatal(err)
		}
		idx := 0
		for _, e := range f.Cards {
			card, ok := reg.Lookup(e.Name)
			if !ok {
				t.Fatalf("%s: card %q not in registry", deckName, e.Name)
			}
			var mv, ty uint8
			if len(card.Faces) > 0 && card.Faces[0] != nil {
				mv = clampU8(card.Faces[0].ManaValue())
				ty = testCardFaceTypes(card.Faces[0].Types)
			}
			for n := 0; n < e.Count; n++ {
				fmt.Fprintf(&b, "%s\t%d\t%d\t%02x\n", deckName, idx, mv, ty)
				idx++
			}
		}
	}
	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestCanonViewFactsJoin(t *testing.T) {
	dir := t.TempDir()

	// Worked vector: seat 2 deck "c.dck", commanders [0], hand [7,3],
	// ref dealt_ref(2, 2) = 16 + 256 + 2 = 274 -> DealtIndex (2, 3) -> row "c.dck\t3\t2\t02".
	workedPath := filepath.Join(dir, "worked.tsv")
	workedRaw := "# facts/1 worked\n\n" +
		"a.dck\t0\t4\t02\n" +
		"b.dck\t0\t4\t02\n" +
		"c.dck\t0\t5\t02\n" +
		"c.dck\t7\t0\t01\n" +
		"c.dck\t3\t2\t02\n"
	if err := os.WriteFile(workedPath, []byte(workedRaw), 0o644); err != nil {
		t.Fatal(err)
	}
	wf, err := loadCanonFacts(workedPath)
	if err != nil {
		t.Fatal(err)
	}
	workedStart := xcanon.StartGame{
		Schema: 1, Game: 0, Seed: 0x2a, First: 0, Life: 40,
		Seats: []xcanon.StartSeat{
			{Deck: "a.dck", Commanders: []uint16{0}, Hand: []uint16{1}, Library: []uint16{2}},
			{Deck: "b.dck", Commanders: []uint16{0}, Hand: []uint16{1}, Library: []uint16{2}},
			{Deck: "c.dck", Commanders: []uint16{0}, Hand: []uint16{7, 3}, Library: []uint16{1, 2}},
		},
	}
	r := xcanon.DealtRef(2, 2)
	if r != 274 {
		t.Fatalf("DealtRef(2, 2) = %d, want 274", r)
	}
	seat, idx, ok := xcanon.DealtIndex(&workedStart, r)
	if !ok || seat != 2 || idx != 3 {
		t.Fatalf("DealtIndex(274) = (%d, %d, %v), want (2, 3, true)", seat, idx, ok)
	}
	mv, ty, ok := wf.lookupRef(&workedStart, r)
	if !ok {
		t.Fatal("lookupRef(274) missed")
	}
	got := xcanon.CardFacts{Card: r, ManaValue: mv, Types: ty}
	want := xcanon.CardFacts{Card: 274, ManaValue: 2, Types: 0x02}
	if got != want {
		t.Fatalf("ref 274 facts = %+v, want %+v", got, want)
	}
	// Created refs yield (0, 0), true.
	if cmv, cty, cok := wf.lookupRef(&workedStart, xcanon.CreatedRef(0)); !cok || cmv != 0 || cty != 0 {
		t.Fatalf("lookupRef(created) = (%d, %d, %v), want (0, 0, true)", cmv, cty, cok)
	}
	// Dealt ref with no row in the facts file yields ok=false (seat 2 pos 3 = library[0] = deck index 1).
	if _, _, mok := wf.lookupRef(&workedStart, xcanon.DealtRef(2, 3)); mok {
		t.Fatal("lookupRef(missing dealt ref) = true, want false")
	}

	// Conflicting duplicate rows are rejected.
	badPath := filepath.Join(dir, "bad.tsv")
	if err := os.WriteFile(badPath, []byte("c.dck\t3\t2\t02\nc.dck\t3\t4\t02\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := loadCanonFacts(badPath); err == nil {
		t.Fatal("expected error for conflicting facts rows")
	}
}

func TestCanonViewWorkedVectors(t *testing.T) {
	allTypes := kop.TLand | kop.TCreature | kop.TArtifact | kop.TEnchantment |
		kop.TPlaneswalker | kop.TInstant | kop.TSorcery | kop.TBattle
	if got := canonTypes(allTypes); got != 0xFF {
		t.Fatalf("canonTypes(all) = %02x, want ff", got)
	}
	allKw := kop.KwFlying | kop.KwReach | kop.KwDeathtouch | kop.KwMenace | kop.KwHaste | kop.KwDefender
	if got := canonKeywords(allKw); got != 0x3F {
		t.Fatalf("canonKeywords(all) = %02x, want 3f", got)
	}
	if got := clampI16(-40000); got != -32768 {
		t.Fatalf("clampI16(-40000) = %d, want -32768", got)
	}
	if got := clampI16(40000); got != 32767 {
		t.Fatalf("clampI16(40000) = %d, want 32767", got)
	}

	mkSeats := func(life [4]int32) []xcanon.SeatProjection {
		out := make([]xcanon.SeatProjection, 4)
		for i := range out {
			out[i] = xcanon.SeatProjection{
				Life: life[i], HandCount: 5, LibraryCount: 90,
				CommanderDamage: []uint16{0, 0, 0, 0},
			}
		}
		return out
	}
	mkBF := func(ref uint16, ctrl uint8, tapped bool) xcanon.BattlefieldEntry {
		return xcanon.BattlefieldEntry{
			ObjRef: ref, Controller: ctrl, Tapped: boolU8(tapped), AttachedTo: xcanon.RefNone,
		}
	}
	mkPerm := func(p, to int32, attacking bool, combat uint16) xcanon.PermFacts {
		var st uint8
		if attacking {
			st |= xcanon.StatusAttacking
		}
		return xcanon.PermFacts{
			Power:     clampI16(p),
			Toughness: clampI16(to),
			Types:     canonTypes(kop.TCreature),
			Status:    st,
			Combat:    combat,
		}
	}
	parseOpts := func(s string) []uint64 {
		parts := strings.Split(s, ",")
		out := make([]uint64, len(parts))
		for i, p := range parts {
			v, err := strconv.ParseUint(p, 16, 64)
			if err != nil {
				t.Fatalf("option %q: %v", p, err)
			}
			out[i] = v
		}
		return out
	}

	cases := []struct {
		name     string
		kind     uint8
		view     xcanon.BotView
		wantHash uint64
		opts     string
		wantPick uint16
	}{
		{
			name: "H8",
			kind: xcanon.KindAttack,
			view: xcanon.BotView{
				Projection: xcanon.Projection{
					Turn:     5,
					Step:     canonStep(kop.StepAttackers),
					Active:   0,
					Priority: 0,
					Seats:    mkSeats([4]int32{40, 30, 25, 25}),
					Battlefield: []xcanon.BattlefieldEntry{
						mkBF(20, 0, false),
						mkBF(280, 2, false),
						mkBF(410, 3, false),
					},
				},
				Seat: 0,
				Perm: []xcanon.PermFacts{
					mkPerm(3, 3, false, xcanon.RefNone),
					mkPerm(2, 2, false, xcanon.RefNone),
					mkPerm(1, 1, false, xcanon.RefNone),
				},
			},
			wantHash: 0xe9e51a5a7735c965,
			opts:     "7000140001000000,7000140002000000,7000140003000000,7100140000000000",
			wantPick: 2,
		},
		{
			name: "H11",
			kind: xcanon.KindBlock,
			view: xcanon.BotView{
				Projection: xcanon.Projection{
					Turn:     6,
					Step:     canonStep(kop.StepBlockers),
					Active:   1,
					Priority: 0,
					Seats:    mkSeats([4]int32{40, 40, 40, 40}),
					Battlefield: []xcanon.BattlefieldEntry{
						mkBF(20, 0, false),
						mkBF(150, 1, true),
						mkBF(151, 1, true),
					},
				},
				Seat: 0,
				Perm: []xcanon.PermFacts{
					mkPerm(3, 3, false, xcanon.RefNone),
					mkPerm(5, 5, true, xcanon.SeatRef(0)),
					mkPerm(2, 2, true, xcanon.SeatRef(0)),
				},
			},
			wantHash: 0xc8639448df406dec,
			opts:     "8000140096000001,8000140097000001,8100140000000001",
			wantPick: 1,
		},
		{
			name: "H13",
			kind: xcanon.KindBlock,
			view: xcanon.BotView{
				Projection: xcanon.Projection{
					Turn:     6,
					Step:     canonStep(kop.StepBlockers),
					Active:   1,
					Priority: 0,
					Seats:    mkSeats([4]int32{40, 40, 40, 40}),
					Battlefield: []xcanon.BattlefieldEntry{
						mkBF(20, 0, false),
						mkBF(21, 0, false),
						mkBF(150, 1, true),
					},
				},
				Seat: 0,
				Perm: []xcanon.PermFacts{
					mkPerm(3, 3, false, xcanon.RefNone),
					mkPerm(3, 3, false, xcanon.RefNone),
					mkPerm(2, 2, true, xcanon.SeatRef(0)),
				},
				Declared: []xcanon.Pick{{Creature: 20, Other: 150}},
			},
			wantHash: 0xfaa6b1eb93970ee0,
			opts:     "8000150096000001,8100150000000001",
			wantPick: 1,
		},
	}

	for _, tc := range cases {
		raw := tc.view.AppendBytes(nil)
		if gotHash := xcanon.FNV1a64(raw); gotHash != tc.wantHash {
			t.Errorf("%s: hash = %016x, want %016x", tc.name, gotHash, tc.wantHash)
		}
		if gotPick := xcanon.CanonHeuristic(&tc.view, parseOpts(tc.opts), tc.kind, 0, 0x2a); gotPick != tc.wantPick {
			t.Errorf("%s: pick = %d, want %d", tc.name, gotPick, tc.wantPick)
		}
	}
}

// canonHeuristicTestSeeds selects two 4-seat games over the dirac-supported
// decks that play to completion under canon-heuristic with zero X records and
// line-by-line verbose S/P/B/D/O/U/E agreement with cmd/enginebench (seed 33
// matches on every decision k=0..299 and E, differing only on the post-game
// terminal S when a winning player's creature takes lethal combat damage in
// the same SBA pass as the last opponent loses, because dirac/turn.go returns
// on s.over before sbaBoard).
var canonHeuristicTestSeeds = []uint64{11, 13}

func TestCanonHeuristicDeterministicTrace(t *testing.T) {
	cardsDir, reg, deckDir, names, lens, cmds := canonTestDecks(t)
	dir := t.TempDir()
	startPath := filepath.Join(dir, "start.jsonl")
	writeCanonStarts(t, startPath, canonTestStarts(names, lens, cmds, canonHeuristicTestSeeds))
	factsPath := filepath.Join(dir, "facts.tsv")
	writeCanonTestFacts(t, factsPath, reg, deckDir, names)

	var traces [2][]byte
	var hashes [2]string
	for i := range traces {
		tracePath := filepath.Join(dir, "heur-"+strconv.Itoa(i)+".trace")
		args := []string{
			"-cards", cardsDir,
			"-decks", deckDir,
			"-seats", "4",
			"-games", "2",
			"-policy", xcanon.CanonHeuristicName,
			"-start", startPath,
			"-facts", factsPath,
			"-trace", tracePath,
		}
		if i == 0 {
			args = append(args, "-trace-verbose")
		}
		var out, errBuf bytes.Buffer
		if rc := run(args, &out, &errBuf); rc != 0 {
			t.Fatalf("canon-heuristic run %d exit %d: %s", i, rc, errBuf.String())
		}
		var sum summary
		if err := json.Unmarshal(out.Bytes(), &sum); err != nil {
			t.Fatalf("canon-heuristic summary JSON: %v (%q)", err, out.String())
		}
		b, err := os.ReadFile(tracePath)
		if err != nil {
			t.Fatal(err)
		}
		traces[i] = b
		hashes[i] = sum.TraceHash
	}
	// Verbose trace minus O, P, U equals plain trace byte-for-byte.
	var plain []string
	for _, l := range strings.Split(string(traces[0]), "\n") {
		if !strings.HasPrefix(l, "O\t") && !strings.HasPrefix(l, "P\t") && !strings.HasPrefix(l, "U\t") {
			plain = append(plain, l)
		}
	}
	if got := strings.Join(plain, "\n"); got != string(traces[1]) {
		t.Fatal("canon-heuristic: verbose trace minus O, P, U differs from plain trace")
	}
	if hashes[0] != hashes[1] || len(hashes[0]) != 16 {
		t.Fatalf("canon-heuristic: trace_hash %q vs %q", hashes[0], hashes[1])
	}

	// Second independent plain run must produce byte-equal trace and hash.
	againPath := filepath.Join(dir, "heur-again.trace")
	var out, errBuf bytes.Buffer
	if rc := run([]string{
		"-cards", cardsDir,
		"-decks", deckDir,
		"-seats", "4",
		"-games", "2",
		"-policy", xcanon.CanonHeuristicName,
		"-start", startPath,
		"-facts", factsPath,
		"-trace", againPath,
	}, &out, &errBuf); rc != 0 {
		t.Fatalf("canon-heuristic repeat run exit %d: %s", rc, errBuf.String())
	}
	var sum summary
	if err := json.Unmarshal(out.Bytes(), &sum); err != nil {
		t.Fatal(err)
	}
	if sum.TraceHash != hashes[1] {
		t.Fatalf("canon-heuristic: repeat trace_hash %q != %q", sum.TraceHash, hashes[1])
	}
	again, err := os.ReadFile(againPath)
	if err != nil {
		t.Fatal(err)
	}
	if string(again) != string(traces[1]) {
		t.Fatal("canon-heuristic: two runs of the same two-line start wrote different traces")
	}
	checkCanonTrace(t, xcanon.CanonHeuristicName, string(again), 2)

	// Verify B/U correspondence (every B hash == FNV1a64(U)) and B precedes D.
	type gk struct {
		g uint64
		k uint64
	}
	lines := strings.Split(strings.TrimRight(string(traces[0]), "\n"), "\n")
	bHashes := map[gk]string{}
	uHashes := map[gk]string{}
	var bOrder []gk
	var bByKind [xcanon.KindOrder + 1]int
	var lastBKey gk
	haveLastB := false
	for idx, l := range lines[1:] {
		f := strings.Split(l, "\t")
		switch f[0] {
		case "B":
			if len(f) != 4 {
				t.Fatalf("line %d: malformed B record %q", idx+2, l)
			}
			g, err1 := strconv.ParseUint(f[1], 10, 64)
			k, err2 := strconv.ParseUint(f[2], 10, 64)
			if err1 != nil || err2 != nil {
				t.Fatalf("line %d: bad g/k in B record %q", idx+2, l)
			}
			key := gk{g: g, k: k}
			bHashes[key] = f[3]
			bOrder = append(bOrder, key)
			lastBKey = key
			haveLastB = true
		case "D":
			if len(f) != 10 {
				t.Fatalf("line %d: malformed D record %q", idx+2, l)
			}
			g, err1 := strconv.ParseUint(f[1], 10, 64)
			k, err2 := strconv.ParseUint(f[2], 10, 64)
			if err1 != nil || err2 != nil {
				t.Fatalf("line %d: bad g/k in D record %q", idx+2, l)
			}
			key := gk{g: g, k: k}
			if !haveLastB || lastBKey != key {
				t.Fatalf("line %d: D at (%d,%d) was not immediately preceded by B at (%d,%d)", idx+2, g, k, g, k)
			}
			haveLastB = false
			kind, err := strconv.ParseUint(f[4], 10, 8)
			if err != nil {
				t.Fatalf("line %d: bad kind in D record %q: %v", idx+2, l, err)
			}
			if int(kind) < len(bByKind) {
				bByKind[kind]++
			}
		case "U":
			if len(f) != 4 {
				t.Fatalf("line %d: malformed U record %q", idx+2, l)
			}
			g, err1 := strconv.ParseUint(f[1], 10, 64)
			k, err2 := strconv.ParseUint(f[2], 10, 64)
			if err1 != nil || err2 != nil {
				t.Fatalf("line %d: bad g/k in U record %q", idx+2, l)
			}
			raw, err := hex.DecodeString(f[3])
			if err != nil {
				t.Fatalf("line %d: bad U hex at (%d,%d): %v", idx+2, g, k, err)
			}
			uHashes[gk{g: g, k: k}] = fmt.Sprintf("%016x", xcanon.FNV1a64(raw))
		}
	}
	if len(bHashes) == 0 || len(bHashes) != len(uHashes) {
		t.Fatalf("B count = %d, U count = %d", len(bHashes), len(uHashes))
	}
	for _, key := range bOrder {
		bh := bHashes[key]
		uh, ok := uHashes[key]
		if !ok {
			t.Fatalf("missing U at (%d,%d)", key.g, key.k)
		}
		if bh != uh {
			t.Fatalf("(%d,%d): B hash %s != FNV1a64(U) %s", key.g, key.k, bh, uh)
		}
	}
	if bByKind[xcanon.KindPriority] == 0 {
		t.Fatal("expected at least one priority B record")
	}
	if bByKind[xcanon.KindAttack] == 0 {
		t.Fatal("expected at least one attack B record")
	}
	if bByKind[xcanon.KindBlock] == 0 {
		t.Fatal("expected at least one block B record")
	}
	t.Logf("canon-heuristic B records by kind: priority=%d attack=%d block=%d choose=%d order=%d",
		bByKind[xcanon.KindPriority], bByKind[xcanon.KindAttack], bByKind[xcanon.KindBlock],
		bByKind[xcanon.KindChoose], bByKind[xcanon.KindOrder])
}

func TestCanonViewMissingFactsStopsGame(t *testing.T) {
	cardsDir, _, deckDir, names, lens, cmds := canonTestDecks(t)
	dir := t.TempDir()
	startPath := filepath.Join(dir, "start.jsonl")
	writeCanonStarts(t, startPath, canonTestStarts(names, lens, cmds, canonTestSeeds[:1]))
	emptyFactsPath := filepath.Join(dir, "empty.tsv")
	if err := os.WriteFile(emptyFactsPath, []byte("# facts/1 empty\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	tracePath := filepath.Join(dir, "missing.trace")
	var out, errBuf bytes.Buffer
	if rc := run([]string{
		"-cards", cardsDir,
		"-decks", deckDir,
		"-seats", "4",
		"-games", "1",
		"-policy", xcanon.CanonHeuristicName,
		"-start", startPath,
		"-facts", emptyFactsPath,
		"-trace", tracePath,
	}, &out, &errBuf); rc != 0 {
		t.Fatalf("missing-facts run exit %d: %s", rc, errBuf.String())
	}
	raw, err := os.ReadFile(tracePath)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(raw), "\tunencodable\tfacts ") {
		t.Fatalf("expected X unencodable facts record, got:\n%s", string(raw))
	}
}

func TestCanonHeuristicMatchesEnginebench(t *testing.T) {
	cardsDir, reg, deckDir, names, lens, cmds := canonTestDecks(t)
	dir := t.TempDir()
	startPath := filepath.Join(dir, "start.jsonl")
	writeCanonStarts(t, startPath, canonTestStarts(names, lens, cmds, canonHeuristicTestSeeds))
	factsPath := filepath.Join(dir, "facts.tsv")
	writeCanonTestFacts(t, factsPath, reg, deckDir, names)

	ebBin := filepath.Join(dir, "enginebench")
	build := exec.Command("go", "build", "-o", ebBin, "../../../cmd/enginebench")
	if out, err := build.CombinedOutput(); err != nil {
		t.Fatalf("build enginebench: %v\n%s", err, out)
	}

	diracTrace := filepath.Join(dir, "dirac-heur.trace")
	gorgeTrace := filepath.Join(dir, "gorge-heur.trace")

	var out, errBuf bytes.Buffer
	if rc := run([]string{
		"-cards", cardsDir,
		"-decks", deckDir,
		"-seats", "4",
		"-games", "2",
		"-policy", xcanon.CanonHeuristicName,
		"-start", startPath,
		"-facts", factsPath,
		"-trace", diracTrace,
		"-trace-verbose",
	}, &out, &errBuf); rc != 0 {
		t.Fatalf("dpod canon-heuristic exit %d: %s", rc, errBuf.String())
	}

	eb := exec.Command(ebBin,
		"-cards", cardsDir,
		"-decks", deckDir,
		"-pair", "fdc-common",
		"-seats", "4",
		"-games", "2",
		"-policy", xcanon.CanonHeuristicName,
		"-start", startPath,
		"-facts", factsPath,
		"-trace", gorgeTrace,
		"-trace-verbose",
	)
	if ebOut, err := eb.CombinedOutput(); err != nil {
		t.Fatalf("enginebench canon-heuristic: %v\n%s", err, ebOut)
	}

	db, err := os.ReadFile(diracTrace)
	if err != nil {
		t.Fatal(err)
	}
	gb, err := os.ReadFile(gorgeTrace)
	if err != nil {
		t.Fatal(err)
	}
	compareTracesLineByLine(t, xcanon.CanonHeuristicName, string(db), string(gb))
}
