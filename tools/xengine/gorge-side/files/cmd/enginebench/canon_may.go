// The resolution "you may" of the canonical-policy row (CR 608.2d; a free cast
// CR 601.2, 118.9): the contract's one form for it is YES / NO, as gaussian
// poses it (issue #3116).
//
// Gorge poses some of these as an optional one-option pick: a resolving Play
// effect (cast an exiled card or a card in hand without paying, play a hideaway
// card) is a "modes" ask of ResumeKind "play", and a resolving Dig that may put
// the one card it can take onto a zone is a choose ask of ResumeKind "dig",
// both with Min 0 and exactly one option. Left as a pick that is MODE 0 / DONE
// (or PICK / DONE), which the leader never offers. The mapping is narrow: a
// pick of several objects, a mandatory ask, a modal ask and a dig that
// repositions the card within the library keep their forms.
package main

import (
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

// resolutionMay reports whether d is one resolving effect's optional,
// one-option "you may" pick.
func resolutionMay(d *decision.Decision) bool {
	if d.Min != 0 || d.Max != 1 || len(d.Options) != 1 || d.Source == 0 || d.Options[0].Obj == 0 {
		return false
	}
	switch {
	case d.Kind == decision.KModes && d.ResumeKind == "play":
		return true
	case d.Kind == decision.KChoose && d.ResumeKind == "dig" && d.Options[0].Kind == "dig":
		// A dig onto the library (put it on the bottom) is a placement, not a
		// "may put it onto" a zone.
		return d.ResumeSA != nil && d.ResumeSA.Params["DestinationZone"] != "Library"
	}
	return false
}

// mayYesNo poses the one-option pick as YES / NO: YES picks the option, NO
// declines (the empty answer).
func (c *canonGame) mayYesNo(d *decision.Decision) {
	cands := []cand{
		{code: xcanon.Pack(xcanon.ActYes, 0, 0, 0, 0), idx: 0},
		{code: xcanon.Pack(xcanon.ActNo, 0, 0, 0, 0), idx: -1},
	}
	ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d), cands)
	if !ok {
		return
	}
	if ch.idx < 0 {
		c.choose(d)
		return
	}
	c.choose(d, ch.idx)
}
