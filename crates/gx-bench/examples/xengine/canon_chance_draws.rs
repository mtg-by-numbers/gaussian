//! The random results of one step, read off the chance log for the second run of
//! the step (`canon_chance_step.rs`).

use gx_state::event::{Event, EventKind};
use gx_state::journal::FullMark;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos};

use super::{ChanceLog, ChanceRow, LibOp, Row, apply_op};

/// Applies one zone-moving row to `hands`. Once a random pick has run on a seat
/// (`picked[seat]`), removals from that hand are skipped because `told` filters `gone`.
fn apply_hand(hands: &mut [Vec<u16>], op: LibOp, picked: &[bool]) {
    let remove = |hands: &mut [Vec<u16>], slot: u16| {
        for (i, h) in hands.iter_mut().enumerate() {
            if !picked.get(i).copied().unwrap_or(false) {
                h.retain(|&x| x != slot);
            }
        }
    };
    match op {
        LibOp::Top(seat, slot) => {
            remove(hands, slot);
            if let Some(h) = hands.get_mut(usize::from(seat)) {
                h.push(slot);
            }
        }
        LibOp::Out(slot) => remove(hands, slot),
        LibOp::Move(slot, to, pos) => {
            remove(hands, slot);
            if let Some(h) = (0..hands.len())
                .find(|&i| zone::hand(i) == to)
                .and_then(|i| hands.get_mut(i))
            {
                let at = match pos {
                    Pos::Top => 0,
                    Pos::Bottom => h.len(),
                    Pos::FromTop(k) => usize::from(k).min(h.len()),
                };
                h.insert(at, slot);
            }
        }
        LibOp::Nop => {}
    }
}

/// One random result of a step ([`ChanceLog::step_draws`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepDraw {
    Shuffle {
        seat: u8,
        order: Vec<u16>,
        /// The library's slots, top first, as the shuffle found it.
        before: Vec<u16>,
        /// Those of `before` that are in the library no more.
        left: Vec<u16>,
    },
    Pick {
        seat: u8,
        bound: u32,
        value: u32,
        /// `seat`'s hand slots when the pick ran (including cards added earlier
        /// in the same step).
        hand: Vec<u16>,
    },
    /// A coin flip (`Purpose::Coin`; CR 705.1, 705.2): `0` heads/won, `1` tails/lost.
    Flip { seat: u8, value: u32 },
}

impl ChanceLog {
    /// The random results logged since `from`, in order, each shuffle with the
    /// library it found and the cards that had left that library when the rows
    /// end, and each pick with `seat`'s hand as it stood when the pick ran.
    /// `None` when one of them is no shuffle, plain pick, or coin flip.
    pub fn step_draws(&self, from: FullMark, before_hands: &[Vec<u16>]) -> Option<Vec<StepDraw>> {
        let from = usize::try_from(from.ring_tail.checked_sub(self.base)?).ok()?;
        let mut libs = self.libs.clone();
        let mut hands = before_hands.to_vec();
        let mut picked = vec![false; hands.len()];
        let mut out = Vec::new();
        for (i, r) in self.rows.iter().enumerate() {
            match r {
                Row::Shuffle(s) => {
                    let before = libs.get(usize::from(s.seat))?.clone();
                    if i >= from {
                        out.push(StepDraw::Shuffle {
                            seat: s.seat,
                            order: s.order.clone(),
                            before,
                            left: Vec::new(),
                        });
                    }
                }
                Row::Chance(ChanceRow::Pick(seat, bound, value)) if i >= from => {
                    let s = usize::from(*seat);
                    let hand = hands.get(s).cloned().unwrap_or_default();
                    if let Some(p) = picked.get_mut(s) {
                        *p = true;
                    }
                    out.push(StepDraw::Pick {
                        seat: *seat,
                        bound: *bound,
                        value: *value,
                        hand,
                    });
                }
                Row::Chance(ChanceRow::Flip(seat, value)) if i >= from => {
                    out.push(StepDraw::Flip {
                        seat: *seat,
                        value: *value,
                    });
                }
                Row::Chance(ChanceRow::Other) | Row::Bottom(..) | Row::Placed(_) if i >= from => {
                    return None;
                }
                Row::Bottom(seat, order, _) => {
                    let l = libs.get_mut(usize::from(*seat))?;
                    l.retain(|x| !order.contains(x));
                    l.extend_from_slice(order);
                }
                Row::Lib(op) => {
                    apply_op(&mut libs, *op);
                    if i >= from {
                        apply_hand(&mut hands, *op, &picked);
                    }
                }
                Row::Chance(_) | Row::Placed(_) | Row::Looked(_) | Row::One => {}
            }
        }
        for d in &mut out {
            if let StepDraw::Shuffle {
                seat, before, left, ..
            } = d
            {
                let end = libs.get(usize::from(*seat))?;
                left.extend(before.iter().filter(|s| !end.contains(s)));
            }
        }
        Some(out)
    }

    /// "Look at a card at random in target player's hand": a pick whose card a player then looks at leaves the game as it
    /// was (a look moves nothing, CR 701.20e), so it excludes no game, as long as no later event of the step moves that
    /// card.
    pub(super) fn looked_card(&mut self, ev: &Event) {
        let card = ObjRef::from_u32(ev.a).slot;
        let at = self.rows.len();
        if ev.event_kind() == Some(EventKind::LookAt) {
            if let Some(r @ Row::Chance(ChanceRow::Pick(..))) = self.rows.last_mut() {
                *r = Row::Looked(card);
                (self.chances, self.looks) = (self.chances - 1, self.looks + 1);
            }
        } else if matches!(
            ev.event_kind(),
            Some(EventKind::ZoneMove | EventKind::PushSpell)
        ) && let Some(i) = (0..at).rfind(|&i| self.rows[i] == Row::Looked(card))
        {
            self.rows[i] = Row::Chance(ChanceRow::Other);
            (self.chances, self.looks) = (self.chances + 1, self.looks - 1);
        }
    }

