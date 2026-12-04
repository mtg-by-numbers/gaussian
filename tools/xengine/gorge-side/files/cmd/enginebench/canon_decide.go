// The canonical decisions of the canonical-policy row: how each gorge
// decision becomes canonical options, and how the chosen option answers it
// (see canon.go for the grain rules).
package main

import (
	"fmt"
	"sort"

	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/rules"
	"github.com/adams-shaun/gorge/engine/state"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

func (c *canonGame) unencodable(format string, args ...any) {
	c.stop(xcanon.ClassUnencodable, fmt.Sprintf(format, args...))
}

// handle poses and answers one gorge decision that is not internal.
func (c *canonGame) handle(d *decision.Decision) {
	switch d.Kind {
	case decision.KPriority:
		c.priority(d)
	case decision.KAttackers:
		c.attackers(d)
	case decision.KBlockers:
		c.blockers(d)
	case decision.KMulligan:
		c.mulligan(d)
	case decision.KTriggerOrder:
		c.triggerOrder(d)
	case decision.KCommanderZone:
		c.yesNo(d, "command_zone", "leave")
	case decision.KTriggerOptional:
		c.yesNo(d, "yes", "no")
	case decision.KTarget:
		if d.DivideTotal != 0 {
			c.unencodable("divided target decision")
			return
		}
		c.pickList(d, func(i int) (uint64, bool) {
			o := &d.Options[i]
			if o.Obj == 0 {
				return xcanon.Pack(xcanon.ActTarget, 0, xcanon.SeatRef(uint8(o.Player)), 0, 0), true
			}
			return xcanon.Pack(xcanon.ActTarget, 0, c.ref(o.Obj), 0, c.ownerFlags(o.Obj)), true
		})
	case decision.KModes:
		c.payBeginUnless(d)
		c.pickList(d, func(i int) (uint64, bool) {
			o := &d.Options[i]
			if o.Kind == "discard" {
				return xcanon.Pack(xcanon.ActPick, c.ref(o.Obj), 0, 0, c.ownerFlags(o.Obj)), true
			}
			if o.Index < 0 || o.Index > 0xFFFF {
				return 0, false
			}
			return xcanon.Pack(xcanon.ActMode, 0, 0, uint16(o.Index), 0), true
		})
	case decision.KChoose:
		c.choosing(d)
	case decision.KArrange:
		c.arrange(d)
	default:
		c.unencodable("%s decision has no canonical form", d.Kind)
	}
}

// yesNo poses a two-way ask: the yes option and the no option.
func (c *canonGame) yesNo(d *decision.Decision, yes, no string) {
	var cands []cand
	for i := range d.Options {
		switch d.Options[i].Kind {
		case yes:
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActYes, 0, 0, 0, 0), idx: i})
		case no:
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActNo, 0, 0, 0, 0), idx: i})
		case "trigger_cost_pay_manual":
			// Paying by hand is the manual tap path, never an option.
		default:
			c.unencodable("%s decision with an option of kind %q", d.Kind, d.Options[i].Kind)
			return
		}
	}
	if ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d), cands); ok {
		c.choose(d, ch.idx)
	}
}

// choosing is a KChoose ask, by the kind its options share.
func (c *canonGame) choosing(d *decision.Decision) {
	if len(d.Options) == 0 {
		c.unencodable("choose decision without options")
		return
	}
	switch kind := d.Options[0].Kind; kind {
	case "yes", "no":
		c.yesNo(d, "yes", "no")
	case "trigger_cost_pay", "trigger_cost_decline":
		c.yesNo(d, "trigger_cost_pay", "trigger_cost_decline")
	case "unless", "ordinary":
		// Thirst for Knowledge's "discard two cards unless you discard an
		// artifact card" (CR 701.9b): gorge's election is canonical yes/no,
		// the same pair gaussian's optional payment poses.
		c.yesNo(d, "unless", "ordinary")
	case "division":
		c.division(d)
	case "color", "type", "dungeon", "room":
		// An enumerated value: the ordinal of the option, as a mode.
		c.pickList(d, func(i int) (uint64, bool) {
			o := &d.Options[i]
			if o.Index < 0 || o.Index > 0xFFFF {
				return 0, false
			}
			return xcanon.Pack(xcanon.ActMode, 0, 0, uint16(o.Index), 0), true
		})
	case "x":
		c.pickList(d, func(i int) (uint64, bool) {
			a := d.Options[i].Amount
			if a < 0 || a > 0xFFFF {
				return 0, false
			}
			return xcanon.Pack(xcanon.ActNumber, 0, 0, uint16(a), 0), true
		})
	case "discard", "sacrifice", "exile", "keep", "search", "dig", "hideaway", "hand_move", "tapcost", "clone":
		c.pickList(d, func(i int) (uint64, bool) {
			o := &d.Options[i]
			if o.Obj == 0 {
				return 0, false
			}
			return xcanon.Pack(xcanon.ActPick, c.ref(o.Obj), 0, 0, c.ownerFlags(o.Obj)), true
		})
	default:
		c.unencodable("choose decision of kind %q", kind)
	}
}

