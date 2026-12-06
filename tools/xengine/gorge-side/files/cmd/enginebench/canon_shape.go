// The follower's own cast of a card whose cost shape the one-click planner
// declines (CR 601.2b, 601.2f).
//
// gorge's priority offer (paymentActionsForPriority) plans a plain cast through
// PlanCastPayment, which declines a cost it does not compose: an either-or
// additional cost ("sacrifice a creature or pay {3}{B}") or a reduction that
// depends on the target chosen. The offer records such a cast in
// Decision.PotentialShapeCasts and lists no payment action for it, and the
// board ask lists the cast only when the floating pool already pays it, which
// the canonical flow never arranges. So the follower never offered a cast the
// rules allow and the leader lists. The potential-cast walk does price it from
// its composed cost (PotentialPaymentPlans: Mode "", with a witness), so the
// follower offers it as a payment action of its own, like the kicked cast
// (canon_kick.go).
//
// The announce route cannot begin it: Submit's ValidateCastAnnounce asks the
// same one-click planner, which declines the shape again. So the follower
// casts it the way gorge's own auto-pay bot does (botpolicy tapTarget): it
// floats mana first, then takes the board's cast option, which the board lists
// once the floating pool pays the cast. What it floats is the canonical-minimum
// set (paymin.go, grain rule 2) for the cost the potential-cast walk priced,
// so the sources match the ones the leader taps for that cost. The cast's own
// asks (the additional cost's choice, the targets) follow as usual.
package main

