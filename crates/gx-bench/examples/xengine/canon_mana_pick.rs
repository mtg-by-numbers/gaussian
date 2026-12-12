//! The greedy payment's pick when the canonical plan refuses a window (D-XPAR1).

use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::REF_NONE;
use gx_prog::spell::Ability;
use gx_state::event::{EmitStore, mana as unit};
use gx_view::act_sets;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::{CanonSession, may_add};
use gx_compile::layout::types;

impl<'a, P: Program> CanonSession<'a, P> {
    /// Ability `ability` of `slot` (printed or granted, including face-down;
    /// CR 113.10a, 708.2a). Caller must have pulled `chars` on `self.d`.
    pub(in crate::canon_adapter) fn slot_ability(
        &mut self,
        slot: u16,
        ability: u8,
    ) -> Option<Ability<'a>> {
        let si = usize::from(slot);
        let sl = *EmitStore::regions(self.g).slots.get(si)?;
        let v = self.d.view();
        let face = chars::ability_face(self.book, chars::copies(v.ce_orders), &sl, v.chars, si);
        act_sets::ability_at(self.book, &v, face, si, ability)
    }

    /// Whether `slot` is currently a creature in layer-derived `chars`.
    pub(super) fn slot_is_creature(&self, slot: u16) -> bool {
        chars::get(&self.d.view(), usize::from(slot))
            .is_some_and(|e| chars::types(&e) & types::CREATURE != 0)
    }

    pub(super) fn pick_canonical_mana(
        &mut self,
        codes: &[u32],
        want: Option<u8>,
    ) -> Option<(u16, u32)> {
        let pulled = chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).is_ok();
        let mut best_match: Option<(bool, u16, u8, u16, u32)> = None;
        let mut best_any: Option<(bool, u16, u8, u16, u32)> = None;
        for (i, &c) in codes.iter().enumerate() {
            if self.used_mana.contains(&c) {
                continue;
            }
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            // Read the ability through `act_sets::ability_at` (covering copied,
            // cloned, face-down, and granted abilities); fall back to the raw
            // slot face only if `chars::pull` stalled.
            let ab = if pulled {
                self.slot_ability(slot, ability)
            } else {
                EmitStore::regions(self.g)
                    .slots
                    .get(usize::from(slot))
                    .and_then(|s| self.book.ability(s.card, s.face, ability))
            };
            let Some(ab) = ab else {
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
