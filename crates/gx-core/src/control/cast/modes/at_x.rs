//! `gx-core::control::cast::modes::at_x`: whether a mode may be chosen when the targets of the
//! spell change with its X (CR 601.2b, 601.2c, 202.3e). The modes are announced before X, so a
//! mode whose targets are legal only at some X may be chosen, and modes that need different X
//! are not chosen together.
//!
//! Cost: `x::moves`, one compare for a spell with no `{X}`; the rest runs only while a permanent
//! with protection from a mana value is on the battlefield, or for a spell with a mode whose target reads X.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md) "X max".

use gx_prog::spell::Spell;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::candidates::feasible::x;
use super::super::{MAX_MODES, announce, ban, count, gift};
use super::pick::{Picked, Ranges};
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// Whether the caster of `spell` in frame `f` may choose mode `v` beside the modes `chosen`
/// (CR 601.2b, 601.2c): its targets can be chosen. When they change with X, one X the caster
/// can pay has to serve every chosen mode and as many more as reach `least`, the number of
/// modes the spell needs.
pub(in crate::control::cast) fn offered<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (prog, spell, o, seat): (&dyn Program, &Spell<'_>, ObjRef, u8),
    (chosen, v, least): (u32, u32, u8),
) -> Result<bool, StepError> {
    // Engine point (CR 601.2b, wrong): a mode is judged as if X were 0.
    if gx_state::mutant::on("mode-judged-at-x-zero") || !x::moves(cx, spell, o.slot)? {
        return super::feasible_mode(cx, prog, spell, o.slot, seat, v, None);
    }
    let top = announce::x_top(cx, f, seat, (spell, o), None)?;
    let word = chosen | 1 << v;
    let need = u32::from(least).saturating_sub(word.count_ones());
    let was = cx.x_value;
    for x in (0..=top.most.min(u16::from(u8::MAX))).filter(|&x| top.has(x)) {
        // CR 601.3a: an X that a rule against casting leaves.
        if ban::window(cx, o.slot, x / 64)?.is_some_and(|m| m >> (x % 64) & 1 == 0) {
            continue;
        }
        cx.x_value = (x as u8).saturating_mul(spell.x);
        let ok = hold_at(cx, spell, (o, seat), (word, need), x);
        cx.x_value = was;
        if ok? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the modes of `word`, and `need` more, can take their targets at X = `x`, with
/// `Ctx::x_value` set for it.
pub(in crate::control::cast) fn hold_at<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    of: (ObjRef, u8),
    (word, need): (u32, u32),
    x: u16,
) -> Result<bool, StepError> {
    if !word_holds(cx, spell, of, word, x)? {
        return Ok(false);
    }
    let mut left = need;
    for m in (0..u32::from(spell.modes).min(MAX_MODES)).filter(|m| word & 1 << m == 0) {
        if left == 0 {
            break;
        }
        left -= u32::from(word_holds(cx, spell, of, 1 << m, x)?);
    }
    Ok(left == 0)
}

/// Whether the modes of `word` can take their targets at X = `x` ([`hold_at`]), judged as the
/// announcement of X judges the chosen ones.
fn word_holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (o, seat): (ObjRef, u8),
    word: u32,
    x: u16,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let n = spell.targets.len().min(8);
    let p = Picked::of(Ranges::new(prog.mode_targets(spell.routine), n, word));
    let p = gift::restrict(cx.g, spell, o, p);
    let p = announce::restrict_kicked(cx.g, spell, o, p);
    let kicked = announce::extra(cx.g, spell, o);
    let (at, w, b) = ((o.slot, seat, 0), x / 64, u32::from(x % 64));
    let many = count::window_for(cx, spell, at, w, (kicked, Some(p)))?;
    Ok(many >> b & 1 != 0 && x::picked_hold(cx, spell, at, (w, b), p)?)
}
