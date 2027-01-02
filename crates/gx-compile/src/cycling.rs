//! `gx-compile::cycling`: abilities that work from a zone other than the battlefield (CR 702.29) as the face's ability rows.
//!
//! A scoped ability is compiled as the activated ability it wraps, by
//! compiling a face that holds it alone (so its cost, targets and routine
//! are the ones every activated ability gets, [`crate::layout::compile`]),
//! then its row is pushed into `Row.abilities` with [`AbilityRow::zone`] set:
//! [`HAND`], and [`CYCLING`] beside it for cycling (CR 702.29a); a
//! graveyard scope's row and unearth's ([`unearth`]) have [`GRAVEYARD`].
//! Refused:
//!
//! | Refusal | Stops |
//! |---|---|
//! | `engine:scoped mana` | a mana ability from a hand or a graveyard (CR 605.1a) |
//! | `engine:scoped static` | a graveyard static with no layer part, with a combat check, or Ascend |
//!
//! Any token or continuous-effect table produced by the wrapped activated
//! ability is returned alongside its row so `layout::abilities` keeps
//! `row.tokens.abilities` and `row.effects.abilities` row-aligned with
//! `row.abilities`.
//!
//! The program reads the rows back as a mask per card ([`hand_mask`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effects;
use crate::filter::{Refusal, Subtypes};
use crate::layout::{AbilityRow, MAX_ABILITIES, Row};
use crate::tokens;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::CostPart;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_ir::library::{Chosen, Library};
use gx_ir::scoped::{ScopeZone, Scoped};

pub mod madness;
pub mod unearth;

/// `AbilityRow.zone` of an ability a hand works (CR 113.6b); 0 is the battlefield.
pub const HAND: u8 = 1;

/// `AbilityRow.zone` of an ability its owner's graveyard works (CR 113.6b,
/// 702.84a; [`unearth`]).
pub const GRAVEYARD: u8 = 2;

/// `AbilityRow.zone` of an activated ability that works while its card is exiled (CR 113.6b, 602.2):
/// its owner activates it.
pub const EXILED: u8 = 1 << 2;

/// `TriggerRow.zone` of a trigger its card works from the command zone or
/// the battlefield, a permanent's copy too (CR 113.6b, 903.6, 707.2).
pub const COMMAND_OR_BATTLEFIELD: u8 = 4;

/// `TriggerRow.zone` of a trigger its card works from the command zone alone
/// (CR 113.6b, 903.6): a permanent lists none of these.
pub const COMMAND_ALONE: u8 = 5;

/// `TriggerRow.zone` of a trigger its card works from exile (CR 113.6b).
pub const EXILE: u8 = 6;

/// The bit of `AbilityRow.zone` that adds the command zone to a hand ability
/// (CR 702.49d, commander ninjutsu): the ability works from a hand or from
/// the command zone, for a commander its owner has there.
pub const COMMAND: u8 = 1 << 3;

/// The bit of `AbilityRow.zone` that marks a granted row (CR 113.6b, 613.1f): a
/// static gives the ability to other objects, so the card the row is compiled
/// with does not work it ([`hand_mask`] skips the row); the engine strips the bit
/// before its zone test.
pub const GRANTED: u8 = 1 << 4;

/// The bit of `AbilityRow.zone` that marks a reinforce ability (CR 702.77a,
/// 702.77b): the ability exists in every zone, so a filter asking for a card
/// with reinforce finds it anywhere.
pub const REINFORCE: u8 = 1 << 6;

/// The bit of `AbilityRow.zone` that marks a cycling ability (CR 702.29a, 702.29e): the
/// discard its cost makes is a cycling, which "when you cycle" triggers hear (702.29c).
pub const CYCLING: u8 = 1 << 7;

