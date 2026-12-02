// Tests for the canonical-policy row of cmd/enginebench: canonical start
// lines load, and a short game from a two-line start plays to its end twice
// with byte-equal traces.
//
// NOTE: Numbers collected on a loaded machine are not valid benchmark results.
// Measure only on an idle machine through scripts/perf-compare.sh.
package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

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
