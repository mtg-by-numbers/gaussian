package xcanon

import (
	"fmt"
	"strconv"
)

// Trace record formats (TSV, one record per line), a port of
// crates/gx-oracle/src/trace.rs. Hashes and canonical actions are always 16
// lowercase hex digits. Every Append function appends one record WITHOUT a
// trailing newline.
//
//	# engine=<e> commit=<c> policy=<p> view=<masked|clairvoyant> start=<sha256> seats=<N>
//	D g k seat kind purpose n options-hash chosen action
//	S g k projection-hash
//	E g winner turns canonical-decisions native-decisions elided
//	X g k class detail          (class: chance, stall, unencodable, error, panic)
//	O g k action,action,...     (verbose: sorted options)
//	P g k projection-bytes-hex  (verbose: raw projection bytes)
//	B g k view-hash             (bot view hash, before the D it informed)
//	U g k view-bytes-hex        (verbose: raw bot view bytes)

// Exception classes of an X record.
const (
	ClassChance      = "chance"
	ClassStall       = "stall"
	ClassUnencodable = "unencodable"
	ClassError       = "error"
	ClassPanic       = "panic"
)

// panicDetailLimit bounds a recovered panic's X detail, in bytes, so a huge
// panic value cannot bloat a trace.
const panicDetailLimit = 200

// PanicDetail is the X detail of a recovered panic: the turn it ended and the
// recovered value, truncated to panicDetailLimit bytes.
func PanicDetail(turn uint32, value any) string {
	s := fmt.Sprintf("panic at turn %d: %v", turn, value)
	if len(s) > panicDetailLimit {
		s = s[:panicDetailLimit]
	}
	return s
}

// View modes of a trace header.
const (
	ViewMasked      = "masked"
	ViewClairvoyant = "clairvoyant"
)

// Header is the trace header line.
type Header struct {
	Engine string
	Commit string
	Policy string
	View   string
	Start  string
	Seats  int
}

// DecisionRec is the canonical decision record (D).
type DecisionRec struct {
	Game        uint32
	K           uint32
	Seat        uint8
	Kind        uint8
	Purpose     uint64
	N           uint16
	OptionsHash uint64
	Chosen      uint16
	Action      uint64
}

// SyncRec is the sync-point projection hash record (S).
type SyncRec struct {
	Game           uint32
	K              uint32
	ProjectionHash uint64
}

// EndRec is the game-end summary record (E). Winner is -1 for a draw or no
// winner, else 0..7.
type EndRec struct {
	Game               uint32
	Winner             int8
	Turns              uint32
	CanonicalDecisions uint32
	NativeDecisions    uint32
	Elided             uint32
}

func appendHex16(dst []byte, v uint64) []byte {
	s := strconv.FormatUint(v, 16)
	for i := len(s); i < 16; i++ {
		dst = append(dst, '0')
	}
	return append(dst, s...)
}

func appendUint(dst []byte, v uint64) []byte { return strconv.AppendUint(dst, v, 10) }

// AppendHeader appends the header record.
func AppendHeader(dst []byte, h Header) []byte {
	dst = append(dst, "# engine="...)
	dst = append(dst, h.Engine...)
	dst = append(dst, " commit="...)
	dst = append(dst, h.Commit...)
	dst = append(dst, " policy="...)
	dst = append(dst, h.Policy...)
	dst = append(dst, " view="...)
	dst = append(dst, h.View...)
	dst = append(dst, " start="...)
	dst = append(dst, h.Start...)
	dst = append(dst, " seats="...)
	return strconv.AppendInt(dst, int64(h.Seats), 10)
}

// AppendDecision appends a D record.
func AppendDecision(dst []byte, r DecisionRec) []byte {
	dst = append(dst, "D\t"...)
	dst = appendUint(dst, uint64(r.Game))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.K))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.Seat))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.Kind))
	dst = append(dst, '\t')
	dst = appendHex16(dst, r.Purpose)
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.N))
	dst = append(dst, '\t')
	dst = appendHex16(dst, r.OptionsHash)
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.Chosen))
	dst = append(dst, '\t')
	return appendHex16(dst, r.Action)
}

// AppendSync appends an S record.
func AppendSync(dst []byte, r SyncRec) []byte {
	dst = append(dst, "S\t"...)
	dst = appendUint(dst, uint64(r.Game))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.K))
	dst = append(dst, '\t')
	return appendHex16(dst, r.ProjectionHash)
}

// AppendEnd appends an E record.
func AppendEnd(dst []byte, r EndRec) []byte {
	dst = append(dst, "E\t"...)
	dst = appendUint(dst, uint64(r.Game))
	dst = append(dst, '\t')
	dst = strconv.AppendInt(dst, int64(r.Winner), 10)
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.Turns))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.CanonicalDecisions))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(r.NativeDecisions))
	dst = append(dst, '\t')
	return appendUint(dst, uint64(r.Elided))
}

// AppendException appends an X record. detail must not contain a tab or
// newline; AppendException replaces any with a space.
func AppendException(dst []byte, game, k uint32, class, detail string) []byte {
	dst = append(dst, "X\t"...)
	dst = appendUint(dst, uint64(game))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(k))
	dst = append(dst, '\t')
	dst = append(dst, class...)
	dst = append(dst, '\t')
	for i := 0; i < len(detail); i++ {
		c := detail[i]
		if c == '\t' || c == '\n' || c == '\r' {
			c = ' '
		}
		dst = append(dst, c)
	}
	return dst
}

// AppendOptions appends an O record (verbose).
func AppendOptions(dst []byte, game, k uint32, options []uint64) []byte {
	dst = append(dst, "O\t"...)
	dst = appendUint(dst, uint64(game))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(k))
	dst = append(dst, '\t')
	for i, o := range options {
		if i > 0 {
			dst = append(dst, ',')
		}
		dst = appendHex16(dst, o)
	}
	return dst
}

// AppendProjectionBytes appends a P record (verbose).
func AppendProjectionBytes(dst []byte, game, k uint32, b []byte) []byte {
	const digits = "0123456789abcdef"
	dst = append(dst, "P\t"...)
	dst = appendUint(dst, uint64(game))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(k))
	dst = append(dst, '\t')
	for _, c := range b {
		dst = append(dst, digits[c>>4], digits[c&0x0F])
	}
	return dst
}

// AppendBotView appends a B record (bot view hash, never part of the rolling
// digest).
func AppendBotView(dst []byte, game, k uint32, viewHash uint64) []byte {
	dst = append(dst, "B\t"...)
	dst = appendUint(dst, uint64(game))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(k))
	dst = append(dst, '\t')
	return appendHex16(dst, viewHash)
}

// AppendViewBytes appends a U record (verbose raw bot view bytes, never part
// of the rolling digest).
func AppendViewBytes(dst []byte, game, k uint32, b []byte) []byte {
	const digits = "0123456789abcdef"
	dst = append(dst, "U\t"...)
	dst = appendUint(dst, uint64(game))
	dst = append(dst, '\t')
	dst = appendUint(dst, uint64(k))
	dst = append(dst, '\t')
	for _, c := range b {
		dst = append(dst, digits[c>>4], digits[c&0x0F])
	}
	return dst
}

// IsDigestLine reports whether line is a D, S or E record, the records a
// game's perf-mode rolling digest hashes.
func IsDigestLine(line []byte) bool {
	return len(line) >= 2 && line[1] == '\t' && (line[0] == 'D' || line[0] == 'S' || line[0] == 'E')
}