/// Compiles a scoped ability `x` into `row`'s ability rows and returns its
/// row-aligned token and continuous-effect tables. An ability its effect gives another object
/// joins the card's `granted` ones (CR 113.10).
pub fn row(
    x: &Scoped,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<crate::layout::granted::Granted>,
) -> Result<(Vec<tokens::Face>, effects::Table), Refusal> {
    if row.abilities.len() == MAX_ABILITIES {
        return Err("engine:ability count".into());
    }
    let (a, tok, eff) = ability(x, st, granted)?;
    row.abilities.push(a);
    Ok((tok, eff))
}

/// A scoped ability that is given: cycling, that a static gives to cards of a hand (CR 702.29a, 113.10, 613.1f), and
/// one of a graveyard card whose cost is the card's own mana cost ([`own_cost`]): the printed row, its zone marked
/// [`GRANTED`], so that the giver has none itself.
pub(crate) fn given(
    x: &Scoped,
    st: &Subtypes,
) -> Result<(AbilityRow, Vec<tokens::Face>, effects::Table), Refusal> {
    let mut more = Vec::new();
    let own = own_cost(x);
    let (mut a, tok, eff) = ability(own.as_ref().unwrap_or(x), st, &mut more)?;
    if own.is_some() {
        pay_own_cost(&mut a);
    }
    if !(x.cycling || own.is_some() || x.zone == ScopeZone::Exile) || !more.is_empty() {
        return Err("engine:granted ability kind".into());
    }
    if !crate::toggle::on("given-cycling-is-the-givers-too") {
        a.zone |= GRANTED;
    }
    if crate::toggle::on("given-cycling-is-a-plain-discard") {
        a.zone &= !CYCLING;
    }
    Ok((a, tok, eff))
}

/// A graveyard card's activated ability `x` whose cost starts with the card's own mana cost (CR 118.6, 702.128a),
/// without that part: [`pay_own_cost`] puts it back on the row. `None` for any other ability.
fn own_cost(x: &Scoped) -> Option<Scoped> {
    let mut x = x.clone();
    let Ability::Activated { cost, .. } = &mut x.ability else {
        return None;
    };
    let own = matches!(
        cost.parts.first(),
        Some(CostPart::ManaCostOf(ObjRef::Source))
    );
    if x.zone != ScopeZone::Graveyard || !own {
        return None;
    }
    cost.parts.remove(0);
    Some(x)
}

/// Adds the leg that is the source's mana cost, ahead of the legs that move the card: it is read while the card is
/// still in the graveyard (CR 601.2f, 602.2b).
fn pay_own_cost(a: &mut AbilityRow) {
    // Wrong compile (scenario mutant, CR 702.128a): the given embalm costs nothing.
    if crate::toggle::on("granted-embalm-cost-free") {
        return;
    }
    a.legs.insert(
        0,
        gx_prog::spell::Leg {
            kind: gx_prog::spell_legs::MANA_COST_OF_SOURCE,
            n: 0,
            filter: gx_prog::filter::Filter::ANY,
        },
    );
}

