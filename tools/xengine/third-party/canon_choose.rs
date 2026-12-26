//! The third-party glue's choice posers (split from `canon_glue.rs`, at its line budget): a choice of cards,
//! a scry or surveil, the order of one seat's triggers, a "you may", a chosen colour, a mode, an "unless you
//! pay" election and a blocked attacker's combat damage, each posed as gaussian's adapter poses the same ask (`crates/gx-bench/examples/xengine`). Compiled only inside the engine's checkout.

use third_party_engine::*;

use crate::canon::{REF_NONE, act, kind, seat_ref};
use crate::canon_glue::{Canon, at, owner_of, plain_effect};
use crate::canon_map::*;
use crate::{GameStats, Policy};
use crate::trace::ExceptionClass;

/// The first index partner B gives an ability that another object grants.
const GRANTED: u8 = 128;

impl Canon {
    /// Whether the seat can pay the spell `source`'s cost with the splice costs of `chosen` and of `card` added
    /// (CR 702.47a, 601.2f-h). A cost the glue does not follow (an `{X}`, a change of the cost) counts as payable.
    fn splice_payable(&mut self, game: &Game, me: PlayerId, source: ObjectId, chosen: &[ObjectId], card: ObjectId) -> bool {
        let def = game.cards.get(game.state.obj(source).card);
        let changed = !def.own_cost_changes.is_empty()
            || game.state.zone(Zone::BATTLEFIELD).iter().any(|&c| !game.cards.get(game.state.obj(c).card).cost_changes.is_empty());
        if def.cost.x != 0 || changed {
            return true;
        }
        let mut total = def.cost;
        for &c in chosen.iter().chain([&card]) {
            match game.cards.get(game.state.obj(c).card).splice {
                Some(s) => total = total.plus(&s),
                None => return true,
            }
        }
        self.total_payable(game, me, &total)
    }