// division poses gorge's single per-attacker damage-division ask as the
// canonical per-recipient sequence gaussian uses (CR 510.1c): one NUMBER
// decision per recipient in the order the engine asks, 0..the damage left,
// the last recipient taking the rest (one option, so elided). Gorge offers
// one option per full split, Amount the first recipient's share and the
// options in lexicographic order of the shares; the chosen shares' rank
// names the gorge option.
func (c *canonGame) division(d *decision.Decision) {
	n, total, ok := divisionShape(d)
	if !ok {
		c.unencodable("division decision of %d options has no split shape", len(d.Options))
		return
	}
	rank, ok := c.poseDivision(d, n, total)
	if !ok {
		return
	}
	c.choose(d, rank)
}

// poseDivision poses the canonical per-recipient sequence for n recipients and
// total damage, and returns the lexicographic rank of the chosen split.
func (c *canonGame) poseDivision(d *decision.Decision, n, total int) (int, bool) {
	shares := make([]int, n)
	rem := total
	for i := 0; i < n; i++ {
		lo, hi := 0, rem
		if i == n-1 {
			lo = rem
		}
		cands := make([]cand, 0, hi-lo+1)
		for v := lo; v <= hi; v++ {
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActNumber, 0, 0, uint16(v), 0), idx: v})
		}
		ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d), cands)
		if !ok {
			return 0, false
		}
		shares[i] = ch.idx
		rem -= ch.idx
	}
	return splitRank(shares, total), true
}

// divisionShape recovers a division ask's recipient count and total damage
// from its option list: one option per nonnegative composition of the total,
// the first recipient's share in Amount, so the largest Amount is the total
// and the option count is C(total+n-1, n-1).
func divisionShape(d *decision.Decision) (n, total int, ok bool) {
	for i := range d.Options {
		if a := d.Options[i].Amount; a > total {
			total = a
		}
	}
	if total < 1 {
		return 0, 0, false
	}
	want := len(d.Options)
	for k := 2; ; k++ {
		got := compositionCount(total, k)
		if got == want {
			return k, total, true
		}
		if got > want {
			return 0, 0, false
		}
	}
}

// maxDivisionOptions is the option cap both engines apply to one division ask.
const maxDivisionOptions = 128

// compositionCount is C(p+n-1, n-1): the number of ways p damage divides
// among n recipients, saturating above the engines' option cap.
func compositionCount(p, n int) int {
	if n <= 1 {
		return 1
	}
	if p < 0 {
		return 0
	}
	k := n - 1
	total := p + k
	if k > total-k {
		k = total - k
	}
	res := 1
	for i := 1; i <= k; i++ {
		res = res * (total - k + i) / i
		if res > maxDivisionOptions {
			return maxDivisionOptions + 1
		}
	}
	return res
}

// splitRank is the lexicographic rank of shares among the compositions of
// total, the order both engines enumerate a division's options in.
func splitRank(shares []int, total int) int {
	rank, rem := 0, total
	for i := 0; i < len(shares)-1; i++ {
		for v := 0; v < shares[i]; v++ {
			rank += compositionCount(rem-v, len(shares)-i-1)
		}
		rem -= shares[i]
	}
	return rank
}

// budget tracks the cumulative budgets a decision may carry: MaxSum and
// MaxSum2 over Option.Value and Value2 (an attack tax, a total mana value),
// and PayerLife over the options' life charges.
type budget struct {
	d         *decision.Decision
	sum, sum2 int
	life      int
}

func lifeCharge(o *decision.Option) int { return o.CostLife + 2*o.CostPhyrexian }

func (b *budget) admits(o *decision.Option) bool {
	if b.d.HasBudget() && b.sum+o.Value > b.d.MaxSum {
		return false
	}
	if b.d.HasBudget2() && b.sum2+o.Value2 > b.d.MaxSum2 {
		return false
	}
	return lifeCharge(o) == 0 || b.life+lifeCharge(o) <= int(b.d.PayerLife)
}

func (b *budget) take(o *decision.Option) {
	b.sum += o.Value
	b.sum2 += o.Value2
	b.life += lifeCharge(o)
}

