//! `gx-core::control::cast::flash`: the "as though it had flash" permission a
//! permanent can grant its controller (CR 601.3e, 702.8a).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (cast timing); the rule table is `gx-compile::player_rule`.

use gx_prog::player_rule::PlayerRule;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Program};

use super::costmods;
use crate::control::{Ctx, GameStore, StepError, player_rules};

/// The spell a permission is asked about: a card and its slot, its face, and the
/// face-down profile when it would be cast face down (CR 708.4).
#[derive(Clone, Copy)]
pub(super) struct Asked {
    pub slot: u16,
    pub card: u16,
    pub face: u8,
    pub down: Option<u8>,
}

/// What the spell `asked` of `seat` would be, in a game where its face does not say it
/// ([`costmods::as_spell`]).
type Would = Option<gx_state::store::d06_layers::ChEntry>;

#[inline]
fn would<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    asked: Asked,
) -> Would {
    costmods::as_spell(cx, seat, (asked.slot, asked.face), down(asked))
}

/// The spell `asked` as a face-down one unless a wrong engine reads the card.
fn down(asked: Asked) -> Option<u8> {
    // Engine point (CR 708.4, 601.3e): wrong, the printed card is asked about.
    asked
        .down
        .filter(|_| !gx_state::mutant::on("face-down-flash-reads-printed"))
}

/// The candidate of a spell not yet cast on the stack: `asked` as `caster`
/// would cast it, with no cost modifiers and no commander marker. The filter
/// reads the printed characteristics and changeling (CR 702.73a), or for a
/// face-down cast the face-down spell's: a 2/2 creature with no name, colour or
/// subtypes, whatever the card is (CR 708.4, 702.37c, 702.168b).
fn candidate(
    prog: &dyn Program,
    caster: u8,
    (asked, would): (Asked, Would),
    filter: &gx_prog::filter::Filter,
) -> gx_prog::filter::Candidate {
    let card_face = (asked.card, asked.face);
    match down(asked).filter(|_| would.is_none()) {
        None => costmods::filter_candidate(prog, caster, card_face, would, filter),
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
    (slot, card, face): (u16, u16, u8),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_flash_for() {
        return Ok(false);
    }
    let asked = Asked {
        slot,
        card,
        face,
        down: None,
    };
    let would = would(cx, seat, asked);
    ok_as(cx, seat, (asked, would))
}

/// [`ok`] of the spell `asked`, for a program with a permission.
fn ok_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    asked: (Asked, Would),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if has(&asked.1) || prog.has_turn_rules() && turn_covers(cx.g, prog, seat, asked) {
        return Ok(true);
    }
    if rules_unread() {
        return Ok(false);
    }
    let (mut hit, mut first) = (false, true);
    // Overflow path: a gated FLASH_FOR rule can depend on the current step.
    cx.env.step_read = true;
    player_rules::each(cx, seat, gx_prog::player_rule::kind::FLASH_FOR, |r| {
        let read = first || !first_only();
        hit = hit || read && covers(prog, r, seat, asked);
        first = false;
    })?;
    Ok(hit)
}

/// Whether the spell has flash by an effect that reaches it off the battlefield (CR 601.3e, 611.3a, 702.8a).
fn has(would: &Would) -> bool {
    // Engine point (CR 702.8a): wrong, only the flash a card prints is read.
    would.is_some_and(|e| gx_view::chars::keywords(&e) & gx_view::chars::kw::FLASH != 0)
        && !gx_state::mutant::on("given-flash-unread")
}

/// Whether some effect may give cards flash where they are cast from (CR 702.8a), so that a card has to
/// be asked for itself ([`has`]).
pub(super) fn may_be_given(prog: &dyn Program) -> bool {
    use gx_prog::side::{ZONE_SCOPE, flag};
    prog.side_flags() & flag(ZONE_SCOPE) != 0
}

