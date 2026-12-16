//! `gx-core::control::cast::per_target`: a spell's required additional cost
//! paid once for each chosen target past `beyond` ([`gx_prog::casting::flag::PER_TARGET`];
//! CR 601.2c, 601.2f, 118.9d).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::Casting;
use gx_prog::spell::{Pips, Spell};
use gx_state::event::{EmitStore, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Program, ViewId};

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{FLAGS, SEAT, flag};

/// Number of targets currently written for stack object `o`.
fn chosen_targets<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> usize {
    super::targets_of(g, o, 8)
        .iter()
        .filter(|&&t| t != stack_word::UNCHOSEN)
        .count()
}

/// The surcharge `o`'s `PER_TARGET` records add for `chosen + extra` targets
/// (CR 601.2c, 601.2f, 118.9d); `None` when none applies.
pub(super) fn surcharge_with<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    o: ObjRef,
    fl: u8,
    extra: usize,
) -> Option<Pips> {
    if !prog.has_casting() {
        return None;
    }
    let (card, face) = g
        .regions()
        .slots
        .get(usize::from(o.slot))
        .map(|s| (s.card, s.face))?;
    let recs = prog.casting(card, face);
    if !recs.iter().any(Casting::per_target)
        || (fl & flag::FREE != 0 && gx_state::mutant::on("targets-beyond-free-skips"))
    {
        return None;
    }
    let count = chosen_targets(g, o).saturating_add(extra);
    if count == 0 {
        return None;
    }
    let count_first = gx_state::mutant::on("targets-beyond-counts-first");
    let once = gx_state::mutant::on("targets-beyond-once");
    let mut sum = [0u8; 8];
    for r in recs.iter().filter(|c| c.per_target()) {
        let beyond = if count_first {
            r.beyond.saturating_sub(1)
        } else {
            r.beyond
        };
        let mut times = count.saturating_sub(usize::from(beyond));
        if once && times > 1 {
            times = 1;
        }
        let mult = u8::try_from(times).unwrap_or(u8::MAX);
        if mult == 0 {
            continue;
        }
        for (s, p) in sum.iter_mut().zip(r.pips) {
            *s = s.saturating_add(p.saturating_mul(mult));
        }
    }
    (sum != [0; 8]).then_some(sum)
}

/// Whether choosing one more target for stack object `o` would make its locked
/// total unpayable (CR 601.2c, 601.2f, 601.2h): only `DONE` is then offered.
pub(super) fn capped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    spell: &Spell<'_>,
    o: ObjRef,
) -> Result<bool, StepError> {
    if !cx.env.has_casting {
        return Ok(false);
    }
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    if fl & flag::NEW_TARGETS != 0
        || gx_state::mutant::on("targets-beyond-uncapped")
        || surcharge_with(cx.g, cx.env.derive.prog, o, fl, 1).is_none()
    {
        return Ok(false);
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    cx.pull(ViewId::SbaCand)?;
    let mut cells = super::super::activate::try_potential(cx, seat)?;
    let admit = super::super::admit::admit(cx, f)?;
    let gen_only = super::convoke::frame_units(cx, f, seat, admit, &mut cells)?;
    let Some(mut t) = super::total::locked_extra(cx, f, o, spell, &[0; 8], 1)? else {
        return Ok(true);
    };
    t.generic = t.generic.saturating_sub(u16::from(gen_only));
    Ok(!crate::mana::pays(&cells, &t, admit))
}
