// The canonical decisions of the canonical-policy row: how each gorge
// decision becomes canonical options, and how the chosen option answers it
// (see canon.go for the grain rules).
package main

import (
	"fmt"
	"sort"

	"github.com/adams-shaun/gorge/engine/cards"
	"github.com/adams-shaun/gorge/engine/decision"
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
	var fallback state.ObjID
	if len(d.Options) > 0 {
		fallback = d.Options[0].Obj
	}
	if ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d, fallback), cands); ok {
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
		ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d, 0), cands)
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

// triggerOrder places the simultaneous triggers one per decision; the first
// placed is first in gorge's order (and resolves last).
func (c *canonGame) triggerOrder(d *decision.Decision) {
	remaining := make([]int, len(d.Options))
	occ := make([]uint16, len(d.Options))
	for i := range d.Options {
		remaining[i] = i
		for j := 0; j < i; j++ {
			if d.Options[j].Obj == d.Options[i].Obj {
				occ[i]++
			}
		}
	}
	var order []int
	for len(remaining) > 0 && !c.stopped {
		cands := make([]cand, 0, len(remaining))
		for _, i := range remaining {
			o := &d.Options[i]
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActOrder, c.ref(o.Obj), 0, occ[i], c.ownerFlags(o.Obj)), idx: i})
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

// blockers asks one creature at a time: block an attacker, or not.
func (c *canonGame) blockers(d *decision.Decision) {
	var picks []int
	var declared []xcanon.Pick
	var used map[string]int
	bud := budget{d: d}
	for _, cr := range c.byCreature(d) {
		var cands []cand
		required := false
		flags := c.ownerFlags(cr.obj)
		for _, i := range cr.opts {
			o := &d.Options[i]
			required = required || o.BlockMust
			if (d.Max > 0 && len(picks) >= d.Max) || (o.Group != "" && !d.GroupAdmits(used, o.Group)) || !bud.admits(o) {
				continue
			}
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActBlock, cr.ref, c.ref(o.Attacker), 0, flags), idx: i})
		}
		if !required || len(cands) == 0 {
			cands = append(cands, cand{code: xcanon.Pack(xcanon.ActNoBlock, cr.ref, 0, 0, flags), idx: -1})
		}
		ch, ok := c.poseDeclared(d, xcanon.KindBlock, 0, cands, declared)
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
		if len(pa.Plans) == 0 {
			continue
		}
		x := uint16(pa.Cast.Face)
		if pa.BaseOptionIndex != nil && x == 0 {
			if b := *pa.BaseOptionIndex; b >= 0 && b < len(d.Options) {
				x = uint16(d.Options[b].AltCostIndex)
			}
		}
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
			pi, matched := c.canonicalPlanFor(d.Player, pa)
			if !matched {
				c.st.PaymentNotes++
			}
			c.ctxAct, c.ctxSrc = xcanon.ActCast, pa.Cast.Object
			c.submit(d, decision.Intent{
				Seq: d.Seq, Player: d.Player,
				Payment: &decision.PaymentSelection{ActionID: pa.ID, Plan: decision.ClonePaymentPlan(pa.Plans[pi])},
			})
			return
		}
		c.ctxAct, c.ctxSrc = xcanon.ActCast, d.Options[ch.idx].Obj
		c.choose(d, ch.idx)
		return
	}
	if u.Act == xcanon.ActActivate {
		c.ctxAct, c.ctxSrc = xcanon.ActActivate, d.Options[ch.idx].Obj
	}
	c.choose(d, ch.idx)
}

// producer is one mana source a payment plan taps, with what it adds.
type producer struct {
	ref  uint16
	prod decision.ManaAmount
}

func lessProducer(a, b producer) bool {
	if a.ref != b.ref {
		return a.ref < b.ref
	}
	for i := range a.prod {
		if a.prod[i] != b.prod[i] {
			return a.prod[i] < b.prod[i]
		}
	}
	return false
}

