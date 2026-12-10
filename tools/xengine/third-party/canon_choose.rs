//! The third-party glue's choice posers (split from `canon_glue.rs`, at its line budget): a choice of cards,
//! a scry or surveil, the order of one seat's triggers, a "you may", a chosen colour, a mode, an "unless you
//! pay" election and a blocked attacker's combat damage, each posed as gaussian's adapter poses the same ask (`crates/gx-bench/examples/xengine`). Compiled only inside the engine's checkout.

use third_party_engine::*;

use crate::canon::{REF_NONE, act, kind, seat_ref};
use crate::canon_glue::{Canon, at, owner_of};
use crate::canon_map::*;
use crate::trace::ExceptionClass;

impl Canon {
    /// A choice of cards as gaussian's pick list: one `PICK` decision per card, its options every card that
    /// may be added now (the engine's own rule says which) and `DONE` once the cards chosen are an answer;
    /// it ends at `DONE` or when nothing more may be added. `None` (an `X` written) when the list can
    /// neither grow nor close.
    pub(crate) fn picks(&mut self, game: &Game, me: PlayerId, purpose: u64, request: &Request) -> Option<Answer> {
        self.follow(game);
        let at = at(game);
        // A pick that must take every candidate has one outcome: no decision (grain rule 3, as gaussian elides
        // it: "each player sacrifices N" with N on the battlefield, a cost that taps the only two).
        if !matches!(request.kind, RequestKind::DiscardToHandSize { .. } | RequestKind::TapForPower { .. })
            && let Some(all) = forced_pick(game, request)
        {
            return Some(Answer::Cards(all));
        }
        // "You may sacrifice a ..." (up to one) is gaussian's YES / NO, then the pick without `DONE`.
        let mut must = false;
        if let RequestKind::ChooseCards { purpose: Purpose::Sacrifice, rule, .. } = &request.kind
            && format!("{rule:?}").contains("count: UpTo(1)")
        {
            let yes = self.sess.decide(me.0, kind::CHOOSE, purpose, &[OptRec::new(act::YES), OptRec::new(act::NO)], &at)?;
            if yes != 0 {
                return Some(Answer::Cards(Vec::new()));
            }
            must = true;
        }
        let mut chosen: Vec<ObjectId> = Vec::new();
        loop {
            let (cards, addable, complete): (Vec<ObjectId>, Vec<bool>, bool) = match &request.kind {
                RequestKind::DiscardToHandSize { count, hand } => {
                    let room = chosen.len() < *count as usize;
                    (hand.clone(), hand.iter().map(|c| room && !chosen.contains(c)).collect(), !room)
                }
                RequestKind::TapForPower { cards, powers, minimum, .. } => {
                    let total: i32 = chosen
                        .iter()
                        .filter_map(|c| cards.iter().position(|x| x == c).map(|i| i32::from(powers[i])))
                        .sum();
                    let complete = total >= i32::from(*minimum);
                    (cards.clone(), cards.iter().map(|c| !chosen.contains(c)).collect(), complete)
                }
                _ => {
                    let (cards, v) = selection_verdict(game, request, &chosen)?;
                    let add = (0..cards.len()).map(|i| v.addable.get(i)).collect();
                    (cards, add, v.complete)
                }
            };
            let mut recs = Vec::new();
            let mut ids = Vec::new();
            for (i, &c) in cards.iter().enumerate() {
                if addable[i] {
                    recs.push(OptRec { kind: act::PICK, source: self.r(Some(c)), owner: owner_of(game, c), ..OptRec::default() });
                    ids.push(c);
                }
            }
            if recs.is_empty() {
                if complete {
                    return Some(Answer::Cards(chosen));
                }
                self.sess.exception(ExceptionClass::Unencodable, "pick list cannot close");
                return None;
            }
            if complete && !(must && chosen.is_empty()) {
                recs.push(OptRec::new(act::DONE));
            }
            let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at).unwrap_or(0);
            if recs[i].kind == act::DONE {
                return Some(Answer::Cards(chosen));
            }
            chosen.push(ids[i]);
        }
    }

    /// A scry or surveil (CR 701.22, 701.25) as the contract's `ARRANGE`: one decision per card in ascending
    /// ref (`TOP`, or `BOTTOM` / `GRAVEYARD`, a forced one elided), then one `NEXT_ON_TOP` per position of the
    /// cards kept on top, the last elided. The cards sent to the bottom keep their order from the top, as
    /// gaussian's adapter leaves them. `None` (answered natively) for any other distribution of looked-at cards.
    pub(crate) fn arrange(&mut self, game: &Game, me: PlayerId, cards: &[ObjectId], dests: &[Destination]) -> Option<Answer> {
        if dests.len() != 2 {
            return None;
        }
        let top = dests.iter().position(|d| d.kind == DestinationKind::LibraryTop)?;
        let away = 1 - top;
        let leave = match dests[away].kind {
            DestinationKind::LibraryBottom => act::BOTTOM,
            DestinationKind::Graveyard => act::GRAVEYARD,
            _ => return None,
        };
        if !dests.iter().all(|d| cards.iter().all(|c| d.eligible.contains(c))) {
            return None;
        }
        let n = cards.len();
        let Some((lo, hi)) = away_bounds(n, (dests[top].min, dests[top].max), (dests[away].min, dests[away].max)) else {
            self.sess.exception(ExceptionClass::Unencodable, "arrange bounds");
            return None;
        };
        self.follow(game);
        let at = at(game);
        let mut rows: Vec<(u16, ObjectId, Option<u8>)> = cards.iter().map(|&c| (self.r(Some(c)), c, owner_of(game, c))).collect();
        rows.sort_by_key(|row| row.0);
        let (mut kept, mut gone) = (Vec::new(), Vec::new());
        for (i, &(r, c, owner)) in rows.iter().enumerate() {
            let (stay, out) = arrange_destinations(gone.len(), n - i - 1, lo, hi);
            let mut recs = Vec::new();
            if stay {
                recs.push(OptRec { kind: act::TOP, source: r, owner, ..OptRec::default() });
            }
            if out {
                recs.push(OptRec { kind: leave, source: r, owner, ..OptRec::default() });
            }
            let j = self.sess.decide(me.0, kind::ARRANGE, 0, &recs, &at).unwrap_or(0);
            if recs[j].kind == act::TOP { kept.push(i) } else { gone.push(c) }
        }
        let mut order = Vec::with_capacity(kept.len());
        while kept.len() > 1 {
            let recs: Vec<OptRec> =
                kept.iter().map(|&i| OptRec { kind: act::NEXT_ON_TOP, source: rows[i].0, owner: rows[i].2, ..OptRec::default() }).collect();
            let j = self.sess.decide(me.0, kind::ARRANGE, 0, &recs, &at).unwrap_or(0);
            order.push(rows[kept.remove(j)].1);
        }
        order.extend(kept.iter().map(|&i| rows[i].1));
        gone.sort_by_key(|c| cards.iter().position(|x| x == c));
        let mut placements = vec![Vec::new(), Vec::new()];
        placements[top] = order;
        placements[away] = gone;
        Some(Answer::Placements { placements, shuffle: false })
    }

    /// The order one seat's triggers go on the stack (CR 603.3b) as gaussian's: one `ORDER` decision per
    /// trigger still to place, the chosen one next on the stack, its source in `a` (`REF_NONE` for none) and its
    /// occurrence in `x`: its index from 0 among the same source's triggers still unplaced at that decision. gaussian chooses each trigger's targets as it is put;
    /// this engine asks them after the whole order, so a game whose ordered triggers target still parts here.
    pub(crate) fn order(&mut self, game: &Game, me: PlayerId, sources: &[ObjectId]) -> Option<Answer> {
        self.follow(game);
        let at = at(game);
        let mut rows: Vec<(u16, Option<u8>)> = Vec::with_capacity(sources.len());
        for &s in sources {
            let (r, owner) = if s == ObjectId::NONE { (REF_NONE, None) } else { (self.r(Some(s)), owner_of(game, s)) };
            rows.push((r, owner));
        }
        let refs: Vec<u16> = rows.iter().map(|row| row.0).collect();
        let mut left: Vec<u32> = (0..rows.len() as u32).collect();
        let mut placed = Vec::with_capacity(rows.len());
        while left.len() > 1 {
            // gaussian renumbers each source's unplaced triggers from 0 at every decision
            let occs = order_occurrences(&refs, &left);
            let recs: Vec<OptRec> = left
                .iter()
                .zip(&occs)
                .map(|(&i, &occ)| {
                    let (r, owner) = rows[i as usize];
                    OptRec { kind: act::ORDER, source: r, ability: occ, owner, ..OptRec::default() }
                })
                .collect();
            let j = self.sess.decide(me.0, kind::ORDER, 0, &recs, &at).unwrap_or(0);
            placed.push(left.remove(j));
        }
        placed.extend(left);
        Some(Answer::Order(placed))
    }

    /// A "you may" as gaussian's `YES` / `NO` choose.
    pub(crate) fn may(&mut self, game: &Game, me: PlayerId, purpose: u64) -> Option<Answer> {
        let recs = [OptRec::new(act::YES), OptRec::new(act::NO)];
        let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game)).unwrap_or(0);
        Some(if recs[i].kind == act::YES { Answer::Yes } else { Answer::No })
    }

    /// One chosen colour (CR 105.1) as gaussian's `CHOOSE` of `MODE` options: W U B R G (`0..=4`) for colour
    /// choices, or `0, 1` for a two-colour "add X or Y" (`canon_map::color_choice_modes`, CR 608.2d).
    pub(crate) fn color(&mut self, game: &Game, me: PlayerId, purpose: u64, choices: &[Color]) -> Option<Answer> {
        let mut cols: Vec<(u16, Color)> = choices.iter().map(|&c| (color_index(c), c)).collect();
        cols.sort_by_key(|c| c.0);
        cols.dedup_by_key(|c| c.0);
        let idxs: Vec<u16> = cols.iter().map(|c| c.0).collect();
        let modes = crate::canon_map::color_choice_modes(&idxs);
        let recs: Vec<OptRec> = modes.into_iter().map(|m| OptRec { mode: m, ..OptRec::new(act::MODE) }).collect();
        let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game))?;
        Some(Answer::Colors(vec![cols[i].1]))
    }

    /// The modes of a modal spell or ability (CR 700.2) as gaussian's: one `CHOOSE` of `MODE` options per mode,
    /// `x` the mode's printed ordinal, a mode already chosen not offered again.
    pub(crate) fn modes(&mut self, game: &Game, me: PlayerId, purpose: u64, eligible: &[u32], count: usize) -> Option<Answer> {
        let mut left: Vec<u32> = eligible.to_vec();
        left.sort_unstable();
        left.dedup();
        let mut chosen = Vec::new();
        for _ in 0..count.min(left.len()) {
            let recs: Vec<OptRec> = left.iter().map(|&m| OptRec { mode: m as u16, ..OptRec::new(act::MODE) }).collect();
            let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game))?;
            chosen.push(left.remove(i));
        }
        Some(Answer::Modes(chosen.into_iter().map(|m| m as u8).collect()))
    }

    /// An "unless you pay" (CR 118.12) as the contract's `UNLESS` election, `PAY` or `DECLINE`, purpose 0, or with
    /// `may` (a "you may pay") the ordinary `YES` / `NO` choose. `Some(true)` to pay; the payment is the glue's.
    /// `None` (native) without a decline option.
    pub(crate) fn unless(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], may: bool) -> Option<bool> {
        options.iter().find(|o| o.kind == ActionKind::DeclineCost)?;
        let (recs, ask) = if may {
            ([OptRec::new(act::YES), OptRec::new(act::NO)], kind::CHOOSE)
        } else {
            ([OptRec::new(act::PAY), OptRec::new(act::DECLINE)], kind::UNLESS)
        };
        Some(self.sess.decide(me.0, ask, 0, &recs, &at(game))? == 0)
    }

    /// A look at some cards that sets up to `max` of them aside (to the hand, exile or the graveyard: CR 702.75a
    /// hideaway, an impulse dig) and puts the rest on the bottom, as gaussian's pick list: one `PICK` per card set
    /// aside, `DONE` once the fewest are chosen. The rest keep their order. `None` (native) for any other shape.
    pub(crate) fn set_aside(&mut self, game: &Game, me: PlayerId, purpose: u64, cards: &[ObjectId], dests: &[Destination]) -> Option<Answer> {
        if dests.len() != 2 {
            return None;
        }
        let rest = dests.iter().position(|d| d.kind == DestinationKind::LibraryBottom && cards.iter().all(|c| d.eligible.contains(c)))?;
        let pick = 1 - rest;
        let (lo, hi) = (dests[pick].min as usize, dests[pick].max as usize);
        self.follow(game);
        let at = at(game);
        let mut chosen: Vec<ObjectId> = Vec::new();
        while chosen.len() < hi {
            let left: Vec<ObjectId> = dests[pick].eligible.iter().copied().filter(|c| !chosen.contains(c)).collect();
            let mut recs: Vec<OptRec> =
                left.iter().map(|&c| OptRec { kind: act::PICK, source: self.r(Some(c)), owner: owner_of(game, c), ..OptRec::default() }).collect();
            if chosen.len() >= lo {
                recs.push(OptRec::new(act::DONE));
            }
            let Some(i) = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at) else { break };
            if recs[i].kind == act::DONE {
                break;
            }
            chosen.push(left[i]);
        }
        let mut placements = vec![Vec::new(), Vec::new()];
        placements[rest] = cards.iter().copied().filter(|c| !chosen.contains(c)).collect();
        placements[pick] = chosen;
        Some(Answer::Placements { placements, shuffle: false })
    }

    /// A chosen creature type (CR 205.3m) as gaussian's `MODE` over its place in the contract's creature-type
    /// list (`canon.rs`, `MODE`); `names` are the engine's names of the choices. The index of the choice taken,
    /// `None` (native) when a choice is off the list.
    pub(crate) fn subtype(&mut self, game: &Game, me: PlayerId, names: &[String]) -> Option<usize> {
        let recs: Vec<OptRec> =
            names.iter().map(|n| creature_type_rank(n).map(|r| OptRec { mode: r, ..OptRec::new(act::MODE) })).collect::<Option<_>>()?;
        self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game))
    }

    /// A trampler's defender as an `ASSIGN` option: a seat ref for a player, else the object's ref and owner.
    fn defender_rec(&mut self, game: &Game, t: &Target) -> Option<OptRec> {
        let (target, owner) = match t {
            Target::Player(q) => (seat_ref(q.0), None),
            Target::Object(id) => (self.r(Some(*id)), owner_of(game, *id)),
            _ => return None,
        };
        Some(OptRec { kind: act::ASSIGN, target, owner, ..OptRec::default() })
    }

    /// A blocked attacker's combat damage (CR 510.1c) as the contract's `DIVISION`: one `ASSIGN` decision per
    /// point, attacker by attacker in ascending ref, its options the attacker's blockers (ref in `b`, owner in
    /// `flags`) with no lethal floor; a trampler's defender (CR 702.19b) is offered once every blocker holds its
    /// lethal damage from the earlier points. `None` (native) for banding (CR 702.22j) or a recipient with no ref.
    pub(crate) fn combat_damage(&mut self, game: &Game, me: PlayerId, divisions: &[DamageDivision]) -> Option<Answer> {
        if divisions.iter().any(|d| d.banding) {
            return None;
        }
        self.follow(game);
        let at = at(game);
        let mut order: Vec<(u16, usize)> = divisions.iter().enumerate().map(|(i, d)| (self.r(Some(d.source)), i)).collect();
        order.sort_unstable();
        // A trampler's defender with no ref is checked before any point is posed.
        let mut walkers = Vec::with_capacity(divisions.len());
        for d in divisions {
            walkers.push(if d.may_assign_to_defender { Some(self.defender_rec(game, &d.defender)?) } else { None });
        }
        let mut shares = Vec::new();
        for &(_, di) in &order {
            let d = &divisions[di];
            let mut recs: Vec<OptRec> = Vec::with_capacity(d.creatures.len() + 1);
            for &c in &d.creatures {
                recs.push(OptRec { kind: act::ASSIGN, target: self.r(Some(c)), owner: owner_of(game, c), ..OptRec::default() });
            }
            let walker = walkers[di];
            let mut got = vec![0u32; d.creatures.len() + 1];
            for _ in 0..d.damage {
                let lethal_held = d.creatures.iter().enumerate().all(|(i, _)| got[i] >= d.lethal.get(i).copied().unwrap_or(0));
                let mut offered = recs.clone();
                if lethal_held && let Some(w) = walker {
                    offered.push(w);
                }
                // Nothing to divide among (no live blocker, no defender): the engine's own amounts stand.
                let Some(i) = self.sess.decide(me.0, kind::DIVISION, 0, &offered, &at) else { break };
                got[i] += 1;
            }
            for (i, &c) in d.creatures.iter().enumerate() {
                shares.push((d.source, Some(c), got[i]));
            }
            if got[d.creatures.len()] > 0 {
                shares.push((d.source, None, got[d.creatures.len()]));
            }
        }
        Some(Answer::Shares(shares))
    }
}

/// Every candidate of `request`, when the pick must take them all: each step can add every candidate not yet
/// taken and the selection is complete only once all are taken.
fn forced_pick(game: &Game, request: &Request) -> Option<Vec<ObjectId>> {
    let mut chosen: Vec<ObjectId> = Vec::new();
    loop {
        let (cards, v) = selection_verdict(game, request, &chosen)?;
        let left: Vec<usize> = (0..cards.len()).filter(|&i| !chosen.contains(&cards[i])).collect();
        if left.is_empty() {
            return v.complete.then_some(chosen);
        }
        if v.complete || !left.iter().all(|&i| v.addable.get(i)) {
            return None;
        }
        chosen.push(cards[left[0]]);
    }
}

/// A colour's place in W U B R G (`canon.rs`, `MODE`).
fn color_index(c: Color) -> u16 {
    match c {
        Color::White => 0,
        Color::Blue => 1,
        Color::Black => 2,
        Color::Red => 3,
        Color::Green => 4,
    }
}
