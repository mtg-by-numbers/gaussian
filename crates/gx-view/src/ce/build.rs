//! `ce`'s entry builder: collects entries into a slice, marks header bits, and
//! sorts them into walk order (CR 613.3, 613.7; 06 "Data").

use super::{ID, entry_from_bytes, entry_to_bytes, flag, head, part};
use crate::derive::DeriveError;
use gx_state::store::d06_layers::CeEntry;

/// The sort key of walk order (613.3, 613.7).
fn key(e: &CeEntry) -> (u8, u8, u32, u16, u8) {
    (
        e.layer,
        (e.flags & flag::CDA == 0) as u8,
        e.ts,
        e.effect,
        e.part,
    )
}

pub(super) struct Builder<'b> {
    pub(super) out: &'b mut [u8],
    pub(super) n: usize,
    /// The [`head::special`] bits of the parts pushed (see `chars::seed`).
    pub(super) special: u32,
    /// Dynamic static condition codes (`head::dyn_code`) seen on live-zone
    /// statics during this build (CR 611.3a).
    pub(super) dyn_codes: u16,
    /// Number of layer-4 type/subtype entries pushed (gates `types_reached`).
    pub(super) l4_types: u16,
}

impl Builder<'_> {
    /// Notes a pushed part's op and layer in the header bits.
    pub(super) fn mark(
        &mut self,
        prog: &dyn crate::derive::Program,
        part: Option<&part::Part>,
        layer: u8,
    ) {
        use head::special as sp;
        let op = part.map(|p| p.op);
        if let Some(p) = part
            && crate::chars::is_basic_land_set(prog, p)
        {
            self.special |= sp::REMOVE_ALL;
        }
        self.special |= match op {
            Some(part::Op::Control) => {
                sp::CONTROLS
                    | if layer == part::layer::L2 {
                        sp::CONTROL_ENTRY
                    } else {
                        0
                    }
            }
            Some(part::Op::RemoveAll) => sp::REMOVE_ALL,
            Some(part::Op::Copy) => sp::COPY,
            Some(o) if o.is_grant_op() => sp::GRANTS_TRIGGER,
            Some(o) if layer == part::layer::L4 && o.is_type_op() => {
                self.l4_types = self.l4_types.saturating_add(1);
                0
            }
            _ => 0,
        };
    }

    pub(super) fn push(&mut self, e: CeEntry) -> Result<(), DeriveError> {
        let at = CeEntry::SIZE * self.n;
        let dst = self
            .out
            .get_mut(at..at + CeEntry::SIZE)
            .ok_or(DeriveError::Capacity(ID))?;
        dst.copy_from_slice(&entry_to_bytes(&e));
        if e.flags & flag::FULL_WALK != 0 {
            self.special |= head::special::FULL_WALK_ANY;
        }
        self.n += 1;
        Ok(())
    }

    /// Insertion sort into walk order; entries are few (S/2 at most).
    pub(super) fn sort(&mut self) {
        for i in 1..self.n {
            let mut j = i;
            while j > 0 {
                let (lo, hi) = self.out.split_at_mut(CeEntry::SIZE * j);
                let (Some(a), Some(b)) = (
                    lo.get_mut(CeEntry::SIZE * (j - 1)..),
                    hi.get_mut(..CeEntry::SIZE),
                ) else {
                    break;
                };
                if key(&entry_from_bytes(a)) <= key(&entry_from_bytes(b)) {
                    break;
                }
                a.swap_with_slice(b);
                j -= 1;
            }
        }
        for i in 0..self.n {
            let at = CeEntry::SIZE * i;
            if let Some(b) = self.out.get_mut(at..at + CeEntry::SIZE) {
                let mut e = entry_from_bytes(b);
                e.order = i as u16;
                b.copy_from_slice(&entry_to_bytes(&e));
            }
        }
    }
}
