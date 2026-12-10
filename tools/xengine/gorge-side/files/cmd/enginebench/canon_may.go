// The resolution "you may" of the canonical-policy row (CR 608.2d; a free cast
// CR 601.2, 118.9): the contract's one form for it is YES / NO, as gaussian
// poses it (issue #3116).
//
// Gorge poses some of these as an optional one-option pick: a resolving Play
// effect (cast an exiled card or a card in hand without paying, play a hideaway
// card) is a "modes" ask of ResumeKind "play" with Min 0 and exactly one
// option. Left as a pick that is MODE 0 / DONE, which the leader never offers.
// The mapping is narrow: a pick of several objects, a mandatory ask, a modal
// ask and every dig keep their forms (gaussian poses a dig, even of one card,
// as PICK of the card + DONE).
package main

import (
	"slices"
	"strings"

	"github.com/adams-shaun/gorge/engine/decision"
	"github.com/adams-shaun/gorge/engine/effects"
	"github.com/adams-shaun/gorge/engine/state"
	"github.com/adams-shaun/gorge/internal/xcanon"
)

// resolutionMay reports whether d is one resolving effect's optional,
// one-option "you may" pick: a free cast ("play") or a self-sacrifice
// ("you may sacrifice this permanent", CR 608.2d).
func resolutionMay(d *decision.Decision) bool {
	if d.Min != 0 || d.Max != 1 || len(d.Options) != 1 || d.Source == 0 || d.Options[0].Obj == 0 {
		return false
	}
	if d.Kind == decision.KModes && d.ResumeKind == "play" {
		return true
	}
	return d.Kind == decision.KChoose && d.Options[0].Kind == "sacrifice" && d.Options[0].Obj == d.Source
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
	// YES on a "play" ask begins a cast (CR 601.2), though not from priority:
	// its decisions (targets, CR 601.2c) name it as their purpose, as a
	// priority cast's do. The ask itself was posed above with purpose 0.
	if d.ResumeKind == "play" {
		c.ctxAct, c.ctxSrc, c.ctxMay = xcanon.ActCast, d.Options[ch.idx].Obj, true
	}
	c.choose(d, ch.idx)
}

// isSingleDiscardLabel reports whether a trigger_cost_pay label names a lone
// single-card chosen discard (never multi-card, random, whole-hand, or
// combined with another cost part).
func isSingleDiscardLabel(label string) bool {
	s := strings.ToLower(strings.TrimSpace(label))
	if !strings.HasPrefix(s, "discard 1 ") && !strings.HasPrefix(s, "discard a ") && !strings.HasPrefix(s, "discard an ") {
		return false
	}
	return !strings.Contains(s, " and ") && !strings.Contains(s, "random") && !strings.Contains(s, "hand")
}

// isSingleDiscardUnlessCost reports whether a Forge UnlessCost$ token is a
// lone chosen 1-card discard ("Discard<1/Card>", "Discard<1/Creature>", etc.).
func isSingleDiscardUnlessCost(raw string) bool {
	s := strings.TrimSpace(raw)
	if !strings.HasPrefix(s, "Discard<1/") || !strings.HasSuffix(s, ">") || strings.Contains(s, " ") {
		return false
	}
	lo := strings.ToLower(s)
	return !strings.Contains(lo, "random") && !strings.Contains(lo, "hand")
}

// mayHandPickObjs reports the eligible hand cards when answering YES to a
// confirmation ask leaves the player's hand unchanged and immediately poses a
// one-card hand_move (from "yes") or discard (from "trigger_cost_pay") pick of
// cards already in that hand (CR 608.2d, 701.9a). Plain "yes" -> "discard"
// (e.g. "you may have target player discard a card"), draws, battlefield picks,
// library searches, and multi-card picks return nil so their YES / NO stays
// separate.
func mayHandPickObjs(player state.PlayerID, yes string, before, after []state.ObjID, d2 *decision.Decision) []state.ObjID {
	if d2 == nil || d2.Player != player || d2.Max != 1 || len(d2.Options) == 0 {
		return nil
	}
	if d2.Kind != decision.KChoose && d2.Kind != decision.KModes {
		return nil
	}
	if !slices.Equal(before, after) {
		return nil
	}
	kind := d2.Options[0].Kind
	switch kind {
	case "hand_move", "hidden_pick":
		if yes != "yes" || (d2.Min != 0 && d2.Min != 1) {
			return nil
		}
	case "discard":
		if (yes != "trigger_cost_pay" && yes != "unless") || d2.Min != 1 {
			return nil
		}
	default:
		return nil
	}
	objs := make([]state.ObjID, 0, len(d2.Options))
	for i := range d2.Options {
		o := &d2.Options[i]
		if o.Kind != kind || o.Obj == 0 || !slices.Contains(before, o.Obj) {
			return nil
		}
		objs = append(objs, o.Obj)
	}
	return objs
}