    /// A choice of cards as gaussian's pick list: one `PICK` decision per card, its options every card that
    /// may be added now (the engine's own rule says which) and `DONE` once the cards chosen are an answer;
    /// it ends at `DONE` or when nothing more may be added. `None` (an `X` written) when the list can
    /// neither grow nor close.
    pub(crate) fn picks(&mut self, game: &Game, me: PlayerId, purpose: u64, request: &Request) -> Option<Answer> {
        let why = match &request.kind {
            RequestKind::ChooseCards { purpose, .. } => format!("{purpose:?}"),
            _ => String::new(),
        };
        self.follow(game);
        let at = at(game);
        // "Untap up to two lands": only a tapped permanent can be untapped (CR 701.26b, 608.2d).
        let untaps = matches!(&request.kind, RequestKind::ChooseCards { purpose, .. } if format!("{purpose:?}") == "Untap");
        // A pick that must take every candidate has one outcome: no decision (grain rule 3): "each player sacrifices N"
        // with N on the battlefield, a cost that taps or sacrifices the only two. Any choice with a numeric goal
        // (power, mana value, mana symbols, etc.) is excluded: cards have distinct weights and gaussian poses it.
        if !matches!(request.kind, RequestKind::DiscardToHandSize { .. } | RequestKind::TapToReduce { .. })
            && !has_goal(request)
            && let Some(all) = forced_pick(game, request)
        {
            // All of them, but their owner orders what goes on a library (CR 401.4).
            return Some(Answer::Cards(self.put_order(game, me, &why, all)));
        }
        if let Some(keep) = misread_legend(game, request) {
            let kept = self.r(keep.first().copied());
            self.sess.side(&worked_round_line(self.sess.game, self.sess.k, 6129, me.0, kept));
            return Some(Answer::Cards(keep));
        }
        let mut chosen: Vec<ObjectId> = Vec::new();
        loop {
            // Creatures tapped for their power: crew and saddle's total (partner B's choice of cards whose goal is power), or
            // harmonize's one creature, which takes nothing off unless chosen (CR 702.122a, 702.171a, 702.180a).
            let tapped_for_power = match &request.kind {
                RequestKind::TapToReduce { cards, powers, .. } => Some((cards, powers.clone(), 0)),
                _ => power_goal(request),
            };
            let (cards, addable, complete): (Vec<ObjectId>, Vec<bool>, bool) = match (&request.kind, tapped_for_power) {
                (RequestKind::DiscardToHandSize { count, hand }, _) => {
                    let room = chosen.len() < *count as usize;
                    (hand.clone(), hand.iter().map(|c| room && !chosen.contains(c)).collect(), !room)
                }
                (_, Some((cards, powers, minimum))) => {
                    let picked: Vec<usize> = chosen.iter().filter_map(|c| cards.iter().position(|x| x == c)).collect();
                    let total: i32 = picked.iter().map(|&i| powers[i]).sum();
                    // While every creature that helps is needed there is no choice.
                    let left: Vec<i32> = powers.iter().enumerate().map(|(i, &p)| if picked.contains(&i) { 0 } else { p.max(0) }).collect();
                    if let Some(needed) = needed_power(&left, minimum - total) {
                        chosen.extend(needed.into_iter().map(|i| cards[i]));
                        continue;
                    }
                    let (addable, complete) = power_picks(&powers, &picked, minimum);
                    (cards.clone(), addable, complete)
                }
                _ => {
                    let (cards, v) = selection_verdict(game, request, &chosen)?;
                    let add: Vec<bool> = (0..cards.len()).map(|i| v.addable.get(i)).collect();
                    let is_tapped: Vec<bool> = cards.iter().map(|&c| !untaps || game.state.obj(c).tapped).collect();
                    let mut open = match untap_picks(&add, &is_tapped, v.complete) {
                        Ok(open) => open,
                        Err(i) => {
                            chosen.push(cards[i]);
                            continue;
                        }
                    };
                    // A splice card whose cost the spell's total cost could not pay with it is not offered (CR 702.47a, 601.2f-h),
                    // as gaussian lists it (`control/cast/splice.rs`): with none left, no decision.
                    if let RequestKind::ChooseCards { source, purpose: Purpose::Splice, .. } = &request.kind {
                        let before = open.iter().filter(|&&t| t).count();
                        for (i, &c) in cards.iter().enumerate() {
                            open[i] = open[i] && self.splice_payable(game, me, *source, &chosen, c);
                        }
                        if before > 0 && !open.contains(&true) {
                            self.sess.elided += 1;
                        }
                    }
                    (cards, if v.complete || open.contains(&true) { open } else { add }, v.complete)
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
                    return Some(Answer::Cards(self.put_order(game, me, &why, chosen)));
                }
                self.sess.exception(ExceptionClass::Unencodable, "pick list cannot close");
                return None;
            }
            if complete {
                recs.push(OptRec::new(act::DONE));
            }
            let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at).unwrap_or(0);
            if recs[i].kind == act::DONE {
                return Some(Answer::Cards(self.put_order(game, me, &why, chosen)));
            }
            chosen.push(ids[i]);
        }
    }

    /// Cards put together on top of a library, or on its bottom, are ordered by their owner (CR 401.4): one `PICK` per
    /// card, the first put first, so that the last ends outermost.
    fn put_order(&mut self, game: &Game, me: PlayerId, why: &str, cards: Vec<ObjectId>) -> Vec<ObjectId> {
        if !matches!(why, "PutOnTop" | "PutOnBottom") {
            return cards;
        }
        let put = self.ordered(game, me, &cards);
        self.put_top = if why == "PutOnTop" { put.clone() } else { Vec::new() };
        put
    }

    /// `cards` in the order their owner puts them on one end of a library (`canon_map::put_in_order`).
    fn ordered(&mut self, game: &Game, me: PlayerId, cards: &[ObjectId]) -> Vec<ObjectId> {
        let recs = self.card_refs(game, cards);
        put_in_order(&mut self.sess, me.0, &recs, &at(game)).into_iter().map(|i| cards[i]).collect()
    }

    fn card_refs(&mut self, game: &Game, cards: &[ObjectId]) -> Vec<(u16, Option<u8>)> {
        cards.iter().map(|&c| (self.r(Some(c)), owner_of(game, c))).collect()
    }

    /// Partner B's second request for cards just ordered by [`Self::put_order`] (moved from a graveyard, say): where in
    /// the library, with its top the only place, the top card first. It is the same order, and no second decision.
    pub(crate) fn put_on_top(&mut self, cards: &[ObjectId], dests: &[Destination]) -> Option<Answer> {
        let mut put = std::mem::take(&mut self.put_top);
        let [only] = dests else { return None };
        if only.kind != DestinationKind::LibraryTop || put.len() != cards.len() || !cards.iter().all(|c| put.contains(c)) {
            return None;
        }
        put.reverse();
        Some(Answer::Placements { placements: vec![put], shuffle: false })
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

    /// Each of the asked seat's waiting triggers' event key (`canon_map::event_key`, CR 603.2), in the request's order:
    /// the seat its event names when partner B keeps that player, else the ref of the object it keeps. The request names
    /// no event and partner B's waiting list is gone by then, so the triggers are put on the stack of a copy in the
    /// request's order and each new item's subject read. Modes and targets asked on the way (CR 603.3c, 603.3d) get
    /// their first legal answer there: they do not change which event a trigger is of. An ability none of whose
    /// triggers has a legal target needs no key. Where only some were put there, each of that ability is tried once as
    /// the first of the order: with fewer unchosen modes than triggers the rest have none to choose (CR 603.3c), and the
    /// first always has one. Where that does not tell either ([`events_told_apart`]), a trace exception.
    fn event_subjects(&mut self, game: &Game, request: &Request, sources: &[ObjectId], abilities: &[AbilityRef]) -> Vec<u32> {
        let n = sources.len();
        let want: Vec<(ObjectId, AbilityRef)> = sources.iter().copied().zip(abilities.iter().copied()).collect();
        let subjects: Option<Vec<Option<Target>>> = put_on_stack(game, request, (0..n as u32).collect()).and_then(|(put, _)| {
            let got: Vec<(ObjectId, AbilityRef)> = put.iter().map(|&(t, _)| t).collect();
            let slots = placed_slots(&want, &got)?;
            let mut subjects: Vec<Option<Target>> = slots.iter().map(|s| match s { Placed::At(k) => Some(put[*k].1), _ => None }).collect();
            for i in (0..n).filter(|&i| slots[i] == Placed::Unclear && !want[..i].contains(&want[i])) {
                let same: Vec<usize> = (i..n).filter(|&j| want[j] == want[i]).collect();
                let as_first = |&j: &usize| {
                    let (put, by_mode) = put_on_stack(game, request, order_from(n, j))?;
                    put.first().filter(|(t, _)| *t == want[j]).map(|&(_, subject)| (subject, by_mode))
                };
                let tries: Vec<(Target, bool)> = same.iter().map(as_first).collect::<Option<_>>()?;
                if !events_told_apart(&tries.iter().map(|t| (subject_id(&t.0), t.1)).collect::<Vec<_>>()) {
                    return None;
                }
                same.iter().zip(&tries).for_each(|(&j, t)| subjects[j] = Some(t.0));
            }
            Some(subjects)
        });
        let Some(subjects) = subjects else {
            self.sess.exception(ExceptionClass::Unencodable, "trigger order: some triggers of one ability are not placed");
            return vec![0; n];
        };
        self.name_made(subjects.iter().filter_map(|t| match t { Some(Target::Object(o)) => Some(*o), _ => None }));
        subjects.into_iter().map(|t| match t { Some(Target::Object(o)) => event_key(0, self.r(Some(o))), Some(Target::Player(p)) => event_key(p.0 + 1, 0), _ => 0 }).collect()
    }

    /// Gives refs to those of `named` that have none, in the order they were made: a token that died before any
    /// request is numbered when a trigger names it (CR 111.7), as gaussian does.
    fn name_made(&mut self, named: impl Iterator<Item = ObjectId>) {
        let mut fresh: Vec<ObjectId> = named.filter(|&o| self.refs.get(o).is_none()).collect();
        fresh.sort_by_key(|o| o.0);
        for o in fresh {
            self.r(Some(o));
        }
    }

    /// The order one seat's triggers go on the stack (CR 603.3b) as gaussian's: one `ORDER` decision per trigger still
    /// to place, its source in `a` (`REF_NONE` for none) and its occurrence in `x`, the index from 0 among the same
    /// source's triggers still unplaced at that decision. Each trigger's modes and targets come before the next
    /// `ORDER` (CR 603.3c, 603.3d; grain rule 6). This engine asks for them after the whole order, so they are posed
    /// here on a copy of the game and the answers kept in `self.early` for the requests that follow.
    pub(crate) fn order(&mut self, game: &Game, p: &mut Policy, request: &Request, sources: &[ObjectId], abilities: &[AbilityRef], st: &mut GameStats) -> Answer {
        let me = request.player;
        self.follow(game);
        let at = at(game);
        let mut rows: Vec<(u16, Option<u8>)> = Vec::with_capacity(sources.len());
        self.name_made(sources.iter().copied().filter(|&s| s != ObjectId::NONE && game.cards.get(game.state.obj(s).card).name != "(rules)"));
        for &s in sources {
            // A trigger of a designation (the monarch's, CR 725.2) has no source: partner B names its rules object.
            let (r, owner) = if s == ObjectId::NONE || game.cards.get(game.state.obj(s).card).name == "(rules)" { (REF_NONE, None) } else { (self.r(Some(s)), owner_of(game, s)) };
            rows.push((r, owner));
        }
        let refs: Vec<u16> = rows.iter().map(|row| row.0).collect();
        // Of one source's triggers, those another object grants it are numbered before its own, and those as they are
        // printed (`canon.rs` grain rule 6): partner B lists a keyword's where its definition does. Instances of one
        // ability are numbered by the seat their event names, then the ref of its object, event order breaking ties.
        let places: Vec<usize> = (0..rows.len())
            .map(|i| abilities.get(i).filter(|a| a.index < GRANTED).map_or(0, |&a| 1 + printed_line(game.cards.get(a.card).text, game.cards.ability(a).text())))
            .collect();
        // Read only where two triggers share a source and a place: the one case the refs order.
        let tied = (0..refs.len()).any(|i| (0..i).any(|j| (refs[j], places[j]) == (refs[i], places[i])));
        let subjects = if tied { self.event_subjects(game, request, sources, abilities) } else { vec![0; refs.len()] };
        let mut left = order_by_event_ref(&places, &subjects);
        let mut placed = Vec::with_capacity(rows.len());
        let mut early: Vec<Answer> = Vec::new();
        // The stack while the next trigger's own choices are made (CR 603.3c, 603.3d): grown by those placed before it, and
        // not by one that had no mode or target to choose and was removed.
        let mut before = game.state.stack.len();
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
            let i = left.remove(j);
            placed.push(i);
            let mut copy = game.clone();
            let order = placed.iter().chain(&left).copied().collect();
            if copy.answer(request.id, me, Answer::Order(order)).is_err() || !early.iter().all(|a| answer_next(&mut copy, me, a.clone())) {
                before += 1;
                continue;
            }
            // With this one removed the stack is the same when the next one asks: only its own source's question is its.
            let (source, ability) = (sources[i as usize], abilities.get(i as usize).copied());
            let asks = move |copy: &Game| copy.pending().filter(|r| r.player == me && copy.state.stack.len() == before && placement_source(r).is_none_or(|s| s == source)).cloned();
            while let Some(asked) = asks(&copy) {
                if !matches!(asked.kind, RequestKind::ChooseTarget { .. } | RequestKind::ChooseModes { .. }) {
                    break;
                }
                let a = self.answer(&copy, p, &asked, st);
                if !answer_next(&mut copy, me, a.clone()) {
                    break;
                }
                early.push(a);
            }
            let there = copy.state.stack.get(before).is_some_and(|item| item.object == source && ability.is_none_or(|a| a == item.ability));
            before += usize::from(there || asks(&copy).is_some());
        }
        placed.extend(left);
        self.early = early.into();
        Answer::Order(placed)
    }

    /// Which of several replacement or prevention effects applies first (CR 616.1, 614.1, 702.52a), as gaussian's
    /// `REPLACE`: one option per effect, its source in `a` and the affected object in `b` (the asked player where the
    /// event is about none; `canon.rs` "Replacement order"), plus `DONE` when every listed effect is optional.
    /// Effects gaussian leaves unasked ([`crate::canon_glue::alike`]) are not asked here either (the first applies); equal
    /// effects beside another are one option on both sides ([`Self::effect_names`]).
    pub(crate) fn replacement(&mut self, game: &Game, request: &Request, me: PlayerId, sources: &[ObjectId], hints: &[std::borrow::Cow<'static, str>], subject: Option<ObjectId>) -> Answer {
        if crate::canon_glue::alike(game, sources, hints, subject) {
            return Answer::Index(0);
        }
        let Some(named) = self.effect_names(game, sources, hints, subject) else {
            self.sess.exception(ExceptionClass::Unencodable, "replacement order: equal effects shown as one");
            return Answer::Index(0);
        };
        let optional: Vec<bool> = sources.iter().enumerate().map(|(i, &s)| replacement_is_optional(game, request, me, i, s)).collect();
        let all_optional = !optional.is_empty() && optional.iter().all(|&o| o);
        self.follow(game);
        // Of one source's shields with the same left, whichever is used changes nothing (CR 615.7): one option. So are the
        // effects of one ability there several times over (CR 616.1), where they are not one already.
        let mut kept = without_twins(sources.len(), &|i, j| {
            hints[i] == hints[j]
                && !optional[i]
                && (sources[i] == sources[j] && equal_effects(game, sources[i], subject, me) || named[i] == named[j] && plain_effect(game, sources[i], &hints[i]))
        });
        if let Some(idle) = self.idle_own_entry(game, me, sources, subject) {
            kept.retain(|&i| i != idle);
        }
        if kept.len() == 1 && sources.len() > 1 && !optional[kept[0]] {
            return Answer::Index(kept[0] as u8);
        }
        let b = subject.map_or(seat_ref(me.0), |s| self.r(Some(s)));
        let recs: Vec<_> = self.card_refs(game, &named).into_iter().enumerate().filter(|(i, _)| kept.contains(i)).map(|(_, r)| r).collect();
        match decide_replace(&mut self.sess, me.0, &recs, b, all_optional, &at(game)).map(|i| kept[i]) {
            Some(i) => {
                if optional[i] {
                    self.pending_replace = Some(PendingReplace::Apply { seat: me.0, source: sources[i] });
                }
                Answer::Index(i as u8)
            }
            None => {
                self.pending_replace = Some(PendingReplace::Decline { seat: me.0, remaining: sources.to_vec() });
                Answer::Index(0)
            }
        }
    }

    /// Which effect is the entering permanent's own and changes nothing whatever the order, so that it is no option
    /// (`canon.rs` "Replacement order", CR 616.1): counters for an X of 0, "enters tapped unless" whose condition is
    /// met, or conditional counters whose condition is unmet.
    fn idle_own_entry(&mut self, game: &Game, me: PlayerId, sources: &[ObjectId], subject: Option<ObjectId>) -> Option<usize> {
        let own = subject?;
        let mut at = (0..sources.len()).filter(|&i| sources[i] == own);
        let (Some(i), None) = (at.next(), at.next()) else { return None };
        if sources.len() < 2 {
            return None;
        }
        let text = game.cards.get(game.state.obj(own).card).text;
        let after_others = || {
            let mut copy = game.clone();
            while let Some((id, j)) = copy.pending().filter(|r| r.player == me).and_then(|r| match &r.kind {
                RequestKind::ChooseReplacement { sources, subject, .. } if *subject == Some(own) => Some((r.id, sources.iter().position(|&s| s != own)?)),
                _ => None,
            }) {
                copy.answer(id, me, Answer::Index(j as u8)).ok()?;
            }
            let now = follow_obj(&copy, own);
            copy.state.zone(Zone::BATTLEFIELD).contains(&now).then_some((copy, now))
        };
        match own_entry(text)? {
            OwnEntry::XCounters => {
                let r = self.r(Some(own));
                (self.cast_x.get(&r) == Some(&0)).then_some(i)
            }
            OwnEntry::TappedUnless => {
                let (copy, now) = after_others()?;
                if !copy.state.obj(now).tapped {
                    return Some(i);
                }
                let who = game.state.obj(own).controller;
                let tap_only = |s: ObjectId| {
                    let t = game.cards.get(game.state.obj(s).card).text.to_ascii_lowercase();
                    t.contains("enter tapped") || t.contains("enters tapped")
                };
                let same = copy.state.obj(now).controller == who && copy.state.obj(now).card == game.state.obj(own).card;
                if !same || !sources.iter().enumerate().all(|(k, &s)| k == i || tap_only(s)) {
                    return None;
                }
                let mine = || game.state.zone(Zone::BATTLEFIELD).iter().copied().filter(|&o| o != own && game.state.obj(o).controller == who);
                let lands = mine().filter(|&o| game.chars(o).types.has(CardType::Land)).count();
                let has_sub = |sub: &str| {
                    mine().any(|o| format!("{:?}", game.cards.get(game.state.obj(o).card).subtypes).split(|ch: char| !ch.is_ascii_alphanumeric()).any(|w| w == sub))
                };
                tapped_unless_met(text, lands, has_sub).then_some(i)
            }
            OwnEntry::CountersIf(k) => {
                let (copy, now) = after_others()?;
                let kind = [CounterKind::PlusOne, CounterKind::MinusOne, CounterKind::Loyalty, CounterKind::Charge][k as usize];
                (copy.state.obj(now).counters(kind) == 0).then_some(i)
            }
        }
    }

    /// The object that names each effect of a `ChooseReplacement` in its option: of an ability that several permanents of one
    /// card and controller have the one with the lowest ref ([`first_copy`]), of any other effect its own source. `None`
    /// where an option stands for several effects and which is not known.
    fn effect_names(&mut self, game: &Game, sources: &[ObjectId], hints: &[std::borrow::Cow<'static, str>], subject: Option<ObjectId>) -> Option<Vec<ObjectId>> {
        self.follow(game);
        let whose = |o: ObjectId| (game.state.obj(o).card, game.state.obj(o).controller);
        let mut named = Vec::new();
        for (&s, h) in sources.iter().zip(hints) {
            let (base, n) = identical_effects(h)?;
            // The entering permanent's own effect is its own (CR 614.12), and a shield its maker's.
            if subject == Some(s) || !plain_effect(game, s, base) {
                (n == 1).then(|| named.push(s))?;
                continue;
            }
            let field: Vec<ObjectId> = game.state.zone(Zone::BATTLEFIELD).iter().copied().filter(|&o| plain_effect(game, o, base)).collect();
            let copies: Vec<ObjectId> = field.iter().copied().filter(|&o| whose(o) == whose(s)).collect();
            let refs: Vec<u16> = copies.iter().map(|&o| self.r(Some(o))).collect();
            named.push(match first_copy(&refs, n, copies.len() < field.len()) {
                Some(i) => copies[i],
                None if n == 1 => s,
                None => return None,
            });
        }
        Some(named)
    }

    /// A lone optional draw replacement (dredge, CR 702.52a; "if you would draw a card, you may ... instead",
    /// CR 614.1, 121.6), as gaussian's `REPLACE` / `DONE` (`decide_replace`): `source` in `a`, drawing seat `me` in `b`.
    /// `None` when `request` is not an optional draw replacement so ordinary `May` handling runs.
    pub(crate) fn optional_draw_replace(&mut self, game: &Game, request: &Request, me: PlayerId, source: ObjectId) -> Option<Answer> {
        let card = game.cards.get(game.state.obj(source).card);
        let text_match = is_optional_draw_replacement(card.text) || card.replacements.iter().any(|r| r.optional.is_some());
        if !text_match && !game.state.zone(Zone::graveyard(me)).contains(&source) {
            return None;
        }
        let top = game.state.library_cards(me).next();
        let mut decline = game.clone();
        decline.answer(request.id, me, Answer::No).ok()?;
        let draws_on_no = match top {
            Some(t) => decline.state.zone(Zone::hand(me)).contains(&follow_obj(&decline, t)),
            None => decline.pending().is_none(),
        };
        if !draws_on_no {
            return None;
        }
        let mut accept = game.clone();
        accept.answer(request.id, me, Answer::Yes).ok()?;
        if top.is_some_and(|t| accept.state.zone(Zone::hand(me)).contains(&follow_obj(&accept, t))) {
            return None;
        }
        if !text_match
            && !(accept.state.zone(Zone::hand(me)).contains(&follow_obj(&accept, source))
                && accept.state.library_cards(me).count() < game.state.library_cards(me).count())
        {
            return None;
        }
        self.follow(game);
        let cand = [(self.r(Some(source)), owner_of(game, source))];
        Some(if decide_replace(&mut self.sess, me.0, &cand, seat_ref(me.0), true, &at(game)).is_some() { Answer::Yes } else { Answer::No })
    }

    /// Whose damage a prevention shield prevents (CR 615.7), as gaussian asks it (`canon.rs` "Replacement order"): one
    /// `NUMBER` per source in ascending ref, how much of its damage the shield prevents. Partner B asks which source's
    /// damage it prevents whole first, then the next, so only what such an order reaches is listed; the order that reaches
    /// the split chosen answers this ask and the later ones of the same shield in this step, each with what is left. `None` when the damage is not known.
    pub(crate) fn shield_split(&mut self, game: &Game, me: PlayerId, by: ObjectId, left: u32, cards: &[ObjectId], request: &Request) -> Option<Answer> {
        let now = (at(game).turn, at(game).step, by, left);
        if let Some((key, order)) = self.shield_order.as_mut().filter(|(key, _)| *key == now)
            && let Some(i) = order.iter().position(|c| cards.contains(&c.0))
        {
            let (c, dealt) = order[i];
            order.drain(..=i);
            key.3 -= dealt.min(left);
            return Some(Answer::Cards(vec![c]));
        }
        let dealt = shield_damage(game, request, by, cards).filter(|_| cards.len() <= 6)?;
        let mut src: Vec<(u16, usize)> = cards.iter().enumerate().map(|(i, &c)| (self.r(Some(c)), i)).collect();
        src.sort_unstable();
        let by_ref: Vec<(usize, u32)> = src.iter().map(|&(_, i)| (i, dealt[i])).collect();
        let mut ways = shield_ways(&by_ref, left);
        for (r, i) in src {
            let mut xs: Vec<u32> = ways.iter().map(|w| w.1[i]).collect();
            xs.sort_unstable();
            xs.dedup();
            let owner = owner_of(game, cards[i]);
            let recs: Vec<OptRec> = xs.iter().map(|&x| OptRec { kind: act::NUMBER, source: r, mode: x as u16, owner, ..OptRec::default() }).collect();
            let k = self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game))?;
            ways.retain(|w| w.1[i] == xs[k]);
        }
        self.shield_order = Some((now, ways.first()?.0.iter().map(|&i| (cards[i], dealt[i])).collect()));
        self.shield_split(game, me, by, left, cards, request)
    }

    /// A "you may" as gaussian's `YES` / `NO` choose.
    pub(crate) fn may(&mut self, game: &Game, me: PlayerId, purpose: u64) -> Option<Answer> {
        let recs = [OptRec::new(act::YES), OptRec::new(act::NO)];
        let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game)).unwrap_or(0);
        Some(if recs[i].kind == act::YES { Answer::Yes } else { Answer::No })
    }

    /// A "you may" whose subject is the one object `subject` it would move (CR 608.2d, 601.2), as gaussian's pick list of
    /// that object (ref and owner) and `DONE` (`decide_may_object`); `DONE` answers no.
    pub(crate) fn may_object(&mut self, game: &Game, me: PlayerId, subject: ObjectId) -> Answer {
        self.follow(game);
        let at_subject = (self.r(Some(subject)), owner_of(game, subject));
        if decide_may_object(&mut self.sess, me.0, at_subject, &at(game)) { Answer::Yes } else { Answer::No }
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
    /// `x` the mode's printed ordinal, a mode already chosen not offered again, nor one whose own cost cannot be paid
    /// beside those chosen (`mode_sets`).
    pub(crate) fn modes(&mut self, game: &Game, me: PlayerId, purpose: u64, eligible: &[u32], least: usize, most: usize, paws: Option<(u32, Vec<u32>)>) -> Option<Answer> {
        let mut left: Vec<u32> = eligible.to_vec();
        left.sort_unstable();
        left.dedup();
        if let Some((budget, weights)) = paws {
            return self.paw_modes(game, me, purpose, &left, budget, &weights);
        }
        let mut chosen = Vec::new();
        for n in 0..most.max(least).min(left.len()) {
            let taken = chosen.iter().fold(0u32, |set, &m: &u32| set | 1 << m);
            let offered: Vec<u32> = left.iter().copied().filter(|&m| self.mode_sets.as_ref().is_none_or(|sets| sets.contains(&(taken | 1 << m)))).collect();
            let mut recs: Vec<OptRec> = offered.iter().map(|&m| OptRec { mode: m as u16, ..OptRec::new(act::MODE) }).collect();
            // "Choose one or more": the choice may stop once it has the fewest (CR 700.2d).
            if n >= least {
                recs.push(OptRec::new(act::DONE));
            }
            let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game))?;
            if recs[i].kind == act::DONE {
                break;
            }
            chosen.push(offered[i]);
            left.retain(|&m| m != offered[i]);
        }
        Some(Answer::Modes(chosen.into_iter().map(|m| m as u8).collect()))
    }

    /// Modes that cost pawprints and may be chosen again (CR 700.2d, 700.2i), as gaussian poses them: one `MODE` pick
    /// at a time over the modes whose weight still fits the budget, a chosen one offered again, and `DONE`.
    fn paw_modes(&mut self, game: &Game, me: PlayerId, purpose: u64, left: &[u32], budget: u32, weights: &[u32]) -> Option<Answer> {
        let (mut chosen, mut spent) = (Vec::new(), 0);
        loop {
            let fits: Vec<u32> = left.iter().copied().filter(|&m| weights.get(m as usize).is_some_and(|w| spent + w <= budget)).collect();
            if fits.is_empty() {
                break;
            }
            let mut recs: Vec<OptRec> = fits.iter().map(|&m| OptRec { mode: m as u16, ..OptRec::new(act::MODE) }).collect();
            recs.push(OptRec::new(act::DONE));
            let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game))?;
            if recs[i].kind == act::DONE {
                break;
            }
            spent += weights[fits[i] as usize];
            chosen.push(fits[i] as u8);
        }
        Some(Answer::Modes(chosen))
    }

    /// An "unless you pay" (CR 118.12) as the contract's `UNLESS` election, `PAY` or `DECLINE`, purpose 0, or with
    /// `may` (a "you may pay") the ordinary `YES` / `NO` choose. Single-object choices by the source's controller
    /// are collapsed into one `PICK` / `DONE` list by [`Self::collapse_optional_pick`] first; this handles mana,
    /// life, multi-object and another player's payments. `Some(true)` to pay; `None` (native) without a decline option.
    pub(crate) fn unless(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], may: bool) -> Option<bool> {
        options.iter().find(|o| o.kind == ActionKind::DeclineCost)?;
        let (recs, ask) = if may {
            ([OptRec::new(act::YES), OptRec::new(act::NO)], kind::CHOOSE)
        } else {
            ([OptRec::new(act::PAY), OptRec::new(act::DECLINE)], kind::UNLESS)
        };
        Some(self.sess.decide(me.0, ask, 0, &recs, &at(game))? == 0)
    }

    /// Collapses a two-step optional or unless single-object choice by `source`'s controller (CR 608.2d,
    /// 118.12, 701.21a, 701.9a) into one `CHOOSE` pick list (`PICK` per candidate, plus `DONE`, purpose `0`):
    /// probes `accept` on a clone; when game state did not mutate and the immediate follow-up is a single-object
    /// `ChooseCards` for the same seat (not a compound cost that asks `PayCosts` afterwards), poses the pick
    /// list once, remembers the picked card in `self.pending_pick`, and answers the first request with `accept`
    /// (or `decline` on `DONE` or with zero candidates, matching gaussian's `Choose::run`). Returns `None` when
    /// the prompt is not a single-object choice (mana, life, self-sacrifice, multi-object, another player's
    /// payment, or an effect that acts before asking to pick).
    pub(crate) fn collapse_optional_pick(
        &mut self,
        game: &Game,
        request: &Request,
        source: ObjectId,
        accept: impl Fn() -> Answer,
        decline: Answer,
    ) -> Option<Answer> {
        let me = request.player;
        if game.state.obj(source).controller != me {
            return None;
        }
        let mut probe = game.clone();
        if probe.answer(request.id, me, accept()).is_err() || state_mutated(game, &probe) {
            return None;
        }
        let follow = probe.pending().cloned()?;
        if follow.player != me {
            return None;
        }
        let RequestKind::ChooseCards { source: follow_source, rule, .. } = &follow.kind else {
            return None;
        };
        if !matches!(rule.count, Count::Exactly(1) | Count::AsManyAsCan(1) | Count::UpTo(1)) {
            return None;
        }
        let (cards, v) = selection_verdict(&probe, &follow, &[])?;
        let cands: Vec<ObjectId> = cards
            .into_iter()
            .enumerate()
            .filter(|&(i, _)| v.addable.get(i))
            .map(|(_, c)| c)
            .collect();
        // A compound cost ("sacrifice a creature and pay {2}") asks `PayCosts` after the pick; keep YES/NO or UNLESS.
        if let Some(&first) = cands.first() {
            let mut after_pick = probe.clone();
            if after_pick.answer(follow.id, me, Answer::Cards(vec![first])).is_ok()
                && matches!(after_pick.pending().map(|r| &r.kind), Some(RequestKind::PayCosts { .. }))
            {
                return None;
            }
        }
        self.follow(game);
        let cand_recs: Vec<(u16, Option<u8>)> = cands.iter().map(|&c| (self.r(Some(c)), owner_of(game, c))).collect();
        if let Some(i) = decide_optional_pick(&mut self.sess, me.0, 0, &cand_recs, &at(game)) {
            self.pending_pick = Some(PendingPick { seat: me.0, source: *follow_source, card: cands[i] });
            Some(accept())
        } else {
            Some(decline)
        }
    }

    /// "That player may sacrifice a land. If they do, ..." asked of a player who does not control the resolving item:
    /// partner B asks for up to one card at once, gaussian `YES` / `NO` and then the card (`decide_anothers_pick`).
    pub(crate) fn anothers_sacrifice(&mut self, game: &Game, me: PlayerId, request: &Request) -> Answer {
        let Some((cards, v)) = selection_verdict(game, request, &[]) else { return Answer::Cards(Vec::new()) };
        let cands: Vec<ObjectId> = cards.into_iter().enumerate().filter(|&(i, _)| v.addable.get(i)).map(|(_, c)| c).collect();
        self.follow(game);
        let recs = self.card_refs(game, &cands);
        Answer::Cards(decide_anothers_pick(&mut self.sess, me.0, &recs, &at(game)).map(|i| cands[i]).into_iter().collect())
    }

    /// Whether `a` and `b` leave the game asking the same thing in the same state: an "unless you discard an artifact
    /// card" with none in hand asks for the two cards either way. Such a choice is none, and gaussian poses none.
    pub(crate) fn same_outcome(game: &Game, request: &Request, a: Answer, b: Answer) -> bool {
        let (mut x, mut y) = (game.clone(), game.clone());
        x.answer(request.id, request.player, a).is_ok()
            && y.answer(request.id, request.player, b).is_ok()
            && !state_mutated(&x, &y)
            && match (x.pending(), y.pending()) {
                (Some(p), Some(q)) => p.player == q.player && format!("{:?}", p.kind) == format!("{:?}", q.kind),
                _ => false,
            }
    }

    /// Cards looked at and split among places (CR 701.20a, 401.4, 701.62a manifest dread) as gaussian asks it: the
    /// cards of each place but the one that takes the rest, in the request's order, one `PICK` per card and `DONE` once
    /// the fewest are chosen; then, where the rest go back to the library "in any order" (`any_order`, or nothing else is
    /// asked), that order, one `PICK` per card, the last put outermost; then "you may shuffle". Partner B takes the order
    /// from the answer and does not say whether the card asks for one. `None` (native) for any other shape.
    pub(crate) fn looked(&mut self, game: &Game, me: PlayerId, purpose: u64, cards: &[ObjectId], dests: &[Destination], may_shuffle: bool, any_order: bool) -> Option<Answer> {
        use DestinationKind::{BattlefieldFaceDown, Exile, Graveyard, Hand, LibraryBottom, LibraryTop};
        let rest = dests.iter().rposition(|d| d.max as usize >= cards.len() && cards.iter().all(|c| d.eligible.contains(c)))?;
        let library = matches!(dests[rest].kind, LibraryTop | LibraryBottom);
        if !library && (dests.len() == 1 || !matches!(dests[rest].kind, Graveyard | Exile | Hand)) {
            return None;
        }
        let one_place = |d: &Destination| matches!(d.kind, Hand | Exile | Graveyard | BattlefieldFaceDown) || d.max <= 1;
        if !dests.iter().enumerate().all(|(i, d)| i == rest || one_place(d)) {
            return None;
        }
        self.follow(game);
        let mut left = cards.to_vec();
        let mut placements = vec![Vec::new(); dests.len()];
        for (i, d) in dests.iter().enumerate().filter(|&(i, _)| i != rest) {
            let may: Vec<ObjectId> = d.eligible.iter().copied().filter(|c| left.contains(c)).collect();
            let recs = self.card_refs(game, &may);
            placements[i] = pick_some(&mut self.sess, me.0, purpose, &recs, d.min as usize, d.max as usize, &at(game)).into_iter().map(|j| may[j]).collect();
            left.retain(|c| !placements[i].contains(c));
        }
        if library && (any_order || dests.len() == 1) {
            left = self.ordered(game, me, &left);
            // The card put on top last is the top one, which partner B names first.
            if dests[rest].kind == LibraryTop {
                left.reverse();
            }
        }
        placements[rest] = left;
        let shuffle = may_shuffle && matches!(self.may(game, me, purpose), Some(Answer::Yes));
        Some(Answer::Placements { placements, shuffle })
    }

    /// "You may have this enter as a copy of" a permanent (CR 614.1c, 707.2): partner B asks whether, then which, and not
    /// which when there is one. gaussian's is the optional pick of one object (`canon.rs`): the candidates are read off a
    /// copy of the game that says yes, and the one picked answers the second question. `None` where they cannot be read.
    /// A copy of a card with the same ability is asked again (CR 707.5, 614.12); the permanent already copied would change
    /// nothing, so gaussian does not offer it a second time (CR 733.2), and asks nothing when no other is left.
    pub(crate) fn enter_as_copy(&mut self, game: &Game, request: &Request, source: ObjectId) -> Option<Answer> {
        let me = request.player;
        let mut probe = game.clone();
        probe.answer(request.id, me, Answer::Yes).ok()?;
        let which = match probe.pending().map(|r| (r.player, &r.kind)) {
            Some((p, RequestKind::ChooseTarget { purpose: Purpose::CopyWhich, candidates, .. })) if p == me => {
                candidates.iter().filter_map(|t| t.object()).collect()
            }
            _ => {
                // One candidate: the permanent whose card the copy now has, once what that card asks as it enters is answered.
                let before = game.state.zone(Zone::BATTLEFIELD);
                let new = |g: &Game| g.state.zone(Zone::BATTLEFIELD).iter().copied().find(|o| !before.contains(o));
                for _ in 0..4 {
                    if new(&probe).is_some() {
                        break;
                    }
                    let a = first_entry(probe.pending().filter(|r| r.player == me)?)?;
                    answer_next(&mut probe, me, a);
                }
                let entered = new(&probe)?;
                let card = probe.chars(entered).card;
                before.iter().copied().filter(|&o| game.chars(o).card == card).collect::<Vec<_>>()
            }
        };
        if which.is_empty() {
            return None;
        }
        let which: Vec<(ObjectId, CardId)> = which.into_iter().map(|w| (w, game.chars(w).card)).collect();
        let which = not_copied_yet(source, &which, &self.copied);
        self.follow(game);
        let recs = self.card_refs(game, &which.iter().map(|w| w.0).collect::<Vec<_>>());
        Some(match decide_optional_pick(&mut self.sess, me.0, 0, &recs, &at(game)) {
            Some(i) => {
                self.pending_pick = Some(PendingPick { seat: me.0, source, card: which[i].0 });
                self.copied.push((source, which[i].1));
                Answer::Yes
            }
            None => Answer::No,
        })
    }

    /// A number (CR 107.1) as gaussian's `MODE` over the numbers from `least` to `most`.
    pub(crate) fn number(&mut self, game: &Game, me: PlayerId, least: u32, most: u32) -> Option<u32> {
        let recs: Vec<OptRec> = (least..=most).map(|n| OptRec { mode: n as u16, ..OptRec::new(act::MODE) }).collect();
        self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game)).map(|i| least + i as u32)
    }

    /// "You may pay any amount of {E}" (CR 107.1c, 122.1, 608.2d): one number, as gaussian asks it. Partner B asks for one
    /// counter at a time until the first "no"; the questions after the first are answered from the number.
    pub(crate) fn energy(&mut self, game: &Game, me: PlayerId) -> Option<Answer> {
        let owed = match self.energy_owed.take() {
            Some(n) => n,
            None => self.number(game, me, 0, game.state.player(me).energy())?,
        };
        self.energy_owed = Some(owed.saturating_sub(1));
        Some(if owed > 0 { Answer::Yes } else { Answer::No })
    }

    /// One target of a copy whose controller may choose new ones (CR 707.10c), as gaussian asks it: the targets it may
    /// have, the one it has among them, and the purpose the copy's. Partner B lists the others, and no answer keeps the one
    /// it has; where that one is gone, and so illegal, keeping it is a `DONE`. `None` for what is no copy.
    pub(crate) fn new_target(&mut self, game: &Game, me: PlayerId, candidates: &[Target], was: &Retargeting) -> Option<Answer> {
        let spell = was.copy? == StackKind::Spell;
        self.follow(game);
        // The copy is made, and not on the stack until its targets are chosen.
        let copy = game.state.objects.iter().rposition(|o| o.card_copy && o.zone == Zone::STACK).filter(|_| spell);
        let copy = copy.map(|i| ObjectId(i as u32));
        let purpose = copy.map_or(0, |c| purpose_of(act::CAST, self.r(Some(c)), owner_of(game, c)));
        let stands = match was.current {
            Target::Object(o) => game.state.zone(game.state.obj(o).zone).contains(&o),
            _ => true,
        };
        let mut all = candidates.to_vec();
        all.extend(stands.then_some(was.current));
        let mut recs = all.iter().map(|t| self.target_rec(game, t)).collect::<Option<Vec<_>>>()?;
        if !stands {
            recs.push(OptRec::new(act::DONE));
        }
        let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game))?;
        Some(Answer::Targets(candidates.get(i).copied().into_iter().collect()))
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

    /// Combat damage division (CR 510.1c, 510.1d, 702.19b, 702.22j, 702.22k) as the contract's `DIVISION`: one
    /// `ASSIGN` decision per point to `me` (the seat partner B asks, including banding overrides), source by source
    /// in ascending ref, its options the recipient creatures (ref in `b`, owner in `flags`) with no lethal floor; a
    /// trampler's defender (CR 702.19b) is offered once every blocker holds its lethal damage from the earlier
    /// points. `None` (native) only for a defender recipient with no ref.
    pub(crate) fn combat_damage(&mut self, game: &Game, me: PlayerId, divisions: &[DamageDivision]) -> Option<Answer> {
        self.follow(game);
        let at = at(game);
        // A trampler's defender with no ref is checked before any point is posed.
        let mut divs = Vec::with_capacity(divisions.len());
        for d in divisions {
            let defender = if d.may_assign_to_defender { Some(self.defender_rec(game, &d.defender)?) } else { None };
            let creatures = d
                .creatures
                .iter()
                .enumerate()
                .map(|(i, &c)| (self.r(Some(c)), owner_of(game, c), d.lethal.get(i).copied().unwrap_or(0)))
                .collect();
            divs.push(CombatDivision { source: self.r(Some(d.source)), damage: u32::from(d.damage), creatures, defender });
        }
        if self.sess.verbose {
            self.sess.side(&combat_division_line(self.sess.game, self.sess.k, me.0, &divs));
        }
        let mut shares = Vec::new();
        for (di, got, def_share) in divide_combat_damage(&mut self.sess, me.0, &divs, &at) {
            let d = &divisions[di];
            for (i, &c) in d.creatures.iter().enumerate() {
                shares.push((d.source, Some(c), got[i]));
            }
            if def_share > 0 {
                shares.push((d.source, None, def_share));
            }
        }
        Some(Answer::Shares(shares))
    }
}