// pickList poses a multi-pick ask as one canonical decision per pick: every
// option not yet taken (and admitted by its exclusivity group), plus done
// once the minimum is met. The picks, in order, answer the gorge decision.
func (c *canonGame) pickList(d *decision.Decision, mk func(i int) (uint64, bool)) {
	limit := d.Max
	if limit <= 0 || limit > len(d.Options) {
		limit = len(d.Options)
	}
	var chosen []int
	taken := make([]bool, len(d.Options))
	var used map[string]int
	bud := budget{d: d}
	for len(chosen) < limit && !c.stopped {
		var cands []cand
		for i := range d.Options {
			o := &d.Options[i]
			if taken[i] || o.Kind == "concede" {
				continue
			}
			if (o.Group != "" && !d.GroupAdmits(used, o.Group)) || !bud.admits(o) {
				continue
			}
			code, ok := mk(i)
			if !ok {
				c.unencodable("%s decision: option %d has no canonical form", d.Kind, i)
				return
			}
			cands = append(cands, cand{code: code, idx: i})
		}
		if len(cands) == 0 {
			break
		}
		if len(chosen) >= d.Min {
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActDone, 0, 0, 0, 0), idx: -1})
		}
		ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d), cands)
		if !ok {
			return
		}
		if ch.idx < 0 {
			break
		}
		taken[ch.idx] = true
		bud.take(&d.Options[ch.idx])
		chosen = append(chosen, ch.idx)
		if g := d.Options[ch.idx].Group; g != "" {
			if used == nil {
				used = map[string]int{}
			}
			used[g]++
		}
	}
	if !c.stopped {
		c.choose(d, chosen...)
	}
}

// arrange poses a scry's or surveil's library-arranging ask (KArrange, pile B
// "bottom" or "graveyard") as the pick list gaussian poses for the same rule
// (CR 701.22a, 701.25a): one CHOOSE decision per pick, every card not yet
// taken as a PICK, plus done once the pile-B minimum is met. A canonical PICK
// names a card that LEAVES the top -- the pile B gaussian's own pick denotes
// (its `scenarios/701/scry-bottoms-the-chosen-cards` and
// `surveil-puts-the-chosen-cards-into-the-graveyard` rows) -- so the gorge
// answer is the complement: pile A, the cards that stay on top, in the order
// gorge offered them (no Rest).
//
// Gorge's Min/Max bound pile A, so the picks' bounds are the mirror image: at
// least n-Max must leave and at most n-Min may. `pickList` cannot be reused:
// its picks ARE the answer and its bounds bound the picks, while here the
// answer is the complement. A full ordering (Min == Max == n, so pile B is
// empty: a full reorder) is not a pick list -- its answer is the
// order of every card -- and neither is any other pile B destination, so both
// stop unencodable with the kind named. Returns the gorge option indices
// answered and false once the game stopped.
func (c *canonGame) arrange(d *decision.Decision) ([]int, bool) {
	n := len(d.Options)
	pile := ""
	for i := range d.Options {
		kind := d.Options[i].Kind
		if i == 0 {
			pile = kind
		} else if kind != pile {
			c.unencodable("arrange decision with pile B kinds %q and %q", pile, kind)
			return nil, false
		}
	}
	if pile != "bottom" && pile != "graveyard" {
		c.unencodable("arrange decision with pile B %q has no canonical form", pile)
		return nil, false
	}
	if n == 0 {
		// Nothing to arrange: no decision (CR 701.22b, an empty library).
		c.choose(d)
		return nil, !c.stopped
	}
	if d.Min >= n {
		c.unencodable("arrange decision with pile B %q and Min == Max == %d is a full order", pile, n)
		return nil, false
	}
	lo, hi := n-d.Max, n-d.Min
	if lo < 0 {
		lo = 0
	}
	if hi > n {
		hi = n
	}
	taken := make([]bool, n)
	picked := 0
	for picked < hi && !c.stopped {
		cands := make([]cand, 0, n-picked+1)
		for i := range d.Options {
			if taken[i] {
				continue
			}
			o := &d.Options[i]
			if o.Obj == 0 {
				c.unencodable("arrange decision: option %d names no card", i)
				return nil, false
			}
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActPick, c.ref(o.Obj), 0, 0, c.ownerFlags(o.Obj)), idx: i})
		}
		if picked >= lo {
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActDone, 0, 0, 0, 0), idx: -1})
		}
		ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d), cands)
		if !ok {
			return nil, false
		}
		if ch.idx < 0 {
			break
		}
		taken[ch.idx] = true
		picked++
	}
	if c.stopped {
		return nil, false
	}
	keep := make([]int, 0, n-picked)
	for i := range d.Options {
		if !taken[i] {
			keep = append(keep, i)
		}
	}
	c.choose(d, keep...)
	return keep, true
}