/// The row of the scoped activated ability `x` ([`row`]).
fn ability(
    x: &Scoped,
    st: &Subtypes,
    granted: &mut Vec<crate::layout::granted::Granted>,
) -> Result<(AbilityRow, Vec<tokens::Face>, effects::Table), Refusal> {
    let Ability::Activated { body, .. } = &x.ability else {
        return Err("engine:scoped ability".into());
    };
    let mut ability = x.ability.clone();
    if x.zone == ScopeZone::Graveyard {
        owner_returns(&mut ability);
    }
    let face = Card {
        abilities: vec![ability],
        ..Card::default()
    };
    let mut one = crate::layout::compile(&face, st)?;
    // The rows after its own are those it gives, which the card's own list holds below.
    let gives = usize::from(one.granted_abilities);
    one.abilities
        .truncate(one.abilities.len().saturating_sub(gives));
    let [mut a] = <[AbilityRow; 1]>::try_from(one.abilities)
        .map_err(|_| Refusal::from("engine:scoped ability"))?;
    // Those after its own are what its effect makes later (CR 603.7a), which the card's own list holds too.
    let later = one.triggers.len();
    if one.own_triggers != 0 {
        return Err("engine:scoped triggers".into());
    }
    if a.mana {
        return Err("engine:scoped mana".into());
    }
    a.zone = match x.zone {
        ScopeZone::Hand => {
            HAND | if x.cycling { CYCLING } else { 0 } | if x.reinforce { REINFORCE } else { 0 }
        }
        // CR 702.49d: a hand, or the command zone.
        ScopeZone::HandOrCommand => HAND | COMMAND,
        // CR 113.6b, 404.1: its owner's graveyard; the listing walks it
        // (`Program::has_graveyard_abilities`), as unearth's row.
        ScopeZone::Graveyard if !crate::toggle::on("yard-ability-from-hand") => GRAVEYARD,
        ScopeZone::Graveyard => HAND,
        // CR 113.6b, 903.6: the command zone alone, for a commander its owner has there.
        ScopeZone::Command => COMMAND,
        // Only a triggered ability is scoped to both zones ([`yard_triggers`]).
        ScopeZone::Exile => EXILED,
        ScopeZone::CommandOrBattlefield | ScopeZone::Stack => {
            return Err("engine:scoped ability".into());
        }
    };
    let tok = one.tokens.abilities.into_iter().next().unwrap_or_default();
    // Wrong compile (scenario mutant, CR 603.7a): the later trigger keeps the place it had in the text alone.
    let later = later * usize::from(!crate::toggle::on("scoped-later-trigger-is-the-first"));
    let eff = match gives + later + usize::from(one.granted_statics) {
        0 => one.effects.abilities.into_iter().next().unwrap_or_default(),
        _ => effects::table_with(body, st, granted)?,
    };
    Ok((a, tok, eff))
}

/// The row of a scoped static: a graveyard static ([`yard_static`]), or the
/// cost change of the command zone or the battlefield as the face's cost row,
/// flagged [`gx_prog::costmod::flag::COMMAND`]: its source lowers the cost from
/// either zone (CR 113.6b, 903.6).
pub fn scoped_static(
    x: &Scoped,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<crate::layout::granted::Granted>,
) -> Result<(), Refusal> {
    let Ability::CostMod(m) = &x.ability else {
        return yard_static(x, st, row, granted);
    };
    if x.cycling || x.reinforce {
        return Err("engine:scoped cost".into());
    }
    // CR 113.6b, 601.2f: a spell that works it from the stack alone.
    if x.zone == ScopeZone::Stack {
        return crate::costred::row_on_stack(m, st, row.types, &mut row.cost_mods);
    }
    if x.zone != ScopeZone::CommandOrBattlefield {
        return Err("engine:scoped cost".into());
    }
    crate::costred::row_in_command(m, st, &mut row.cost_mods)
}

/// A graveyard-scoped entry grant (CR 113.6b, 614.1c): the grant rows of the
/// face, plus a static row with no parts whose `yard` flag says the grant works
/// from its owner's graveyard alone.
pub fn scoped_enter(x: &Scoped, st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    let Ability::Enter(e) = &x.ability else {
        return Err("engine:scoped enter".into());
    };
    if x.zone != ScopeZone::Graveyard || x.cycling || x.reinforce || e.grants.is_empty() {
        return Err("engine:scoped enter".into());
    }
    if crate::toggle::on("yard-enter-grant-dropped") {
        return Ok(());
    }
    crate::enter::row_with_filters(e, st, &mut row.enter, &mut row.repl_filters)?;
    if row.statics.len() == crate::statics::MAX_STATICS {
        return Err("engine:static count".into());
    }
    row.statics.push(crate::statics::StaticRow {
        yard: true,
        ..Default::default()
    });
    Ok(())
}