/// The damage each of `cards` would deal to what shield source `by` protects, read from a copy of the game that answers
/// this ask and the shield's next ones with their first source (CR 615.7: what is dealt and what is prevented of it).
/// A choice of which effect applies first (CR 616.1) can come in between, and takes the shield asked about, so that what it
/// prevents is seen; where that shield is no option, the first one: how much is dealt is the same whichever is first. What is prevented is logged
/// before that, the damage itself only when all is dealt at once (CR 510.2), so it is read on until then.
/// [`shield_split`] tells which of it the ask is about.
fn shield_damage(game: &Game, request: &Request, by: ObjectId, cards: &[ObjectId]) -> Option<Vec<u32>> {
    let (mut g, mut id, mut who, mut answer) = (game.clone(), request.id, request.player, Answer::Cards(vec![*cards.first()?]));
    let from = g.log.len();
    let done = |g: &Game| g.log.iter().skip(from).any(|r| matches!(r.event, Event::Damage { .. }));
    // The questions about one step's damage are few; the bound only ends a copy that asks without end.
    for _ in 0..64 {
        g.answer(id, who, answer).ok()?;
        let next = g.pending().map(|r| (r.id, r.player, &r.kind));
        (id, who, answer) = match next {
            Some((i, p, RequestKind::ChooseCards { purpose: Purpose::PreventDamageFrom(_), cards: c, .. })) => (i, p, Answer::Cards(vec![*c.first()?])),
            Some((i, p, RequestKind::ChooseReplacement { sources, .. })) if !done(&g) => {
                (i, p, Answer::Index(sources.iter().position(|&s| s == by).unwrap_or(0) as u8))
            }
            _ => break,
        };
    }
    let hits: Vec<ShieldHit<ObjectId, Target>> = g
        .log
        .iter()
        .skip(from)
        .filter_map(|r| match &r.event {
            Event::Damage { source, target, amount, .. } => Some(ShieldHit { source: *source, target: *target, amount: *amount, shielded: false }),
            Event::DamagePrevented { source, target, amount, by: b, .. } => Some(ShieldHit { source: *source, target: *target, amount: *amount, shielded: *b == by }),
            _ => None,
        })
        .collect();
    shield_split(&hits, cards)
}