// triggerOrder places the simultaneous triggers one per decision; the first
// placed is first in gorge's order (and resolves last). A placement's options
// are the triggers not placed yet, so the occurrence number in ORDER's x counts
// over THAT list, per source, from 0: an occurrence is the position among the
// options the decision offers (canon grain rules 3 and 6), which is also how
// gaussian numbers them. Counting over every option of the ask instead would
// skip a value after a placement (three triggers of one source leave 0 and 2,
// not 0 and 1).
func (c *canonGame) triggerOrder(d *decision.Decision) {
	c.ctxAct, c.ctxSrc = 0, 0
	remaining := make([]int, len(d.Options))
	for i := range d.Options {
		remaining[i] = i
	}
	var order []int
	for len(remaining) > 0 && !c.stopped {
		cands := make([]cand, 0, len(remaining))
		occ := make(map[uint16]uint16, len(remaining))
		for _, i := range remaining {
			o := &d.Options[i]
			r := c.ref(o.Obj)
			n := occ[r]
			occ[r] = n + 1
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActOrder, r, 0, n, c.ownerFlags(o.Obj)), idx: i})
		}
		ch, ok := c.pose(d, xcanon.KindOrder, 0, cands)
		if !ok {
			return
		}
		order = append(order, ch.idx)
		for j, i := range remaining {
			if i == ch.idx {
				remaining = append(remaining[:j], remaining[j+1:]...)
				break
			}
		}
	}
	if !c.stopped {
		c.choose(d, order...)
	}
}

func (c *canonGame) mulligan(d *decision.Decision) {
	c.ctxAct, c.ctxSrc = 0, 0
	var cands []cand
	for i := range d.Options {
		switch d.Options[i].Kind {
		case "keep":
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActKeep, 0, 0, 0, 0), idx: i})
		case "mulligan":
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActMulligan, 0, 0, 0, 0), idx: i})
		default:
			c.unencodable("mulligan decision with an option of kind %q", d.Options[i].Kind)
			return
		}
	}
	if ch, ok := c.pose(d, xcanon.KindMulligan, 0, cands); ok {
		c.choose(d, ch.idx)
	}
}

// attackerOptions groups the options of an attack or block declaration by
// creature, in ascending ref.
type creatureOpts struct {
	obj  state.ObjID
	ref  uint16
	opts []int
}

func (c *canonGame) byCreature(d *decision.Decision) []creatureOpts {
	var out []creatureOpts
	at := map[state.ObjID]int{}
	for i := range d.Options {
		o := &d.Options[i]
		if o.Kind == "concede" || o.Obj == 0 {
			continue
		}
		j, ok := at[o.Obj]
		if !ok {
			j = len(out)
			at[o.Obj] = j
			out = append(out, creatureOpts{obj: o.Obj, ref: c.ref(o.Obj)})
		}
		out[j].opts = append(out[j].opts, i)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].ref < out[j].ref })
	return out
}

// attackers asks one creature at a time: attack a defender, or not.
func (c *canonGame) attackers(d *decision.Decision) {
	c.ctxAct, c.ctxSrc = 0, 0
	c.declCached = false
	defer func() { c.declCached = false }()
	var picks []int
	var declared []xcanon.Pick
	var used map[string]int
	bud := budget{d: d}
	for _, cr := range c.byCreature(d) {
		var cands []cand
		required := false
		for _, i := range cr.opts {
			o := &d.Options[i]
			required = required || o.Required
			if (d.Max > 0 && len(picks) >= d.Max) || (o.Group != "" && !d.GroupAdmits(used, o.Group)) || !bud.admits(o) {
				continue
			}
			def, flags := xcanon.SeatRef(uint8(o.Player)), uint8(0)
			if o.Battle != 0 {
				def, flags = c.ref(o.Battle), c.ownerFlags(o.Battle)
			}
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActAttack, cr.ref, def, 0, flags), idx: i})
		}
		if !required || len(cands) == 0 {
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActNoAttack, cr.ref, 0, 0, 0), idx: -1})
		}
		ch, ok := c.poseDeclared(d, xcanon.KindAttack, 0, cands, declared)
		if !ok {
			return
		}
		if ch.idx >= 0 {
			bud.take(&d.Options[ch.idx])
			picks = append(picks, ch.idx)
			if g := d.Options[ch.idx].Group; g != "" {
				if used == nil {
					used = map[string]int{}
				}
				used[g]++
			}
			u := xcanon.Unpack(ch.code)
			declared = append(declared, xcanon.Pick{Creature: u.A, Other: u.B})
		}
	}
	c.choose(d, picks...)
}