/// The static of a graveyard scope as the face's static row, flagged
/// [`crate::statics::StaticRow::yard`]: its source functions from its owner's graveyard alone
/// (CR 113.6b, 604.2), its condition the static's own (CR 611.3a). Only a
/// graveyard scope reaches here ([`Scoped.cycling`] is false for a static).
pub fn yard_static(
    x: &Scoped,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<crate::layout::granted::Granted>,
) -> Result<(), Refusal> {
    let Ability::Static(s) = &x.ability else {
        return Err("engine:scoped static".into());
    };
    if x.zone != ScopeZone::Graveyard || x.cycling || x.reinforce {
        return Err("engine:scoped static".into());
    }
    if row.statics.len() == crate::statics::MAX_STATICS {
        return Err("engine:static count".into());
    }
    let (mut combat, held) = (Vec::new(), granted.len());
    let mut r = crate::statics::row_with(s, st, &mut combat, granted)?;
    // A combat check or a granted ability reads a battlefield source.
    if r.parts.is_empty() || !combat.is_empty() || granted.len() != held || r.ascend {
        return Err("engine:scoped static".into());
    }
    r.yard = !crate::toggle::on("yard-static-on-battlefield");
    row.statics.push(r);
    Ok(())
}

/// `c` with each scoped triggered ability (CR 113.6b) unwrapped to its plain
/// trigger (a graveyard one with its put of itself under its owner's control,
/// [`owner_returns`]), and the row `zone` per ability: [`GRAVEYARD`] (also for
/// a trigger on its own card's discard, [`crate::discard::own`]),
/// [`COMMAND_OR_BATTLEFIELD`] or 0 for the others; `None` when `c` has no
/// such ability. `crate::layout::compile_with` compiles the plain card and
/// marks those rows' `zone`.
pub fn yard_triggers(c: &Card) -> Option<(Card, Vec<u8>)> {
    let zone = |a: &Ability| match a {
        Ability::Scoped(x) if matches!(x.ability, Ability::Triggered { .. }) => match x.zone {
            ScopeZone::Graveyard => GRAVEYARD,
            ScopeZone::CommandOrBattlefield => COMMAND_OR_BATTLEFIELD,
            ScopeZone::Command => COMMAND_ALONE,
            ScopeZone::Exile => EXILE,
            ScopeZone::Hand | ScopeZone::HandOrCommand | ScopeZone::Stack => 0,
        },
        // CR 702.29c, 113.6b: a trigger on its own card's discard works where
        // the discard put the card.
        Ability::Triggered { event, .. } if crate::discard::own(event) => GRAVEYARD,
        // CR 702.170a, 113.6b: a plotted card is in exile.
        Ability::Triggered { event, .. } if plotted(event) => EXILE,
        _ => 0,
    };
    if !c.abilities.iter().any(|a| zone(a) != 0) {
        return None;
    }
    let flags: Vec<u8> = c.abilities.iter().map(zone).collect();
    let mut plain = c.clone();
    for (a, z) in plain.abilities.iter_mut().zip(&flags) {
        if *z != 0
            && let Ability::Scoped(x) = a
        {
            *a = x.ability.clone();
        }
        if *z == GRAVEYARD {
            owner_returns(a);
        }
    }
    Some((plain, flags))
}

/// A trigger on its card becoming plotted compiles only on a card with plot (CR 702.170a).
pub fn plotted_ok(c: &Card) -> Result<(), Refusal> {
    let hears = |a: &Ability| matches!(a, Ability::Triggered { event, .. } if plotted(event));
    let plot = |a: &Ability| matches!(a, Ability::Keyword(gx_ir::keyword::Keyword::Plot(..)));
    if c.abilities.iter().any(hears) && !c.abilities.iter().any(plot) {
        return Err("engine:plotted trigger without plot".into());
    }
    Ok(())
}

/// Whether `event` is "when this card becomes plotted" (CR 702.170a).
fn plotted(event: &gx_ir::ability::TriggerEvent) -> bool {
    use gx_ir::filter::{Filter, ObjRef};
    *event == gx_ir::ability::TriggerEvent::BecomesPlotted(Filter::SameObject(ObjRef::Source))
}

/// A graveyard ability is activated by the card's owner alone (CR 113.6b,
/// 404.1, 108.4a, 602.2), and a graveyard trigger's controller is the
/// card's owner too (CR 603.3a, 108.4a), so "return this card from your
/// graveyard to the battlefield" under "your" control is under its
/// owner's: the put of the source itself names the owner, which the put
/// compiles as one move.
fn owner_returns(a: &mut Ability) {
    let (Ability::Activated { body, .. } | Ability::Triggered { body, .. }) = a else {
        return;
    };
    owner_puts(&mut body.effects);
}