/// Follows `id` through zone-change object links (`Object::became`, CR 400.7) to its current id in `game`.
fn follow_obj(game: &Game, mut id: ObjectId) -> ObjectId {
    while let Some(next) = game.state.objects.get(id.index()).and_then(|o| o.became) {
        if next == id {
            break;
        }
        id = next;
    }
    id
}

/// Whether option `idx` (`source`) of a `ChooseReplacement` request is optional (CR 614.1):
/// selecting it leaves game state unchanged and immediately poses `May` for `source` to `me`.
fn replacement_is_optional(game: &Game, request: &Request, me: PlayerId, idx: usize, source: ObjectId) -> bool {
    let mut probe = game.clone();
    probe.answer(request.id, me, Answer::Index(idx as u8)).is_ok()
        && !state_mutated(game, &probe)
        && matches!(probe.pending(), Some(r) if r.player == me && matches!(&r.kind, RequestKind::May { source: s, .. } if *s == source))
}

/// The waiting triggers put on the stack of a copy of the game in `order`, each with the subject of its event, and
/// whether the first of them asked for its modes. `None` when an answer is refused.
fn put_on_stack(game: &Game, request: &Request, order: Vec<u32>) -> Option<(Vec<((ObjectId, AbilityRef), Target)>, bool)> {
    let (n, before) = (order.len(), game.state.stack.len());
    let mut copy = game.clone();
    let mut answered = copy.answer(request.id, request.player, Answer::Order(order)).is_ok();
    let by_mode = matches!(copy.pending(), Some(r) if copy.state.stack.len() == before && matches!(r.kind, RequestKind::ChooseModes { .. }));
    while answered && copy.state.stack.len() < before + n {
        let Some(a) = copy.pending().filter(|r| r.player == request.player).and_then(|r| first_placement(&copy, r)) else { break };
        answered = answer_next(&mut copy, request.player, a);
    }
    let put = copy.state.stack.get(before..).unwrap_or_default();
    answered.then(|| (put.iter().map(|item| ((item.object, item.ability), item.subject)).collect(), by_mode))
}