// blockers asks one creature at a time: block an attacker, or not. An attacker
// whose CR 509.1a floor (MinBlockers; 2 for Menace, CR 702.110b) the walk can
// reach only with creatures still to come is not started on one blocker: the
// walk has no second pass, so the creature that starts a blocking team binds the
// ones still to be asked, which are then posed with the BLOCK alone. A
// declaration that leaves the attacker one blocker short is refused by the
// engine and ends the trace.
func (c *canonGame) blockers(d *decision.Decision) {
	c.ctxAct, c.ctxSrc = 0, 0
	c.declCached = false
	defer func() { c.declCached = false }()
	var picks []int
	var declared []xcanon.Pick
	var used map[string]int
	bud := budget{d: d}
	creatures := c.byCreature(d)
	minB := blockMinimums(d, c.e)
	assigned := map[state.ObjID]int{}
	for ci, cr := range creatures {
		// admissible is a block option the walk may take now: inside d.Max and
		// the payer's budget, in no used exclusivity group, and leaving the
		// attacker's floor reachable by the creatures still to be asked.
		admissible := func(o *decision.Option) bool {
			if (d.Max > 0 && len(picks) >= d.Max) || (o.Group != "" && !d.GroupAdmits(used, o.Group)) || !bud.admits(o) {
				return false
			}
			m := minB[o.Attacker]
			return m <= 1 || assigned[o.Attacker]+1+blockersAfter(d, creatures, ci+1, o.Attacker) >= m
		}
		reserve := c.reserveBlocker(d, cr, minB, assigned, admissible)
		var cands []cand
		required := false
		flags := c.ownerFlags(cr.obj)
		for _, i := range cr.opts {
			o := &d.Options[i]
			required = required || o.BlockMust
			if reserve != 0 && o.Attacker != reserve {
				continue
			}
			if !admissible(o) {
				continue
			}
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActBlock, cr.ref, c.ref(o.Attacker), 0, flags), idx: i})
		}
		if reserve == 0 && (!required || len(cands) == 0) {
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActNoBlock, cr.ref, 0, 0, flags), idx: -1})
		}
		ch, ok := c.poseDeclared(d, xcanon.KindBlock, 0, cands, declared)
		if !ok {
			return
		}
		if ch.idx >= 0 {
			bud.take(&d.Options[ch.idx])
			assigned[d.Options[ch.idx].Attacker]++
			picks = append(picks, ch.idx)
			if g := d.Options[ch.idx].Group; g != "" {
				if used == nil {
					used = map[string]int{}
				}
				used[g]++
			}
			u := xcanon.Unpack(ch.code)
			declared = append(declared, xcanon.Pick{Creature: u.A, Other: u.B})
		}
	}
	c.choose(d, picks...)
}

// reserveBlocker is the attacker this creature must block, or 0 when it may
// decline: the walk has already assigned it a blocker but not yet reached its
// CR 509.1a floor, so declining here would leave the attacker one blocker short
// and the engine would refuse the whole declaration. The lowest canonical ref
// wins when one creature could fill either of two short attackers, and a
// creature with a BlockMust duty of its own is never reserved (the engine
// refuses a declaration that misses that duty too).
func (c *canonGame) reserveBlocker(d *decision.Decision, cr creatureOpts, minB map[state.ObjID]int, assigned map[state.ObjID]int, admissible func(*decision.Option) bool) state.ObjID {
	for _, i := range cr.opts {
		o := &d.Options[i]
		if o.BlockMust || o.Required {
			return 0
		}
	}
	reserve := state.ObjID(0)
	var reserveRef uint16
	for _, i := range cr.opts {
		o := &d.Options[i]
		if o.Attacker == 0 || assigned[o.Attacker] == 0 || assigned[o.Attacker] >= minB[o.Attacker] {
			continue
		}
		if !admissible(o) {
			continue
		}
		r := c.ref(o.Attacker)
		if reserve == 0 || r < reserveRef {
			reserve, reserveRef = o.Attacker, r
		}
	}
	return reserve
}

// blockMinimums is, per attacker, the CR 509.1a floor on how many creatures
// must block it: the largest MinBlockers its block options declare, and 2 for a
// Menace attacker (CR 702.110b), which the engine enforces whether or not the
// ask publishes the bound on the wire.
func blockMinimums(d *decision.Decision, e *rules.Engine) map[state.ObjID]int {
	out := map[state.ObjID]int{}
	for i := range d.Options {
		o := &d.Options[i]
		if o.Attacker == 0 {
			continue
		}
		if o.MinBlockers > out[o.Attacker] {
			out[o.Attacker] = o.MinBlockers
		}
		if out[o.Attacker] < 2 && e != nil && e.G != nil && e.G.Obj(o.Attacker) != nil && e.HasKeyword(o.Attacker, "Menace") {
			out[o.Attacker] = 2
		}
	}
	return out
}

