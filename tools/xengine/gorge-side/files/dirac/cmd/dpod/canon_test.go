// Tests for dirac/cmd/dpod's canonical-policy adapter: canonical start
// loading, byte-equal deterministic traces, and line-by-line agreement with
// cmd/enginebench on the same two-line start fixture.
//
// NOTE: Numbers collected on a loaded machine are not valid benchmark results.
// Measure only on an idle machine through scripts/perf-compare.sh.
package main

import (
	"bytes"
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"github.com/adams-shaun/gorge/dirac/cardset"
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