    /// The coin flips logged since `from`, in order, as `(seat, value)`.
    pub fn flips_since(&self, from: FullMark) -> Vec<(u8, u32)> {
        let from = from.ring_tail.saturating_sub(self.base) as usize;
        self.rows
            .iter()
            .skip(from)
            .filter_map(|r| match r {
                Row::Chance(ChanceRow::Flip(seat, value)) => Some((*seat, *value)),
                _ => None,
            })
            .collect()
    }

    /// The picks and coin flips logged since `from` were the partner's, so both
    /// engines share them.
    pub fn share_draws(&mut self, from: FullMark) {
        let from = from.ring_tail.saturating_sub(self.base) as usize;
        for r in self.rows.iter_mut().skip(from) {
            if matches!(r, Row::Chance(ChanceRow::Pick(..) | ChanceRow::Flip(..))) {
                *r = Row::Lib(LibOp::Nop);
                self.chances -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::event::{Event, Purpose, SourceFlag};
    use gx_state::journal::{FullLog, StagedLog};
    use gx_state::store::ObjRef;

    /// A library shuffled and then drawn from, and a card picked from a hand:
    /// the shuffle names the library it found and the card that left it.
    #[test]
    fn a_step_names_its_random_results_and_what_left_after_them() {
        let mut l = ChanceLog::default();
        l.set_baseline(vec![vec![10, 11, 12]]);
        let pick = |x| Event::chance(0, Purpose::Pick, 4, x, SourceFlag::Rng).with_seat(0);
        l.append(&pick(1));
        let from = l.mark();
        let sh = Event::shuffle(0, 0, 0, SourceFlag::Rng);
        l.stage(&sh, &[2, 0, 1]);
        l.append(&sh);
        let top = ObjRef {
            slot: 10,
            incarnation: 0,
        };
        l.append(&Event::draw(0, 0, top.to_u32()));
        l.append(&pick(3));
        let draws = l.step_draws(from, &[vec![5]]).unwrap();
        let shuffle = StepDraw::Shuffle {
            seat: 0,
            order: vec![2, 0, 1],
            before: vec![10, 11, 12],
            left: vec![10],
        };
        let picked = StepDraw::Pick {
            seat: 0,
            bound: 4,
            value: 3,
            hand: vec![5, 10],
        };
        assert_eq!(draws, [shuffle, picked]);
        // Only the step's own pick is shared; the one before it still excludes.
        l.share_draws(from);
        assert_eq!(l.chances(), 1);
    }

    /// Coin flips are named in `step_draws` and `flips_since`, cleared by
    /// `share_draws` without affecting die rolls, and never mistaken for a
    /// look-at pick or a bottom-order pick.
    #[test]
    fn coin_flips_are_tracked_apart_from_picks_and_dice() {
        let mut l = ChanceLog::default();
        let flip = |seat, x| Event::chance(0, Purpose::Coin, 2, x, SourceFlag::Rng).with_seat(seat);
        let from = l.mark();
        l.append(&flip(1, 0));
        l.append(&flip(0, 1));
        assert_eq!(
            l.step_draws(from, &[]),
            Some(vec![
                StepDraw::Flip { seat: 1, value: 0 },
                StepDraw::Flip { seat: 0, value: 1 },
            ])
        );
        assert_eq!(l.flips_since(from), [(1, 0), (0, 1)]);
        // A look-at row does not turn a coin flip into a look.
        l.append(&Event::new(EventKind::LookAt, 0).with_a(10));
        assert_eq!((l.chances(), l.explained()), (2, 0));
        // A die roll is unshared and makes step_draws decline.
        l.append(&Event::chance(0, Purpose::Die, 6, 3, SourceFlag::Rng).with_seat(1));
        assert_eq!(l.step_draws(from, &[]), None);
        l.share_draws(from);
        assert_eq!(l.chances(), 1, "the die roll stays unshared");
        assert!(l.flips_since(from).is_empty());
    }

    /// A card picked at random and only looked at is shared; one that moves afterwards is not, and a rollback takes the
    /// look back.
    #[test]
    fn a_look_at_a_random_card_is_no_random_result() {
        let pick = Event::chance(0, Purpose::Pick, 4, 1, SourceFlag::Rng).with_seat(0);
        let card = ObjRef {
            slot: 10,
            incarnation: 1,
        };
        let look = Event::new(EventKind::LookAt, 0).with_a(card.to_u32());
        let mut l = ChanceLog::default();
        let start = l.mark();
        l.append(&pick);
        assert_eq!((l.chances(), l.explained()), (1, 0));
        l.append(&look);
        assert_eq!((l.chances(), l.explained()), (0, 1));
        l.append(&Event::new(EventKind::ZoneMove, 0).with_a(card.to_u32()));
        assert_eq!((l.chances(), l.explained()), (1, 0));
        l.restore(start).unwrap();
        l.append(&pick);
        l.append(&look);
        l.restore(start).unwrap();
        assert_eq!((l.chances(), l.explained()), (0, 0));
    }
}