/// What a trigger's event names, to compare: the player or the object. Anything else counts as one and the same.
fn subject_id(t: &Target) -> (u8, u32) {
    match t {
        Target::Player(p) => (1, u32::from(p.0)),
        Target::Object(o) => (2, o.0),
        _ => (0, 0),
    }
}

/// The object whose trigger asks for its modes or targets, when the request names it.
fn placement_source(request: &Request) -> Option<ObjectId> {
    match &request.kind {
        RequestKind::ChooseModes { source, .. } | RequestKind::ChooseTarget { source, .. } => Some(*source),
        _ => None,
    }
}

/// The first legal modes or targets for a trigger being put on the stack, `None` for any other request: each answer
/// moves the placement on, so a caller's loop over it ends.
fn first_placement(game: &Game, request: &Request) -> Option<Answer> {
    Some(match &request.kind {
        RequestKind::ChooseModes { eligible, count, .. } => Answer::Modes(eligible.iter().take(*count as usize).copied().collect()),
        RequestKind::ChooseTarget { source, candidates, least, count, together, .. } => {
            let n = (*least as usize).max(1.min(*count as usize)).min(candidates.len());
            match together {
                None => Answer::Targets(candidates.iter().take(n).copied().collect()),
                some => Answer::Targets(select::first_targets(game, some.as_ref(), request.player, *source, candidates, n)?),
            }
        }
        RequestKind::ChooseDividedTargets { candidates, total, .. } => Answer::Divided(vec![(*candidates.first()?, *total)]),
        _ => return None,
    })
}

