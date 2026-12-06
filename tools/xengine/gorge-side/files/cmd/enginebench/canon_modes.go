// The canonical MODE ordinal of a modal ask: a mode's printed position.
package main

import (
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/effects"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

// modeOrdinal is the contract's MODE x for a KModes option: the mode's
// ordinal in the ability's printed mode list (CR 700.2). gorge numbers a
// filtered ask densely (a "choose one that hasn't been chosen" restriction,
// CR 700.2, and a mode with no legal target, CR 700.2a, drop out of
// Decision.ResumeModes), so option Index is a position in the eligible list,
// not the printed one. The ask's ResumeModes and ResumeSA map it back; an ask
// without them (or a name not found) keeps Index, which is then the printed
// ordinal already.
func modeOrdinal(d *decision.Decision, o *decision.Option) int {
	if d.ResumeKind != "modes" || d.ResumeSA == nil || o.Index < 0 || o.Index >= len(d.ResumeModes) {
		return o.Index
	}
	name := d.ResumeModes[o.Index]
	for i, m := range effects.CharmOf(d.ResumeSA).Modes {
		if m == name {
			return i
		}
	}
	return o.Index
}

// wardElection reports whether a KModes ask is a ward trigger's "counter it
// unless that player pays" election (CR 702.21a, 118.12). gorge poses it as an
// "unless_pay" modes ask with no source and two options that name no object;
// the generic "unless" ask names its source. The contract poses it as UNLESS,
// as gaussian does (its ward routine marks the ask UNLESS).
func wardElection(d *decision.Decision) bool {
	if d.ResumeKind != "unless_pay" || d.Source != 0 || len(d.Options) == 0 {
		return false
	}
	for i := range d.Options {
		o := &d.Options[i]
		if o.Obj != 0 || (o.Mode != decision.ModeUnlessPay && o.Mode != decision.ModeUnlessDecline) {
			return false
		}
	}
	return true
}

// unlessModes poses a ward election as UNLESS: PAY for the pay option and
// DECLINE for the other, purpose 0.
func (c *canonGame) unlessModes(d *decision.Decision) {
	var cands []cand
	for i := range d.Options {
		act := xcanon.ActDecline
		if d.Options[i].Mode == decision.ModeUnlessPay {
			act = xcanon.ActPay
		}
		cands = append(cands, cand{code: xcanon.Pack(act, 0, 0, 0, 0), idx: i})
	}
	if ch, ok := c.pose(d, xcanon.KindUnless, 0, cands); ok {
		c.choose(d, ch.idx)
	}
}
