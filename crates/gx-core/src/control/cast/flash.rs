//! `gx-core::control::cast::flash`: the "as though it had flash" permission a
//! permanent can grant its controller (CR 601.3e, 702.8a).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (cast timing); the rule table is `gx-compile::player_rule`.

use gx_prog::player_rule::PlayerRule;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::costmods;
use crate::control::{Ctx, GameStore, StepError, player_rules};

/// The spell a permission is asked about: a card, its face, and the face-down
/// profile when it would be cast face down (CR 708.4).
pub(super) type Asked = (u16, u8, Option<u8>);

/// The spell `asked` as a face-down one unless a wrong engine reads the card.
fn down((_, _, down): Asked) -> Option<u8> {
    // Engine point (CR 708.4, 601.3e): wrong, the printed card is asked about.
    down.filter(|_| !gx_state::mutant::on("face-down-flash-reads-printed"))
}

/// The candidate of a spell not yet cast on the stack: `asked` as `caster`
/// would cast it, with no cost modifiers and no commander marker. The filter
/// reads the printed characteristics and changeling (CR 702.73a), or for a
/// face-down cast the face-down spell's: a 2/2 creature with no name, colour or
/// subtypes, whatever the card is (CR 708.4, 702.37c, 702.168b).
fn candidate(
    prog: &dyn Program,
    caster: u8,
    asked: Asked,
    filter: &gx_prog::filter::Filter,
) -> gx_prog::filter::Candidate {
    let card_face = (asked.0, asked.1);
    match down(asked) {
        None => costmods::filter_candidate(prog, caster, card_face, None, filter),
        profile => costmods::face_candidate(prog, caster, card_face, profile, None, false, false),
    }
}

/// Whether the spells `seat`'s permanents let it cast as though they had
/// flash cover face `face` of card `card` (CR 601.3e, 702.8a): a `FLASH_FOR`
/// player rule whose filter the printed face passes. Read only when the
/// sorcery-timing test would otherwise forbid the cast, so a main phase with
/// an empty stack never walks the battlefield.
pub(super) fn ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card_face: (u16, u8),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_flash_for() {
        return Ok(false);
    }
    ok_as(cx, seat, (card_face.0, card_face.1, None))
}

/// [`ok`] of the spell `asked`, for a program with a permission.
fn ok_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    asked: Asked,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if prog.has_turn_rules() && turn_covers(cx.g, prog, seat, asked) {
        return Ok(true);
    }
    let rules = player_rules::active(cx, seat, gx_prog::player_rule::kind::FLASH_FOR)?;
    Ok(any_covers(prog, rules, seat, asked))
}

/// Whether a rule an effect gave `seat` for the turn covers the face (CR 601.3e,
/// 611.2a; `marks::link::TURN_RULE`): a row's number is 1 for any spell, or 2
/// plus the signature bit of the one card type it covers.
#[cold]
#[inline(never)]
fn turn_covers<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    seat: u8,
    asked: Asked,
) -> bool {
    // Wrong on purpose under a mutant: the rule is never read.
    if gx_state::mutant::on("turn-flash-ignored") {
        return false;
    }
    // Wrong on purpose under a mutant: a rule for one type covers every spell.
    let any_type = gx_state::mutant::on("turn-flash-any-type");
    let types = match down(asked) {
        Some(profile) => prog.face_down(profile).types,
        None => prog.face(asked.0, asked.1).types,
    };
    crate::marks::turn_rule::any(g, seat, gx_prog::player_rule::kind::FLASH_FOR, |n| {
        n == 1 || any_type || (n >= 2 && types & (1 << (n - 2)) != 0)
    })
}

/// Whether an effect gave `seat` flash for some spells this turn (CR 601.3e,
/// 611.2a): a listing's shut-window test reads it beside the permanents' rules;
/// which spells it covers is [`turn_covers`]'s, per card.
pub(super) fn turn_any<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    seat: u8,
) -> bool {
    // Wrong on purpose under a mutant: only a permanent's rule opens the window.
    if gx_state::mutant::LIVE && gx_state::mutant::on("turn-flash-needs-a-permanent") {
        return false;
    }
    prog.has_turn_rules()
        && crate::marks::turn_rule::any(g, seat, gx_prog::player_rule::kind::FLASH_FOR, |_| true)
}

/// [`ok`] from the permanents a listing found once (`Listing::sources`): which
/// rules the seat has is the same for every card of the listing, only the
/// filter test is the card's own.
pub(super) fn ok_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    found: &player_rules::Sources,
    seat: u8,
    asked: Asked,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if prog.has_turn_rules() && turn_covers(cx.g, prog, seat, asked) {
        return Ok(true);
    }
    let Some(rules) = found.rules(prog) else {
        return Ok(prog.has_flash_for() && ok_as(cx, seat, asked)?);
    };
    let flash = rules
        .filter(|(_, _, r)| r.kind == gx_prog::player_rule::kind::FLASH_FOR)
        .map(|(_, _, r)| *r);
    Ok(any_covers(prog, flash, seat, asked))
}

/// Whether one of the `FLASH_FOR` rules covers the spell.
fn any_covers(
    prog: &dyn Program,
    rules: impl Iterator<Item = PlayerRule>,
    seat: u8,
    asked: Asked,
) -> bool {
    if gx_state::mutant::on("as-though-flash-ignored") {
        return false;
    }
    let fx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::default()
    };
    for r in rules {
        let cand = candidate(prog, seat, asked, &r.filter);
        if gx_prog::filter::test(&r.filter, &cand, &fx) {
            return true;
        }
        if gx_state::mutant::on("second-as-though-flash-ignored") {
            break;
        }
    }
    false
}