/// An answer to what a permanent asks as it enters (CR 614.12a), its card staying what it is: no further copy, the first
/// type, colour or number. `None` for any other request.
fn first_entry(request: &Request) -> Option<Answer> {
    Some(match &request.kind {
        RequestKind::May { .. } => Answer::No,
        RequestKind::ChooseSubtype { choices, .. } => Answer::Subtype(*choices.first()?),
        RequestKind::ChooseColors { choices, count, .. } => {
            let first = choices.iter().next()?;
            Answer::Colors((0..*count).map(|_| first).collect())
        }
        RequestKind::ChooseNumber { least, .. } => Answer::Announce(*least),
        _ => return None,
    })
}

/// Answers the pending request of `me`; whether the engine took it.
fn answer_next(game: &mut Game, me: PlayerId, a: Answer) -> bool {
    let Some(id) = game.pending().filter(|r| r.player == me).map(|r| r.id) else { return false };
    game.answer(id, me, a).is_ok()
}

/// Whether the effects `source` has made that are still there are all the same: those of the permanent `subject`, or
/// those that can apply to player `me` where the event is about no permanent. What is left of a shield of another
/// permanent or player is no difference ([`guards_another`]).
fn equal_effects(game: &Game, source: ObjectId, subject: Option<ObjectId>, me: PlayerId) -> bool {
    let of = game.state.effects.iter().filter(|e| e.source == source && subject.is_none_or(|s| e.affected == s));
    let mut made = of.map(|e| format!("{:?}", e.kind)).filter(|k| subject.is_some() || !guards_another(k, me.0));
    made.next().is_some_and(|first| made.all(|k| k == first))
}

