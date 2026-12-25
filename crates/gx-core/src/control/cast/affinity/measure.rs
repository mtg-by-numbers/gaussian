//! `gx-core::control::cast::affinity::measure`: the reductions that take a
//! measure of permanents (CR 601.2f, 118.7a; [`gx_prog::casting::measure`]):
//! the greatest or the total power, toughness or mana value, or how many
//! colours, basic land types or names are among them.
//!
//! One walk of the battlefield for each such record, read as the total cost is
//! determined; a face without one never comes here. A greatest or a total below
//! 0 takes nothing off (CR 107.1b), and so does a set with nothing in it. An
//! ability whose own cost is reduced so reads the same walk
//! (`control::activate::costs::reduce`).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::casting::measure as code;
use gx_prog::filter::{self as pf, FilterCx, atom};
use gx_state::event::emit::Regions;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::View;

/// The most different names told apart; one more takes nothing off further.
const NAMES: usize = 64;

/// What has been read so far.
struct Seen {
    /// The greatest value, or the total.
    n: i32,
    /// The colours or the basic land types, one bit each.
    mask: u32,
    /// The names, the first `named` entries.
    names: [u32; NAMES],
    named: usize,
}

/// The measure `what` of the permanents that pass `f`, the "you" of the filter
/// being `seat`.
#[inline(never)]
pub(in crate::control) fn of<B: ?Sized>(
    prog: &dyn Program,
    r: &Regions<'_, B>,
    v: &View<'_>,
    seat: u8,
    (what, f): (u16, &pf::Filter),
) -> i32 {
    // Engine point: nothing is measured, so nothing is taken off.
    if gx_state::mutant::on("measured-reduction-ignored") {
        return 0;
    }
    let cx = FilterCx {
        controller: seat,
        ..FilterCx::EMPTY
    };
    let mut seen = Seen {
        n: 0,
        mask: 0,
        names: [0; NAMES],
        named: 0,
    };
    let mut objects = 0i32;
    for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        let i = usize::from(si);
        let Some(s) = r.slots.get(i) else {
            continue;
        };
        if s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(v, i) else {
            continue;
        };
        let o = ObjRef {
            slot: si,
            incarnation: s.incarnation,
        };
        let mut c = chars::candidate(prog, &e, o.to_u32(), f, Some(s));
        crate::facts::fill_turn_history(&mut c, f, r, i);
        // Engine point: every permanent is measured (CR 109.5).
        if pf::test(f, &c, &cx) || gx_state::mutant::on("measured-reduction-reads-every-permanent")
        {
            read(prog, &e, what, &mut seen);
            objects += 1;
        }
    }
    // Engine point: different values are counted as the objects are.
    if matches!(what, code::COLOURS | code::LAND_TYPES | code::NAMES)
        && gx_state::mutant::on("measured-reduction-counts-objects")
    {
        return objects;
    }
    match what {
        code::COLOURS | code::LAND_TYPES => seen.mask.count_ones() as i32,
        code::NAMES => i32::try_from(seen.named).unwrap_or(i32::MAX),
        code::OBJECTS => objects,
        _ => seen.n,
    }
}

/// Adds the permanent `e` to what `seen` holds of the measure `what`.
fn read(prog: &dyn Program, e: &ChEntry, what: u16, seen: &mut Seen) {
    let prop = match what {
        code::MOST_POWER | code::TOTAL_POWER => atom::POWER,
        code::MOST_TOUGHNESS | code::TOTAL_TOUGHNESS => atom::TOUGHNESS,
        code::MOST_MANA_VALUE | code::TOTAL_MANA_VALUE => atom::MANA_VALUE,
        code::COLOURS => {
            let sig = u128::from_le_bytes(e.signature);
            seen.mask |= (sig >> pf::sig::COLOURS) as u32 & 0x1F;
            return;
        }
        // CR 305.6: one land may have several.
        code::LAND_TYPES => {
            for (k, &id) in prog.basic_land_subtypes().iter().enumerate() {
                if chars::has_subtype(prog, e, id) {
                    seen.mask |= 1 << k;
                }
            }
            return;
        }
        // CR 201.2: an object with no name counts for nothing.
        code::NAMES => {
            let known = seen.names.iter().take(seen.named).any(|&n| n == e.name);
            if e.name != 0
                && !known
                && let Some(cell) = seen.names.get_mut(seen.named)
            {
                *cell = e.name;
                seen.named += 1;
            }
            return;
        }
        _ => return,
    };
    let n = chars::count::prop_of(e, prop);
    // Engine point: a greatest value is read as the total, and a total as the
    // greatest.
    let most = matches!(
        what,
        code::MOST_POWER | code::MOST_TOUGHNESS | code::MOST_MANA_VALUE
    ) != gx_state::mutant::on("measured-reduction-swaps-greatest-and-total");
    seen.n = if most {
        seen.n.max(n)
    } else {
        seen.n.saturating_add(n)
    };
}