// blockersAfter counts the creatures from position from that still have a block
// option against attacker, i.e. the creatures that could still be assigned to
// it.
func blockersAfter(d *decision.Decision, creatures []creatureOpts, from int, attacker state.ObjID) int {
	n := 0
	for _, cr := range creatures[from:] {
		for _, i := range cr.opts {
			if d.Options[i].Attacker == attacker {
				n++
				break
			}
		}
	}
	return n
}

// abilityOrdinal is the position of the option's ability among the object's
// printed non-mana activated abilities.
func (c *canonGame) abilityOrdinal(o *decision.Option) (uint16, bool) {
	obj := c.e.G.Obj(o.Obj)
	if obj == nil || o.Ability < 0 || o.Keyword != "" {
		return 0, false
	}
	n := 0
	for i := 0; i < o.Ability; i++ {
		pa, ok := obj.PileAbilityAt(i)
		if !ok || pa.SA.Kind != "AB" || cards.IsManaAbilitySA(pa.SA) {
			continue
		}
		n++
	}
	return uint16(n), true
}

// priority poses the priority decision: pass, play a land, cast through an
// auto-pay plan (or directly for uncovered casts such as {0}-cost spells), or
// activate a non-mana ability.
func (c *canonGame) priority(d *decision.Decision) {
	c.ctxAct, c.ctxSrc = 0, 0
	c.e.EnsurePaymentActions()
	type castKey struct {
		obj state.ObjID
		x   uint16
	}
	var coveredOpt map[int]bool
	var coveredCast map[castKey]bool
	var cands []cand
	for i := range d.PaymentActions {
		pa := &d.PaymentActions[i]
		x := uint16(pa.Cast.Face)
		if pa.BaseOptionIndex != nil && x == 0 {
			if b := *pa.BaseOptionIndex; b >= 0 && b < len(d.Options) {
				x = uint16(d.Options[b].AltCostIndex)
			}
		}
		// Record the coverage of every PaymentAction first: an action with no
		// plan pays nothing, so the option it covers is not offered directly
		// either (XP-1314 #23).
		if pa.BaseOptionIndex != nil {
			if coveredOpt == nil {
				coveredOpt = map[int]bool{}
			}
			coveredOpt[*pa.BaseOptionIndex] = true
		}
		if coveredCast == nil {
			coveredCast = map[castKey]bool{}
		}
		coveredCast[castKey{obj: pa.Cast.Object, x: x}] = true
		if len(pa.Plans) == 0 {
			continue
		}
		cands = append(cands, cand{code: xcanon.Pack(xcanon.ActCast, c.ref(pa.Cast.Object), 0, x, c.ownerFlags(pa.Cast.Object)), idx: -1, aux: i})
	}
	for i := range d.Options {
		o := &d.Options[i]
		switch o.Kind {
		case "pass":
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActPass, 0, 0, 0, 0), idx: i})
		case "play_land":
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActPlayLand, c.ref(o.Obj), 0, 0, c.ownerFlags(o.Obj)), idx: i})
		case "ability":
			x, ok := c.abilityOrdinal(o)
			if !ok {
				c.unencodable("ability option %q of object %d has no printed ordinal", o.Label, o.Obj)
				return
			}
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActActivate, c.ref(o.Obj), 0, x, c.ownerFlags(o.Obj)), idx: i})
		case "cast":
			x := uint16(o.AltCostIndex)
			if coveredOpt[i] || coveredCast[castKey{obj: o.Obj, x: x}] {
				continue
			}
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActCast, c.ref(o.Obj), 0, x, c.ownerFlags(o.Obj)), idx: i, aux: -1})
		case "activate", "concede":
			// A mana ability is never an option; conceding is no play.
		default:
			c.unencodable("priority option of kind %q", o.Kind)
			return
		}
	}
	if c.stopped {
		return
	}
	ch, ok := c.pose(d, xcanon.KindPriority, 0, cands)
	if !ok {
		return
	}
	u := xcanon.Unpack(ch.code)
	if u.Act == xcanon.ActCast {
		if ch.aux >= 0 {
			pa := &d.PaymentActions[ch.aux]
			c.ctxAct, c.ctxSrc = xcanon.ActCast, pa.Cast.Object
			if c.followOn() {
				// A follower cannot submit a plan gorge did not offer, so it
				// begins the cast with no payment witness and pays in the CR
				// 601.2g window gorge then poses (canon_payfollow.go).
				c.followPlanDiff(d.Player, pa)
				// The payment is a planned cast's in everything but the
				// witness, so the record keeps the plan's locked cost: a
				// cast the floating pool pays opens no window to fill it in.
				c.payBeginPlan(d, pa, &pa.Plans[0])
				c.submit(d, decision.Intent{Seq: d.Seq, Player: d.Player,
					Announce: &decision.AnnounceSelection{ActionID: pa.ID}})
				return
			}
			pi, matched := c.canonicalPlanFor(d.Player, pa)
			if !matched {
				c.st.PaymentNotes++
			}
			c.payBeginPlan(d, pa, &pa.Plans[pi])
			c.submit(d, decision.Intent{
				Seq: d.Seq, Player: d.Player,
				Payment: &decision.PaymentSelection{ActionID: pa.ID, Plan: decision.ClonePaymentPlan(pa.Plans[pi])},
			})
			return
		}
		c.ctxAct, c.ctxSrc = xcanon.ActCast, d.Options[ch.idx].Obj
		c.payBeginCast(d, d.Options[ch.idx].Obj)
		c.choose(d, ch.idx)
		return
	}
	if u.Act == xcanon.ActActivate {
		c.ctxAct, c.ctxSrc = xcanon.ActActivate, d.Options[ch.idx].Obj
		c.payBeginAbility(d, d.Options[ch.idx].Obj)
	}
	c.choose(d, ch.idx)
}

