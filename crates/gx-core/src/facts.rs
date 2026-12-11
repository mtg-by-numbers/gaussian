//! `gx-core::facts`: the facts word of an object, live or departed (D-ARCH1).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"); the registry is [`gx_state::facts`]. A live
//! object's word is `facts[slot]`. A departed one keeps it as the kick bits are
//! kept (CR 608.2h): the `Lki` row the resolving object holds.

pub use gx_state::facts::{Field, get};

use gx_state::event::EmitStore;

/// The facts word of `obj` (CR 400.7, 608.2h): its live word, else the word it
/// had when it left, else 0.
pub fn of<G: EmitStore + ?Sized>(g: &mut G, group: Option<u16>, obj: u32) -> u64 {
    if obj == 0 {
        return 0;
    }
    {
        let r = g.regions();
        let found = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(obj));
        if let Some(si) = found {
            return r.facts.get(usize::from(si)).copied().unwrap_or(0);
        }
    }
    crate::act::lki::held_lki_facts(g, group, obj)
        .filter(|&w| w != 0)
        .unwrap_or(0)
}

/// `GET` of a gift, alternative-cost or renowned flag of a facts word (CR
/// 702.174, 118.9, 702.112b).
pub fn flag_prop(w: u64, p: u8) -> u32 {
    use gx_prog::filter::prop;
    match p {
        prop::GIFT_PROMISED => u32::from(get(w, gx_state::facts::GIFT) != 0),
        prop::ALT_PAID => u32::from(get(w, gx_state::facts::ALT) != 0),
        _ => renowned(w),
    }
}

/// `GET #RENOWNED` of a facts word (CR 702.112b): 1 when it carries the
/// renowned designation. Engine point: the read is 0, so a re-test of "if it
/// isn't renowned" on resolution always passes.
pub fn renowned(w: u64) -> u32 {
    u32::from(
        get(w, gx_state::facts::RENOWNED) != 0 && !gx_state::mutant::on("renown-recheck-unseen"),
    )
}

/// The four per-object this-turn history flags and their designation ids
/// (`gx_state::facts`: bits 53 to 56, ids 46 to 49).
const TURN_HISTORY_FLAGS: [(Field, u8); 4] = [
    (
        gx_state::facts::ENTERED_THIS_TURN,
        gx_state::facts::id::ENTERED_THIS_TURN,
    ),
    (
        gx_state::facts::WAS_DEALT_DAMAGE_THIS_TURN,
        gx_state::facts::id::WAS_DEALT_DAMAGE_THIS_TURN,
    ),
    (
        gx_state::facts::ATTACKED_THIS_TURN,
        gx_state::facts::id::ATTACKED_THIS_TURN,
    ),
    (
        gx_state::facts::DEALT_DAMAGE_THIS_TURN,
        gx_state::facts::id::DEALT_DAMAGE_THIS_TURN,
    ),
];

/// Clears the four per-object this-turn history flags (CR 120.2a, 120.3,
/// 403.4, 508.6, 514.2) on every live battlefield slot that carries one, as
/// the next turn begins. Fast path scans `facts[..slot_high]` and emits
/// nothing when no slot carries a bit.
#[inline]
pub fn clear_turn_history<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: crate::control::GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
) -> Result<(), crate::control::StepError> {
    let any = {
        let r = cx.g.regions();
        let high = usize::from(r.header.slot_high).min(r.facts.len());
        let mask = gx_state::facts::TURN_HISTORY.mask();
        r.facts
            .get(..high)
            .is_some_and(|w| w.iter().any(|&x| x & mask != 0))
    };
    if !any {
        return Ok(());
    }
    clear_turn_history_slow(cx)
}

#[cold]
#[inline(never)]
fn clear_turn_history_slow<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: crate::control::GameStore,
    C: gx_state::rng::ChanceSource,
>(
    cx: &mut crate::control::Ctx<'_, '_, J, L, G, C>,
) -> Result<(), crate::control::StepError> {
    let mask = gx_state::facts::TURN_HISTORY.mask();
    let mut batch: Option<u16> = None;
    let high = {
        let r = cx.g.regions();
        usize::from(r.header.slot_high).min(r.facts.len())
    };
    for j in 0..high {
        let found = {
            let r = cx.g.regions();
            let bf = gx_state::zone::battlefield(r.n);
            let w = r.facts.get(j).copied().unwrap_or(0);
            if w & mask == 0 {
                None
            } else {
                r.slots.get(j).filter(|s| s.zone == bf).map(|s| {
                    (
                        w,
                        gx_state::store::ObjRef {
                            slot: j as u16,
                            incarnation: s.incarnation,
                        },
                    )
                })
            }
        };
        let Some((w, obj)) = found else {
            continue;
        };
        let b = match batch {
            Some(id) => id,
            None => {
                let id = cx.batch()?;
                batch = Some(id);
                id
            }
        };
        for &(field, id) in &TURN_HISTORY_FLAGS {
            if get(w, field) != 0 {
                let ev = gx_state::event::Event::new(gx_state::event::EventKind::Undesignate, b)
                    .with_a(obj.to_u32())
                    .with_c(u32::from(id));
                cx.emit_with(&ev, &[])?;
            }
        }
    }
    Ok(())
}
