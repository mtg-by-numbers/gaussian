//! `gx-core::control::combat::rule::unless`: a restriction with an "unless"
//! (CR 508.1c, 509.1b).
//!
//! "This creature can't attack or block unless you control another creature
//! with power 4 or greater" is not an "as long as" static: the restriction
//! always applies, and its "unless" is checked when the creature is declared
//! as an attacker (CR 508.1c) or a blocker (CR 509.1b), against the game as
//! it stands then, after every layer (CR 613.4c) — pumps and shrinks count.
//! `ce` never builds such a static
//! ([`gx_view::ce::part::static_cond::UNLESS_OTHER_POWER`]), so its `Rule`
//! parts set no `chars` bit: this module is the whole of the rule.
//!
//! Cost: nothing until a program carries one (`Program::has_unless_rules`),
//! then one face read per restricted candidate and, only while the "unless"
//! fails, one store walk.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::{Op, Static, static_cond};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::Unit;
use crate::control::{Ctx, GameStore};

/// Whether a restriction holding `bit` on `u` is not lifted (CR 508.1c,
/// 509.1b): some "can't ... unless" static of its face restricts `bit` and
/// its "unless" does not hold now. A face with no such static, or an object
/// that lost all abilities (CR 613.1f), restricts nothing here.
#[cold]
#[inline(never)]
pub(super) fn restricted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    bit: u8,
) -> bool {
    let prog = cx.env.derive.prog;
    let si = usize::from(u.obj.slot);
    let Some(slot) = cx.g.regions().slots.get(si).copied() else {
        return false;
    };
    let face = {
        let v = cx.d.view();
        chars::get(&v, si)
            .filter(|e| e.flags & ch_flag::LOST_ALL == 0)
            .and_then(|_| chars::ability_face(prog, chars::copies(v.ce_orders), &slot, v.chars, si))
    };
    let Some((card, face)) = face else {
        return false;
    };
    for (i, st) in prog.statics(card, face).iter().enumerate() {
        let Ok(i) = u8::try_from(i) else {
            break;
        };
        if prog.static_cond(card, face, i) != static_cond::UNLESS_OTHER_POWER
            || !restricts(prog, st, bit)
        {
            continue;
        }
        // Every restriction must be obeyed on its own (CR 508.1c): one static
        // whose "unless" fails forbids the declaration, whatever the others.
        if !other_power(cx, u, prog.static_cond_arg(card, face, i).1) {
            return true;
        }
    }
    false
}

/// Whether static `st`'s parts set rule bit `bit` (CR 613.11).
fn restricts(prog: &dyn gx_view::ce::part::Program, st: &Static, bit: u8) -> bool {
    (0..st.parts).any(|k| {
        gx_view::ce::part_of(prog, st.routine, k)
            .is_some_and(|p| p.op == Op::Rule && ((p.arg as u8) << ch_flag::RULE_SHIFT) & bit != 0)
    })
}

/// Whether `u`'s controller controls another creature with power `n` or
/// greater (CR 508.1c, 613.4c): the "you" of a static on `u` is `u`'s
/// layer-2 controller, the power is the finished one of layer 7, and "another"
/// is any other slot. [`super::super::unit`] leaves out phased-out objects
/// (CR 702.26b).
#[cold]
#[inline(never)]
fn other_power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    n: u8,
) -> bool {
    let n = i16::from(n);
    let mine = usize::from(u.obj.slot);
    for slot in 0..super::super::slots(cx.g) {
        if slot == mine {
            continue;
        }
        let Some(w) = super::super::unit(cx, slot) else {
            continue;
        };
        if w.controller == u.controller && w.types & super::super::ty::CREATURE != 0 && w.power >= n
        {
            return true;
        }
    }
    false
}