// planRank is the canonical payment key of an offered plan or candidate subset
// (XP-pay-a): fewest battlefield creature sources, fewest distinct activated
// sources, then the ascending list of their canonical refs compared
// lexicographically.
type planRank struct {
	creatures int
	sources   int
	refs      []uint16
}

func lessPlanRank(a, b planRank) bool {
	if a.creatures != b.creatures {
		return a.creatures < b.creatures
	}
	if a.sources != b.sources {
		return a.sources < b.sources
	}
	n := len(a.refs)
	if len(b.refs) < n {
		n = len(b.refs)
	}
	for i := 0; i < n; i++ {
		if a.refs[i] != b.refs[i] {
			return a.refs[i] < b.refs[i]
		}
	}
	return len(a.refs) < len(b.refs)
}

// isBattlefieldCreature reports whether id is a creature on the battlefield
// according to the engine's current layer-derived types.
func (c *canonGame) isBattlefieldCreature(id state.ObjID) bool {
	if c.e == nil || c.e.G == nil {
		return false
	}
	o := c.e.G.Obj(id)
	if o == nil || o.Zone != state.ZBattlefield {
		return false
	}
	if c.e.L == nil {
		return o.Face() != nil && o.Face().IsCreature()
	}
	return c.e.IsCreature(id)
}

func (c *canonGame) rankPlan(p *decision.PaymentPlan) planRank {
	seen := make([]state.ObjID, 0, len(p.Activations))
	refs := make([]uint16, 0, len(p.Activations))
	creatures := 0
	for i := range p.Activations {
		src := p.Activations[i].Source
		dup := false
		for _, prev := range seen {
			if prev == src {
				dup = true
				break
			}
		}
		if !dup {
			// 2(a): fewest creature sources. One creature activated twice is
			// one creature source, the count hasBetterCanonicalSubset
			// reaches by deduping objects, so count it only here.
			if c.isBattlefieldCreature(src) {
				creatures++
			}
			seen = append(seen, src)
			refs = append(refs, c.ref(src))
		}
	}
	sort.Slice(refs, func(i, j int) bool { return refs[i] < refs[j] })
	return planRank{creatures: creatures, sources: len(seen), refs: refs}
}

// planSource is one distinct mana source appearing in any offered plan of a
// PaymentAction, together with each distinct mana vector it produces across
// those plans.
type planSource struct {
	id       state.ObjID
	ref      uint16
	creature bool
	alts     []decision.ManaAmount
	maxCol   [6]int64
	maxTot   int64
}

// canPayCost reports whether pool (floating pool plus activated sources, with
// surplus and secondary colours retained in the pool) pays cost.
func canPayCost(cost decision.PaymentCost, pool [6]int64) bool {
	var surplus int64
	for col := 0; col < 6; col++ {
		need := int64(cost.Mana[col])
		if pool[col] < need {
			return false
		}
		surplus += pool[col] - need
	}
	return surplus >= int64(cost.Generic)
}

const maxCanonPlanSearchNodes = 4096