/// Whether accepting a two-step optional or unless prompt mutated game state before the follow-up request
/// (e.g., "you may draw a card; if you do, discard a card" draws before asking to discard): such a prompt is
/// not a single-object choice and keeps `YES` / `NO` or `UNLESS`.
pub(crate) fn state_mutated(before: &Game, after: &Game) -> bool {
    if before.state.objects.len() != after.state.objects.len()
        || before.state.stack.len() != after.state.stack.len()
        || before.state.zone(Zone::BATTLEFIELD) != after.state.zone(Zone::BATTLEFIELD)
    {
        return true;
    }
    if before
        .state
        .zone(Zone::BATTLEFIELD)
        .iter()
        .any(|&o| before.state.obj(o).tapped != after.state.obj(o).tapped)
    {
        return true;
    }
    for (a, b) in before.state.players.iter().zip(after.state.players.iter()) {
        if a.life != b.life || a.pool.0 != b.pool.0 {
            return true;
        }
    }
    for s in 0..before.state.players.len() {
        let p = PlayerId(s as u8);
        if before.state.zone(Zone::hand(p)) != after.state.zone(Zone::hand(p))
            || before.state.zone(Zone::graveyard(p)) != after.state.zone(Zone::graveyard(p))
            || before.state.library_cards(p).count() != after.state.library_cards(p).count()
        {
            return true;
        }
    }
    false
}