func (c *canonGame) planProducers(p *decision.PaymentPlan) []producer {
	out := make([]producer, 0, len(p.Activations))
	for i := range p.Activations {
		a := &p.Activations[i]
		out = append(out, producer{ref: c.ref(a.Source), prod: a.Produces})
	}
	sort.Slice(out, func(i, j int) bool { return lessProducer(out[i], out[j]) })
	return out
}

func sameProducers(a, b []producer, refsOnly bool) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i].ref != b[i].ref || (!refsOnly && a[i].prod != b[i].prod) {
			return false
		}
	}
	return true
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

// canonicalPlanFor picks the payment plan of pa for player that matches the
// canonical payment rule: spend floating pool mana first, then coloured
// symbols in W, U, B, R, G order, then colourless and generic, each paid from
// the unused source with the lowest ref that produces it while keeping any
// surplus or secondary mana in the floating pool. Candidate sources are those
// the offered plans tap. It returns the index of the matching plan (the plan
// tapping the same sources and mana, else the same sources), or the first plan
// and false.
func (c *canonGame) canonicalPlanFor(player state.PlayerID, pa *decision.PaymentAction) (int, bool) {
	if len(pa.Plans) == 1 {
		return 0, true
	}
	var pool []producer
	for i := range pa.Plans {
		for _, p := range c.planProducers(&pa.Plans[i]) {
			dup := false
			for _, q := range pool {
				if q == p {
					dup = true
					break
				}
			}
			if !dup {
				pool = append(pool, p)
			}
		}
	}
	sort.Slice(pool, func(i, j int) bool { return lessProducer(pool[i], pool[j]) })
	var floatPool [6]int64
	if c.e != nil && c.e.G != nil && int(player) < len(c.e.G.Players) {
		pl := c.e.G.Players[player].Pool
		for i := 0; i < 6; i++ {
			if pl[i] > 0 {
				floatPool[i] = int64(pl[i])
			}
		}
	}
	cost := pa.Plans[0].Cost
	used := make([]bool, len(pool))
	var picked []producer
	take := func(match func(p producer) bool) (producer, bool) {
		for i, p := range pool {
			if used[i] || !match(p) {
				continue
			}
			for j := range pool { // a source taps once, whatever it could add
				if pool[j].ref == p.ref {
					used[j] = true
				}
			}
			picked = append(picked, p)
			return p, true
		}
		return producer{}, false
	}
	addProd := func(p producer) {
		for col := 0; col < 6; col++ {
			floatPool[col] += int64(p.prod[col])
		}
	}
	spendFloat := func(colour int, need *int64) {
		if floatPool[colour] <= 0 || *need <= 0 {
			return
		}
		use := floatPool[colour]
		if use > *need {
			use = *need
		}
		floatPool[colour] -= use
		*need -= use
	}
	spendGenericFloat := func(need *int64) {
		for col := 0; col < 6 && *need > 0; col++ {
			spendFloat(col, need)
		}
	}
	for colour := 0; colour < 6; colour++ {
		need := int64(cost.Mana[colour])
		spendFloat(colour, &need)
		for need > 0 {
			p, ok := take(func(p producer) bool { return p.prod[colour] > 0 })
			if !ok {
				return 0, false
			}
			addProd(p)
			spendFloat(colour, &need)
		}
	}
	need := int64(cost.Generic)
	spendGenericFloat(&need)
	for need > 0 {
		p, ok := take(func(p producer) bool {
			var sum uint32
			for _, v := range p.prod {
				sum += v
			}
			return sum > 0
		})
		if !ok {
			return 0, false
		}
		addProd(p)
		spendGenericFloat(&need)
	}
	sort.Slice(picked, func(i, j int) bool { return lessProducer(picked[i], picked[j]) })
	for _, refsOnly := range []bool{false, true} {
		for i := range pa.Plans {
			if sameProducers(c.planProducers(&pa.Plans[i]), picked, refsOnly) {
				return i, true
			}
		}
	}
	return 0, false
}