// mayHandPick collapses gorge's two-step confirmation + one-card hand pick
// ("you may put a land from your hand onto the battlefield", "you may discard
// a card. If you do, ...") into gaussian's single CHOOSE [PICK..., DONE] ask
// (CR 608.2d, 701.9a). It reports whether it handled d.
func (c *canonGame) mayHandPick(d *decision.Decision, yes, no string) bool {
	if c.e == nil || c.res.on || (yes != "yes" && yes != "trigger_cost_pay" && yes != "unless") {
		return false
	}
	yesIdx, noIdx := -1, -1
	for i := range d.Options {
		switch d.Options[i].Kind {
		case yes:
			yesIdx = i
		case no:
			noIdx = i
		case "trigger_cost_pay_manual":
			// A manual mana route means this cost has a mana component.
			return false
		}
	}
	if yesIdx < 0 || noIdx < 0 {
		return false
	}
	singleDisc := (yes == "trigger_cost_pay" && isSingleDiscardLabel(d.Options[yesIdx].Label)) ||
		(yes == "unless" && d.ResumeSA != nil && isSingleDiscardUnlessCost(effects.ActivationOf(d.ResumeSA).UnlessCost))
	return c.collapseMayPick(d, yes, yesIdx, noIdx, singleDisc)
}

// mayUnlessDiscard collapses a KModes unless_pay ask whose UnlessCost$ is a
// single chosen card discard (both normal "unless you discard a <type> card"
// and UnlessSwitched$ "you may discard a card. If you do, ...") into
// gaussian's single CHOOSE [PICK..., DONE] ask (CR 118.12, 701.9a).
func (c *canonGame) mayUnlessDiscard(d *decision.Decision) bool {
	if c.e == nil || c.res.on || d.ResumeKind != "unless_pay" || d.ResumeSA == nil {
		return false
	}
	act := effects.ActivationOf(d.ResumeSA)
	if act.Has(effects.ActUnlessSwitched) || !isSingleDiscardUnlessCost(act.UnlessCost) {
		return false
	}
	payIdx, decIdx := -1, -1
	for i := range d.Options {
		switch d.Options[i].Mode {
		case decision.ModeUnlessPay:
			payIdx = i
		case decision.ModeUnlessDecline:
			decIdx = i
		}
	}
	if payIdx < 0 || decIdx < 0 {
		return false
	}
	return c.collapseMayPick(d, "unless", payIdx, decIdx, true)
}

func (c *canonGame) collapseMayPick(d *decision.Decision, yes string, yesIdx, noIdx int, singleDisc bool) bool {
	before := slices.Clone(c.e.G.Zone(state.ZHand, d.Player))
	beforeGy := slices.Clone(c.e.G.Zone(state.ZGraveyard, d.Player))
	if len(before) == 0 && len(beforeGy) == 0 {
		return false
	}
	beforeLife := c.e.G.Players[d.Player].Life
	// Disarm the shared shuffle/chance planner while probing the clone so a
	// speculative YES on a search or random effect never consumes or corrupts
	// the real game's shuffle queue.
	wasArmed := c.shuf != nil && c.shuf.armed
	if c.shuf != nil {
		c.shuf.armed = false
	}
	ce := c.e.Clone()
	err := ce.Submit(decision.Intent{Seq: d.Seq, Player: d.Player, Choices: []int{yesIdx}})
	if c.shuf != nil {
		c.shuf.armed = wasArmed
	}
	if err != nil {
		return false
	}
	after := ce.G.Zone(state.ZHand, d.Player)
	var objs []state.ObjID
	needInner := true
	if ce.G.Players[d.Player].Life == beforeLife {
		if len(before) > 0 {
			objs = mayHandPickObjs(d.Player, yes, before, after, ce.Pending())
		}
		if objs == nil && yes == "yes" && len(beforeGy) > 0 && slices.Equal(before, after) {
			objs = mayHandPickObjs(d.Player, yes, beforeGy, ce.G.Zone(state.ZGraveyard, d.Player), ce.Pending())
		}
	}
	if objs == nil && singleDisc {
		// When only one hand card is eligible for a 1-card discard cost,
		// gorge auto-discards it without asking d2.
		var missing []state.ObjID
		for _, id := range before {
			if !slices.Contains(after, id) {
				missing = append(missing, id)
			}
		}
		if len(missing) == 1 {
			if o := ce.G.Obj(missing[0]); o != nil && o.Zone == state.ZGraveyard {
				objs = missing
				needInner = false
			}
		}
	}
	if len(objs) == 0 {
		return false
	}
	cands := make([]cand, 0, len(objs)+1)
	for i, id := range objs {
		cands = append(cands, cand{code: xcanon.Pack(xcanon.ActPick, c.ref(id), 0, 0, c.ownerFlags(id)), idx: i})
	}
	cands = append(cands, cand{code: xcanon.Pack(xcanon.ActDone, 0, 0, 0, 0), idx: -1})
	ch, ok := c.pose(d, xcanon.KindChoose, c.purpose(d), cands)
	if !ok {
		return true
	}
	if ch.idx < 0 {
		c.choose(d, noIdx)
		return true
	}
	if needInner {
		c.mayPick = objs[ch.idx]
	}
	c.choose(d, yesIdx)
	return true
}

// mayPickAnswer answers the inner pick of a collapsed mayHandPick without
// posing a second canonical decision.
func (c *canonGame) mayPickAnswer(d *decision.Decision) bool {
	if c.mayPick == 0 {
		return false
	}
	target := c.mayPick
	c.mayPick = 0
	for i := range d.Options {
		if d.Options[i].Obj == target {
			c.choose(d, i)
			return true
		}
	}
	return false
}