// hasBetterCanonicalSubset reports whether any subset of sources (each tapped
// at most once, choosing one of its offered production alternatives), combined
// with floatPool, pays cost with a planRank strictly less than best.
func hasBetterCanonicalSubset(sources []planSource, floatPool [6]int64, cost decision.PaymentCost, best planRank) bool {
	n := len(sources)
	remCol := make([][6]int64, n+1)
	remTot := make([]int64, n+1)
	for i := n - 1; i >= 0; i-- {
		for col := 0; col < 6; col++ {
			remCol[i][col] = remCol[i+1][col] + sources[i].maxCol[col]
		}
		remTot[i] = remTot[i+1] + sources[i].maxTot
	}
	costTot := int64(cost.Generic)
	for col := 0; col < 6; col++ {
		costTot += int64(cost.Mana[col])
	}
	var floatTot int64
	for col := 0; col < 6; col++ {
		floatTot += floatPool[col]
	}
	nodes := maxCanonPlanSearchNodes
	picked := make([]uint16, 0, n)
	var dfs func(idx, creatures int, pool [6]int64, poolTot int64) bool
	dfs = func(idx, creatures int, pool [6]int64, poolTot int64) bool {
		if canPayCost(cost, pool) {
			return lessPlanRank(planRank{creatures: creatures, sources: len(picked), refs: picked}, best)
		}
		if idx >= n || nodes <= 0 {
			return false
		}
		if creatures > best.creatures || (creatures == best.creatures && len(picked) >= best.sources) {
			return false
		}
		if poolTot+remTot[idx] < costTot {
			return false
		}
		for col := 0; col < 6; col++ {
			if pool[col]+remCol[idx][col] < int64(cost.Mana[col]) {
				return false
			}
		}
		nodes--
		s := &sources[idx]
		nextC := creatures
		if s.creature {
			nextC++
		}
		if nextC < best.creatures || (nextC == best.creatures && len(picked)+1 <= best.sources) {
			picked = append(picked, s.ref)
			for _, alt := range s.alts {
				np := pool
				nt := poolTot
				for col := 0; col < 6; col++ {
					v := int64(alt[col])
					np[col] += v
					nt += v
				}
				if dfs(idx+1, nextC, np, nt) {
					picked = picked[:len(picked)-1]
					return true
				}
			}
			picked = picked[:len(picked)-1]
		}
		return dfs(idx+1, creatures, pool, poolTot)
	}
	return dfs(0, 0, floatPool, floatTot)
}

// canonicalPlan picks the payment plan of pa for the current priority player
// that matches the canonical payment rule.
func (c *canonGame) canonicalPlan(pa *decision.PaymentAction) (int, bool) {
	var player state.PlayerID
	if c.e != nil && c.e.G != nil {
		player = c.e.G.Priority
	}
	return c.canonicalPlanFor(player, pa)
}

// canonicalPlanFor picks the offered payment plan of pa minimal under the
// canonical payment rule: (battlefield creatures activated, distinct activated
// sources, ascending source refs lexicographic). Floating pool mana and
// surplus/secondary mana from multi-mana sources are accounted for when
// checking whether the union of offered sources admits a strictly better
// canonical subset than any offered plan; if so, it returns the minimal
// offered plan and false (counted in PaymentNotes without emitting an X
// record).
func (c *canonGame) canonicalPlanFor(player state.PlayerID, pa *decision.PaymentAction) (int, bool) {
	if len(pa.Plans) == 0 {
		return 0, false
	}
	if len(pa.Plans) == 1 {
		return 0, true
	}
	bestIdx := 0
	bestRank := c.rankPlan(&pa.Plans[0])
	for i := 1; i < len(pa.Plans); i++ {
		r := c.rankPlan(&pa.Plans[i])
		if lessPlanRank(r, bestRank) {
			bestIdx = i
			bestRank = r
		}
	}
	var sources []planSource
	for i := range pa.Plans {
		for j := range pa.Plans[i].Activations {
			a := &pa.Plans[i].Activations[j]
			si := -1
			for k := range sources {
				if sources[k].id == a.Source {
					si = k
					break
				}
			}
			if si < 0 {
				si = len(sources)
				sources = append(sources, planSource{
					id:       a.Source,
					ref:      c.ref(a.Source),
					creature: c.isBattlefieldCreature(a.Source),
				})
			}
			s := &sources[si]
			dup := false
			for _, prev := range s.alts {
				if prev == a.Produces {
					dup = true
					break
				}
			}
			if !dup {
				s.alts = append(s.alts, a.Produces)
				var tot int64
				for col := 0; col < 6; col++ {
					v := int64(a.Produces[col])
					if v > s.maxCol[col] {
						s.maxCol[col] = v
					}
					tot += v
				}
				if tot > s.maxTot {
					s.maxTot = tot
				}
			}
		}
	}
	sort.Slice(sources, func(i, j int) bool {
		if sources[i].ref != sources[j].ref {
			return sources[i].ref < sources[j].ref
		}
		return sources[i].id < sources[j].id
	})
	var floatPool [6]int64
	if c.e != nil && c.e.G != nil && int(player) < len(c.e.G.Players) {
		pl := c.e.G.Players[player].Pool
		for i := 0; i < 6; i++ {
			if pl[i] > 0 {
				floatPool[i] = int64(pl[i])
			}
		}
	}
	if hasBetterCanonicalSubset(sources, floatPool, pa.Plans[0].Cost, bestRank) {
		return bestIdx, false
	}
	return bestIdx, true
}
