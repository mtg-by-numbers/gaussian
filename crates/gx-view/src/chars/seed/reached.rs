//! The reach of a live removal of abilities ([`super::Reach::Reached`]; 06
//! "A live removal of abilities walks what the entries reach").

use super::{Seeded, ce, ce_scope, derive};
use crate::ce::part::Program;
use crate::chars::scope::{off_field, widens_off_field};
use crate::derive::Facts;
use gx_prog::side;

/// Adds every slot a live entry can reach to R ([`super::Reach::Reached`]): the
/// battlefield segment, and the other zones that a static's filter names: a
/// filtered scope passes no other object (CR 611.3a, `scope::Cx::scope_ok`); every entry's source, whose
/// self-only and characteristic-defining parts reach it in any zone (CR
/// 604.3, 113.6) and whose walked abilities decide whether its statics are
/// present at each layer (613.6); the object that source is attached to
/// (CR 301.5f, 303.4m); and a locked set's members or a named object (CR
/// 611.2c). No entry reaches a slot outside these, so a slot outside R that
/// is not dirty keeps the entry a walk of every slot would give it.
#[cold]
pub(super) fn reached(
    (facts, prog): (&Facts<'_>, &dyn Program),
    (orders, ents): (&[u8], &[u8]),
    (hi, stride): (usize, usize),
    set: &mut [u32],
    out: &mut Seeded,
) {
    if !out.nonempty {
        set.fill(0);
        out.nonempty = true;
    }
    let r_words = set.len();
    let put = |set: &mut [u32], o: usize| {
        if o < hi {
            derive::put(set, o, true);
        }
    };
    let field = gx_state::zone::battlefield(facts.n);
    for &si in gx_state::zone::segment(facts.order, facts.zones, facts.index, field) {
        put(set, usize::from(si));
    }
    // No entry widens the walk in a program with no static that names such a zone.
    let zones = prog.side_flags() & side::flag(side::ZONE_SCOPE) != 0;
    let mut off = 0;
    for i in 0..ce::count_raw(orders) {
        let (scope, _) = ce::scope_flags_at(ents, i);
        let src = ce::src_at(ents, i) as u16 as usize;
        put(set, src);
        if let Some(h) = facts.slots.get(src).and_then(|x| facts.resolve(x.attached)) {
            put(set, h);
        }
        if let Some(k) = ce_scope::set(scope) {
            // A locked set's members are objects, all below the mark.
            let lock = facts.locked.get(k * stride..k * stride + r_words);
            for (w, &m) in set.iter_mut().zip(lock.unwrap_or(&[])) {
                *w |= m;
            }
        } else if scope != ce_scope::NONE
            && let Some(o) = facts.resolve(scope)
        {
            put(set, o);
        } else {
            off |= if zones {
                widens_off_field(prog, ents, i)
            } else {
                0
            };
        }
    }
    if off != 0 {
        off_field(facts, off).for_each(|o| put(set, o));
    }
}
