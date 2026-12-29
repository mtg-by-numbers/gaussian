//! `gx-core::target::ban`: "can't be the target of ..." (CR 115.1, 101.2, 608.2b).
//!
//! A permanent says of some objects that some spells and abilities can't target them
//! (`player_rule::kind::CANT_BE_TARGETED`). It is asked where every other test of a target is
//! ([`super::legal_bits`]): as the target is chosen, as it is changed and again as the spell or ability
//! resolves. The filter is of the spell, or of the ability's source: the source as it is now, or as
//! it last existed (CR 113.7a, 608.2h). "Your opponents control" is of the spell or ability (CR 113.8).
//!
//! An effect says it for a turn too (`gx_prog::combat::Kind::CantBeTargeted`, CR 611.2a, 611.2c): of the one object
//! its record names, or of whatever passes its filter as the question is asked. It gives no ability, so "your" in it
//! is the player who controlled the spell that made it, whoever controls the permanent.
//!
//! Cost: one flag test in a program without such a rule or effect.

use gx_prog::combat::{Check, Kind};
use gx_prog::filter::{self, FilterCx, sig, status};
use gx_state::event::EmitStore;
use gx_state::event::emit::ce_scope;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::source_entry;
use crate::control::combat::EFFECT_SLOT as SLOT;
use crate::control::{Ctx, GameStore, StepError, player_rules, step};

/// Whether a rule bars the spell or ability `q` of `by` from targeting the object in slot `si` of zone
/// `z`; `proposed` when `q` is a card about to be cast (CR 601.2a).
#[cold]
#[inline(never)]
pub(super) fn bars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, z): (usize, u8),
    (by, q): (u8, u32),
    proposed: bool,
) -> Result<bool, StepError> {
    let n = cx.layout_seats();
    let yard = super::code_of(z, n) == Some(crate::exec::zone_code::GRAVEYARD);
    if !yard && z != zone::battlefield(n) {
        return Ok(false);
    }
    // Engine point (CR 115.1): wrong, no rule bars a target.
    if gx_state::mutant::on("target-ban-unread") {
        return Ok(false);
    }
    let Some((e, src)) = source_entry(cx, q)? else {
        return Ok(false);
    };
    cx.pull(ViewId::Chars)?;
    let slots = cx.g.regions_ref().slots;
    let spell = proposed
        || store::resolve(slots, ObjRef::from_u32(q))
            .and_then(|i| slots.get(usize::from(i)))
            .is_some_and(|s| s.stack_source == 0 && s.zone == zone::stack(n));
    let spell_bit = 1u128 << (sig::STATUS + status::SPELL);
    // Engine point (CR 113.8): wrong, the ability is its source's controller's.
    let own = gx_state::mutant::on("target-ban-reads-the-sources-controller");
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    Ok(player_rules::guards_target(
        prog,
        cx.g,
        &v,
        (si, yard),
        |f, fx| {
            let mut c = chars::candidate(prog, &e, src, f, None);
            c.sig = c.sig & !spell_bit | if spell { spell_bit } else { 0 };
            if !own {
                c.sig = c.sig & !(0xff << sig::CTL) | 1 << (sig::CTL + u32::from(by));
            }
            filter::test(f, &c, fx)
        },
    ))
}

/// Whether a live effect bars from targeting the permanent in slot `si` what `by` asks its filter of
/// ([`gx_prog::combat::Kind::CantBeTargeted`]): one more flag test in a program with printed rules alone, and
/// one mask while no effect is live. The caller has pulled `chars`.
pub(crate) fn by_effect<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    si: usize,
    by: &impl Fn(&filter::Filter, &FilterCx) -> bool,
) -> bool {
    let r = g.regions_ref();
    if !prog.effects_bar_targets() || step::none_used(r.ce_free, r.ce.len()) {
        return false;
    }
    let (Some(e), Some(slot)) = (chars::get(v, si), r.slots.get(si)) else {
        return false;
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    };
    let bars = |rec: &CeRecord, c: &Check| {
        // Engine point (CR 109.5): wrong, "your" is the permanent's controller.
        let theirs = gx_state::mutant::on("target-ban-of-an-effect-is-its-objects");
        let fx = FilterCx {
            controller: if theirs {
                e.controller()
            } else {
                rec.controller()
            },
            source: rec.src,
            ..FilterCx::EMPTY
        };
        let of = chars::candidate(prog, &e, obj.to_u32(), &c.who, Some(slot));
        c.kind == Kind::CantBeTargeted && filter::test(&c.who, &of, &fx) && by(&c.by, &fx)
    };
    let live = |k: usize| {
        r.ce_free
            .get(k / 32)
            .is_some_and(|w| w & 1 << (k % 32) == 0)
    };
    let checks = |rec: &CeRecord| {
        (0..SLOT)
            .filter_map(|i| prog.effect_block(rec.routine, rec.part.checked_add(i)?))
            .any(|c| bars(rec, c))
    };
    // Engine point (CR 115.1): wrong, an effect bars no target.
    !gx_state::mutant::on("target-ban-of-an-effect-unread")
        && r.ce.iter().enumerate().any(|(k, rec)| {
            live(k) && (rec.scope == ce_scope::NONE || rec.scope == obj.to_u32()) && checks(rec)
        })
}
