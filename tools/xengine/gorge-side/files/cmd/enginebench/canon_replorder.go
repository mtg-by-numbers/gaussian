// The CR 616.1 replacement-order choice as the contract's REPLACE decision
// (gaussian crates/gx-oracle/src/canon.rs "Replacement order").
package main

import (
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

// replacementOrder poses gorge's KReplacement order ask: one ActReplace per
// applicable effect, its source permanent in A (its owner in Flags) and the
// event's affected object or player in B. gorge parks the event and names
// its object in Source (a damaged permanent, a moving card, an entering
// permanent); an event with no object affects the asking player, who
// chooses (CR 616.1). Purpose is 0. An option of another kind (a mana
// colour, an optional effect's apply or decline) or two effects of one
// source have no canonical form and stop the game.
func (c *canonGame) replacementOrder(d *decision.Decision) {
	c.ctxAct, c.ctxSrc = 0, 0
	affected := xcanon.SeatRef(uint8(d.Player))
	if d.Source != 0 {
		affected = c.ref(d.Source)
	}
	cands := make([]cand, 0, len(d.Options))
	seen := make(map[uint16]bool, len(d.Options))
	for i := range d.Options {
		o := &d.Options[i]
		if o.Kind != "replacement" || o.Obj == 0 {
			c.unencodable("replacement decision with an option of kind %q", o.Kind)
			return
		}
		a := c.ref(o.Obj)
		if seen[a] {
			c.unencodable("replacement order: two effects of one source")
			return
		}
		seen[a] = true
		cands = append(cands, cand{code: xcanon.Pack(xcanon.ActReplace, a, affected, 0, c.ownerFlags(o.Obj)), idx: i})
	}
	if ch, ok := c.pose(d, xcanon.KindReplace, 0, cands); ok {
		c.choose(d, ch.idx)
	}
}