import (
	"slices"
	"strconv"
	"strings"
	"sync"

	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/state"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

// shapeFloat is a shape cast being begun: the mana activations still to make
// at priority, then the board's cast of obj.
type shapeFloat struct {
	obj   state.ObjID
	mode  string
	steps []payStep
	// pick is 1 + the option to answer the colour ask the last floated
	// activation poses (canon_floatpick.go), 0 when none is due.
	pick int
}

// shapeFloats holds each game's shape cast in progress, and shapeActs each
// game's shape payment actions of the pending priority decision (by action
// ID), so canonGame itself carries no new field. Games may run concurrently.
var shapeFloats, shapeActs sync.Map

// addShapeCasts appends one payment action per cast in the priority decision
// d's shape census that the potential-cast walk proves payable and no payment
// action already covers. Only the announce route (-pay-min) begins them: the
// witness is the potential walk's, not the cast planner's, so the follower
// never submits it as a planned payment.
func (c *canonGame) addShapeCasts(d *decision.Decision) {
	if !c.payMin {
		return
	}
	c.e.EnsurePaymentActions()
	shapeActs.Delete(c)
	if len(d.PotentialShapeCasts) == 0 {
		return
	}
	acts := map[string]decision.PaymentCost{}
	p := d.Acting()
	for _, pp := range c.e.PotentialPaymentPlans(p) {
		a := pp.Action
		if a.Kind != "cast" || a.Mode != "" || pp.Plan == nil || pp.Reason != "" || len(pp.Script) != 0 {
			continue
		}
		if !slices.Contains(d.PotentialShapeCasts, a.Obj) || c.castCovered(d, a.Obj) {
			continue
		}
		o := c.e.G.Obj(a.Obj)
		if o == nil || o.Zone != state.ZHand {
			continue
		}
		cast := decision.PlannedCast{Object: a.Obj, Face: int(o.FaceIdx), Origin: "hand"}
		aid, err := decision.PaymentActionID(decision.PaymentPlanV1, d.Seq, d.Player, cast)
		if err != nil {
			continue
		}
		plan := decision.ClonePaymentPlan(*pp.Plan)
		if pid, err := decision.PaymentPlanID(d.Seq, d.Player, cast, plan); err == nil {
			plan.ID = pid
		}
		d.PaymentActions = append(d.PaymentActions, decision.PaymentAction{
			ID: aid, Cast: cast, Label: a.Label, Plans: []decision.PaymentPlan{plan}})
		acts[aid] = plan.Cost
	}
	if len(acts) != 0 {
		shapeActs.Store(c, acts)
	}
}

// shapeBegin starts the shape cast pa if it is one: it plans the floating
// set and makes its first step. It reports whether pa was a shape cast (a
// stop included).
func (c *canonGame) shapeBegin(d *decision.Decision, pa *decision.PaymentAction) bool {
	v, ok := shapeActs.Load(c)
	if !ok {
		return false
	}
	cost, ok := v.(map[string]decision.PaymentCost)[pa.ID]
	if !ok {
		return false
	}
	shapeActs.Delete(c)
	cands := c.floatSources(d)
	var pool [6]int64
	for i := 0; i < 6; i++ {
		if v := c.e.G.Players[d.Player].Pool[i]; v > 0 {
			pool[i] = int64(v)
		}
	}
	steps, ok := c.payMinPlan(cands, cost, pool)
	if !ok {
		c.stop(xcanon.ClassUnencodable, "shape cast: no canonical floating set")
		return true
	}
	shapeFloats.Store(c, &shapeFloat{obj: pa.Cast.Object, mode: pa.Cast.Mode, steps: steps})
	c.shapeStep(d)
	return true
}

// floatSources lists the mana abilities d offers that make mana, in the
// canonical-minimum candidate order (paymin.go): non-creatures first, then by
// ref and ability.
func (c *canonGame) floatSources(d *decision.Decision) []payCand {
	var cands []payCand
	for i := range d.Options {
		o := &d.Options[i]
		if o.Kind != "activate" {
			continue
		}
		prod, sac, ok := c.probeProductionSac(d, i)
		if !ok {
			continue
		}
		base := payCand{idx: i, ref: c.ref(o.Obj), obj: o.Obj, ability: o.Ability,
			creature: c.isBattlefieldCreature(o.Obj), prod: prod, sac: sac}
		if prod == ([6]int64{}) {
			cands = append(cands, c.floatColourCands(d, base)...)
			continue
		}
		cands = append(cands, base)
	}
	slices.SortStableFunc(cands, func(a, b payCand) int {
		switch {
		case a.creature != b.creature && !a.creature:
			return -1
		case a.creature != b.creature:
			return 1
		case a.ref != b.ref:
			return int(a.ref) - int(b.ref)
		}
		return a.ability - b.ability
	})
	return cands
}

// shapeStep answers a priority decision of a shape cast in progress: the next
// floating activation, then the board's cast. It reports whether one was in
// progress.
func (c *canonGame) shapeStep(d *decision.Decision) bool {
	v, ok := shapeFloats.Load(c)
	if !ok {
		return false
	}
	f := v.(*shapeFloat)
	if len(f.steps) != 0 {
		st := f.steps[0]
		f.steps = f.steps[1:]
		for i := range d.Options {
			if o := &d.Options[i]; o.Kind == "activate" && o.Obj == st.obj && o.Ability == st.ability {
				f.pick = st.pick
				c.choose(d, i)
				return true
			}
		}
		shapeFloats.Delete(c)
		c.stop(xcanon.ClassUnencodable, "shape cast: a floating source is gone")
		return true
	}
	shapeFloats.Delete(c)
	for i := range d.Options {
		if o := &d.Options[i]; o.Kind == "cast" && o.Obj == f.obj && o.Mode == f.mode && o.AltCostIndex == 0 && o.MayPlayPerm == "" {
			c.ctxAct, c.ctxSrc = xcanon.ActCast, f.obj
			c.payBeginCast(d, f.obj)
			c.choose(d, i)
			return true
		}
	}
	c.stop(xcanon.ClassUnencodable, "shape cast: not offered after floating")
	return true
}

// castCovered reports whether a payment action of d already casts obj plainly.
func (c *canonGame) castCovered(d *decision.Decision, obj state.ObjID) bool {
	for i := range d.PaymentActions {
		if pa := &d.PaymentActions[i]; pa.Cast.Object == obj && pa.Cast.Mode == "" {
			return true
		}
	}
	return false
}

// altAddCost answers the either-or additional cost's choice (CR 601.2b) of a
// shape cast the follower began (gorge's "altaddcost" ask), which no canonical
// decision names: the floated pool already holds the canonical set for the
// priced cost, so the part it pays is the part the potential-cast walk
// priced. The pool pays a "Pay ..." part when it holds more mana than that
// part alone (the spell's own cost rides beside it); otherwise the
// non-mana part (the sacrifice) is the one priced.
func (c *canonGame) altAddCost(d *decision.Decision) {
	var pool int64
	for _, v := range c.e.G.Players[d.Player].Pool {
		pool += int64(v)
	}
	pick := -1
	for i := range d.Options {
		need, isPay := altAddPayTotal(d.Options[i].Label)
		if isPay && pool > need {
			pick = i
			break
		}
		if !isPay && pick < 0 {
			pick = i
		}
	}
	if pick < 0 {
		c.unencodable("additional cost choice without a payable part")
		return
	}
	c.choose(d, pick)
}

// altAddPayTotal reads a "Pay 3 B" part label: the mana it names, and whether
// it is a mana part at all.
func altAddPayTotal(label string) (int64, bool) {
	rest, ok := strings.CutPrefix(label, "Pay ")
	if !ok {
		return 0, false
	}
	var n int64
	for _, f := range strings.Fields(rest) {
		if v, err := strconv.ParseInt(f, 10, 64); err == nil {
			n += v
		} else if strings.Trim(f, "WUBRGC") == "" {
			n += int64(len(f))
		} else {
			return 0, false
		}
	}
	return n, true
}