/// Whether a rule an effect gave `seat` for the turn covers the face (CR 601.3e,
/// 611.2a; `marks::link::TURN_RULE`): a row's number is 1 for any spell, or 2
/// plus the signature bit of the one card type it covers. A rule about the next
/// spell alone is a `NEXT_SPELL` row that the cast uses up ([`super::until_cast`]).
#[cold]
#[inline(never)]
fn turn_covers<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    seat: u8,
    (asked, would): (Asked, Would),
) -> bool {
    // Wrong on purpose under a mutant: the rule is never read.
    if gx_state::mutant::on("turn-flash-ignored") {
        return false;
    }
    // Wrong on purpose under a mutant: a rule for one type covers every spell.
    let any_type = gx_state::mutant::on("turn-flash-any-type");
    let types = match (&would, down(asked)) {
        (Some(e), _) => gx_view::chars::types(e),
        (None, Some(profile)) => prog.face_down(profile).types,
        (None, None) => prog.face(asked.card, asked.face).types,
    };
    crate::marks::turn_rule::any(g, seat, gx_prog::player_rule::kind::FLASH_FOR, |n| {
        n == 1 || any_type || (n >= 2 && types & (1 << (n - 2)) != 0)
    }) || next_covers(g, prog, seat, (types, asked, would))
}

/// Whether a rule about the next spell `seat` casts lets it cast this one as though it had flash.
fn next_covers<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    seat: u8,
    (types, asked, would): (u16, Asked, Would),
) -> bool {
    use crate::marks::turn_rule::{Kinds, next_row};
    let face = down(asked).is_none().then_some((asked.card, asked.face));
    let kinds = Kinds::of(prog, face, would.as_ref());
    let mut from = 0;
    while let Some(row) = next_row(g, prog, (seat, from), (types, &kinds)) {
        if row.n & gx_prog::player_rule::spells::AS_FLASH != 0 {
            return true;
        }
        from = row.at + 1;
    }
    false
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
    use crate::marks::turn_rule;
    use gx_prog::player_rule::{kind, spells};
    prog.has_turn_rules()
        && (turn_rule::any(g, seat, kind::FLASH_FOR, |_| true)
            || turn_rule::any(g, seat, kind::NEXT_SPELL, |n| n & spells::AS_FLASH != 0))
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
    let asked = (asked, would(cx, seat, asked));
    if has(&asked.1) || prog.has_turn_rules() && turn_covers(cx.g, prog, seat, asked) {
        return Ok(true);
    }
    let Some(rules) = found.rules(prog) else {
        return Ok(prog.has_flash_for() && ok_as(cx, seat, asked)?);
    };
    let (g, v) = (&mut *cx.g, cx.d.view());
    let mut gated = false;
    let flash = rules
        .filter(|(_, _, r)| r.what() == gx_prog::player_rule::kind::FLASH_FOR)
        // CR 611.3a: a permission under a condition counts only while that holds.
        .filter(|(s, _, r)| {
            if gx_prog::player_rule::gate::of(r).is_some() {
                gated = true;
            }
            player_rules::stands(prog, g, &v, (seat, s.slot), (s.card, s.face), r.n)
        })
        .map(|(_, _, r)| *r);
    let ok = any_covers(prog, flash, seat, asked);
    if gated {
        cx.env.step_read = true;
    }
    Ok(ok)
}

/// Whether the `FLASH_FOR` rule `r` covers the spell.
fn covers(prog: &dyn Program, r: &PlayerRule, seat: u8, asked: (Asked, Would)) -> bool {
    let fx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::default()
    };
    let cand = candidate(prog, seat, asked, &r.filter);
    gx_prog::filter::test(&r.filter, &cand, &fx)
}

/// Engine point (CR 601.3e): wrong, no rule of a permanent gives flash.
fn rules_unread() -> bool {
    gx_state::mutant::on("as-though-flash-ignored")
}

/// Engine point (CR 601.3e): wrong, only the first such rule is read.
fn first_only() -> bool {
    gx_state::mutant::on("second-as-though-flash-ignored")
}

/// Whether one of the `FLASH_FOR` rules covers the spell.
fn any_covers(
    prog: &dyn Program,
    rules: impl Iterator<Item = PlayerRule>,
    seat: u8,
    asked: (Asked, Would),
) -> bool {
    if rules_unread() {
        return false;
    }
    for r in rules {
        if covers(prog, &r, seat, asked) {
            return true;
        }
        if first_only() {
            break;
        }
    }
    false
}