/// [`owner_returns`] over `effects`, into the optional and conditional
/// effects they hold ("you may pay {R}. If you do, return ...").
fn owner_puts(effects: &mut [Effect]) {
    for e in effects {
        match e {
            Effect::May(x)
            | Effect::MayBy(_, x)
            | Effect::MayOnceEachTurn(x)
            | Effect::GainControlThen(_, _, x) => owner_puts(x),
            Effect::MayElse(arms) | Effect::MayCast(arms) | Effect::MayByElse(_, arms) => {
                arms.iter_mut().for_each(|x| owner_puts(x))
            }
            Effect::ChooseAmongBy(_, lists) => lists.iter_mut().for_each(|x| owner_puts(x)),
            Effect::If {
                then, otherwise, ..
            } => {
                owner_puts(then);
                owner_puts(otherwise);
            }
            _ => {}
        }
        if let Effect::Library(l) = e
            && let Library::Put {
                from: Chosen::Set(ObjSet::One(ObjRef::Source)),
                controller: c @ PlayerRef::You,
                ..
            } = l.as_mut()
        {
            *c = PlayerRef::OwnerOf(ObjRef::Source);
        }
    }
}

/// The hand abilities of a card's rows: bit `i` is set when ability `i` works from a hand
/// or a graveyard, the row's `zone` saying which (`Program::hand_abilities`). A
/// [`GRANTED`] row is the granted object's, never the card's own.
pub fn hand_mask(abilities: &[AbilityRow]) -> u8 {
    abilities
        .iter()
        .take(MAX_ABILITIES)
        .enumerate()
        .filter(|(_, a)| a.zone != 0 && a.zone & GRANTED == 0)
        .fold(0, |m, (i, _)| m | 1 << i)
}

/// The printed ability kinds of a card's rows (`Program::printed_abilities`,
/// `gx_prog::filter::atom::printed` bits): cycling or reinforce when a row has
/// the matching bit, a card in any zone (CR 702.29b, 702.77b).
pub fn printed_mask(abilities: &[AbilityRow]) -> u8 {
    let mut mask = 0;
    let own = |a: &&AbilityRow| a.zone & GRANTED == 0;
    if abilities.iter().filter(own).any(|a| a.zone & CYCLING != 0) {
        mask |= gx_prog::filter::atom::printed::CYCLING;
    }
    if abilities.iter().any(|a| a.zone & REINFORCE != 0) {
        mask |= gx_prog::filter::atom::printed::REINFORCE;
    }
    mask
}

/// [`printed_mask`] of the face `row`, and whether it has any ability (CR 113.1a).
pub fn printed_of(row: &crate::layout::Row) -> u8 {
    let any = if row.has_ability {
        gx_prog::filter::atom::printed::ANY
    } else {
        0
    };
    printed_mask(&row.abilities) | any
}

/// Whether some row of `abilities` is one that is given to a card in a hand (`Program::gives_hand_abilities`).
pub fn gives_hand(abilities: &[AbilityRow]) -> bool {
    abilities
        .iter()
        .any(|a| a.zone & GRANTED != 0 && a.zone & HAND != 0)
}

/// Whether some row of `abilities` works from exile, a [`GRANTED`] one too (`Program::has_exile_abilities`).
pub fn exile_any(abilities: &[AbilityRow]) -> bool {
    abilities.iter().any(|a| a.zone & EXILED != 0)
}

/// Whether some row of `abilities` works from a graveyard, a [`GRANTED`] one
/// too (`Program::has_graveyard_abilities`).
pub fn graveyard_any(abilities: &[AbilityRow]) -> bool {
    abilities
        .iter()
        .any(|a| a.zone & !(CYCLING | REINFORCE | GRANTED) == GRAVEYARD)
}
