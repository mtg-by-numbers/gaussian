//! The greedy payment's pick when the canonical plan refuses a window (D-XPAR1).

use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::REF_NONE;
use gx_state::event::{EmitStore, mana as unit};
use gx_view::ce::part::Program;

use super::{CanonSession, may_add};

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn pick_canonical_mana(
        &mut self,
        codes: &[u32],
        want: Option<u8>,
    ) -> Option<(u16, u32)> {
        let mut best_match: Option<(bool, u16, u8, u16, u32)> = None;
        let mut best_any: Option<(bool, u16, u8, u16, u32)> = None;
        for (i, &c) in codes.iter().enumerate() {
            if self.used_mana.contains(&c) {
                continue;
            }
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            // The ability's face comes from the slot's ability source, so a
            // copied or cloned mana source picks its own ability; the raw
            // slot face is the last resort.
            let (card, face) = self.slot_ability_face(slot).map_or_else(
                || {
                    EmitStore::regions(self.g)
                        .slots
                        .get(usize::from(slot))
                        .map_or((0, 0), |s| (s.card, s.face))
                },
                |(c, f, _)| (c, f),
            );
            let Some(ab) = self.book.ability(card, face, ability) else {
                continue;
            };
            let key = (
                ab.cost != [0; 8],
                self.refs.ref_of(self.g, slot).unwrap_or(REF_NONE),
                ability,
                i as u16,
                c,
            );
            if best_any.is_none_or(|b| (key.0, key.1, key.2) < (b.0, b.1, b.2)) {
                best_any = Some(key);
            }
            if want.is_some_and(|t| may_add(&ab) & (1 << t) != 0)
                && best_match.is_none_or(|b| (key.0, key.1, key.2) < (b.0, b.1, b.2))
            {
                best_match = Some(key);
            }
        }
        best_match.or(best_any).map(|(_, _, _, i, c)| (i, c))
    }

    pub(super) fn short_mana_type(&mut self, seat: u8, pips: &[u8; 8]) -> Option<u8> {
        let cells = gx_core::mana::pool(self.g, seat);
        (0..unit::TYPES as u8).find(|&t| {
            let have: u32 = cells
                .iter()
                .filter(|&&c| {
                    let k = unit::key_of(c);
                    unit::class(k) == 0 && unit::ty(k) == t
                })
                .map(|&c| u32::from(unit::count(c)))
                .sum();
            u32::from(pips[usize::from(t)]) > have
        })
    }
}
