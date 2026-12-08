//! The third-party glue's choice posers (split from `canon_glue.rs`, at its line budget): a choice of cards,
//! a scry or surveil, the order of one seat's triggers and a "you may", each posed as gaussian's adapter
//! poses the same ask (`crates/gx-bench/examples/xengine`). Compiled only inside the engine's checkout.

use third_party_engine::*;

use crate::canon::{REF_NONE, act, kind};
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
        let mut chosen: Vec<ObjectId> = Vec::new();
        loop {
            let (cards, addable, complete): (Vec<ObjectId>, Vec<bool>, bool) = match &request.kind {
                RequestKind::DiscardToHandSize { count, hand } => {
                    let room = chosen.len() < *count as usize;
                    (hand.clone(), hand.iter().map(|c| room && !chosen.contains(c)).collect(), !room)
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
            if complete {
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
}