/// Every card `request` allows, when the pick must take them all: `all` completes the selection with nothing
/// further addable, and omitting any single card leaves it incomplete (`canon_map::forced_pick_all`).
fn forced_pick(game: &Game, request: &Request) -> Option<Vec<ObjectId>> {
    let (cards, v0) = selection_verdict(game, request, &[])?;
    let open: Vec<ObjectId> = cards.iter().enumerate().filter(|&(i, _)| v0.addable.get(i)).map(|(_, &c)| c).collect();
    if open.is_empty() {
        return v0.complete.then_some(Vec::new());
    }
    if v0.complete {
        return None;
    }
    let all = forced_pick_all(&open, |sub| selection_verdict(game, request, sub).map(|(_, v)| v.complete))?;
    let (cards, v) = selection_verdict(game, request, &all)?;
    let more = cards.iter().enumerate().any(|(i, c)| v.addable.get(i) && !all.contains(c));
    (v.complete && !more).then_some(all)
}

/// Whether `request` is a card choice with any numeric goal (`rule.goal.is_some()`).
fn has_goal(request: &Request) -> bool {
    matches!(&request.kind, RequestKind::ChooseCards { rule, .. } if rule.goal.is_some())
}

/// The answer to the legend rule (CR 704.5j) where partner B asks it only because its data reads a land as legendary
/// (`canon_map::legend_rule_misread`, #6129): the first copy it lets be kept. `None` for every other request.
/// Partner B still puts the other copy into the graveyard, where gaussian keeps both.
fn misread_legend(game: &Game, request: &Request) -> Option<Vec<ObjectId>> {
    let RequestKind::ChooseCards { purpose: Purpose::KeepLegend, cards, .. } = &request.kind else { return None };
    if !legend_rule_misread(cards.iter().map(|&c| card_name_key(game.cards.get(game.state.obj(c).card).name))) {
        return None;
    }
    let mut chosen: Vec<ObjectId> = Vec::new();
    loop {
        let (listed, v) = selection_verdict(game, request, &chosen)?;
        if v.complete {
            return Some(chosen);
        }
        chosen.push(listed.iter().enumerate().find(|&(i, c)| v.addable.get(i) && !chosen.contains(c)).map(|(_, &c)| c)?);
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

/// A choice of creatures to tap with total power N or more (crew, saddle, teamwork; CR 702.122a, 702.171a): partner B asks it as a
/// choice of cards whose goal is a total of power. The cards, each one's power and N.
pub(crate) fn power_goal(request: &Request) -> Option<(&Vec<ObjectId>, Vec<i32>, i32)> {
    match &request.kind {
        RequestKind::ChooseCards { cards, rule, .. } => {
            let goal = rule.goal.as_ref().filter(|g| g.of == "power")?;
            Some((cards, goal.worth.clone(), i32::try_from(goal.least).unwrap_or(i32::MAX)))
        }
        _ => None,
    }
}
