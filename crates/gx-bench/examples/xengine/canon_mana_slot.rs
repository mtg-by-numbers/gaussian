//! One permanent's offered mana abilities as the plan reads them (D-XPAR1; CR 605.3a).

use gx_state::event::mana as unit;

/// Per-slot accumulator for mechanical abilities offered in the mana window.
pub(super) struct SlotMech {
    pub(super) slot: u16,
    pub(super) first: Option<u8>,
    pub(super) multi: bool,
    pub(super) units: bool,
    pub(super) rest: Option<u16>,
    pub(super) mask: u8,
    pub(super) abil: [u8; unit::TYPES],
    pub(super) keys: [u16; unit::TYPES],
}

impl SlotMech {
    pub(super) const fn new(slot: u16) -> Self {
        Self {
            slot,
            first: None,
            multi: false,
            units: true,
            rest: None,
            mask: 0,
            abil: [u8::MAX; unit::TYPES],
            keys: [0; unit::TYPES],
        }
    }

    pub(super) fn note(&mut self, ab_idx: u8, unit_key: Option<u16>) {
        if self.first.is_some() {
            self.multi = true;
        } else {
            self.first = Some(ab_idx);
        }
        match unit_key {
            Some(k) if self.units && self.rest.is_none_or(|r| r == k & 0xf0ff) => {
                self.rest = Some(k & 0xf0ff);
                let t = unit::ty(k);
                if let Some(a) = self.abil.get_mut(usize::from(t)).filter(|a| **a == u8::MAX) {
                    *a = ab_idx;
                }
                if let Some(key) = self.keys.get_mut(usize::from(t)) {
                    *key = k;
                }
                self.mask |= 1 << t;
            }
            _ => self.units = false,
        }
    }
}
