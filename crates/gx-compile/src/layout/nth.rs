//! `gx-compile::layout::nth`: a triggered ability's "the Nth time this turn"
//! and "this ability triggers only once each turn" (`TriggerEvent::
//! NthEachTurn`, CR 603.2, 603.2h).
//!
//! A draw, a life gain or loss and a spell cast counts the tally of the event's
//! player (CR 603.2, 121.2, 119.9, 119.3, 601.2i): a cast of "not a creature"
//! or of "an instant or a sorcery" its own tally, never the all-spells one. "This ability triggers only once each turn"
//! (`TriggerEvent::OnceEachTurn`, CR 603.2h) on any event, a draw or a life
//! gain included, and any other event wrapped with a count of one, carry
//! [`this::ONCE_EACH_TURN`], which `gx-view::trig_index` turns into the
//! entry's once-each-turn flag and `gx-core::trigger` stamps when it fires:
//! never the tally, which would miss a turn in which the event happened
//! before the source arrived.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Body;
use gx_ir::filter::Filter;
use gx_prog::spell::{self, On, this};

use crate::filter::{Refusal, Subtypes};
use crate::routine;

/// The spell kinds whose "Nth time this turn" the seat's tallies count
/// (CR 601.2i, 205.2a): any spell, "not a creature" and "an instant or a
/// sorcery".
pub(super) fn counted_cast(f: &Filter) -> bool {
    use gx_ir::filter::CardType as T;
    match f {
        Filter::Any => true,
        Filter::Not(x) => **x == Filter::Type(T::Creature),
        Filter::AnyOf(xs) => {
            matches!(
                xs.as_slice(),
                [Filter::Type(T::Instant), Filter::Type(T::Sorcery)]
            ) || matches!(
                xs.as_slice(),
                [Filter::Type(T::Sorcery), Filter::Type(T::Instant)]
            )
        }
        _ => false,
    }
}

/// The tally id of a cast of `spells` (CR 601.2i).
fn cast_tally(spells: &Filter) -> Result<u16, Refusal> {
    Ok(match spells {
        Filter::Any => spell::tally::CASTS,
        Filter::Not(_) => spell::tally::NONCREATURE_SPELLS_CAST,
        Filter::AnyOf(_) => spell::tally::INSTANT_SORCERY_SPELLS_CAST,
        _ => return Err("engine:nth each turn".into()),
    })
}

/// The trigger-time condition of "the Nth time this turn" (CR 603.2): the
/// tally of the event's player, `gx_prog::spell::tally_nth`. A draw counts one
/// per card (CR 121.2), so the card that makes the count `n` fires it; a life
/// gain counts its points (CR 119.9), so only `n == 1` — "the
/// first time" — has a meaning (the tally equals the event's own amount), and
/// a body that already tests an intervening "if" keeps that one test
/// (CR 603.4).
fn tally(
    on: On,
    n: u8,
    ev: &TriggerEvent,
    body: &Body,
    st: &Subtypes,
) -> Result<spell::Cond, Refusal> {
    if n == 0 {
        return Err("engine:nth each turn".into());
    }
    let id = match (on, ev) {
        (On::Draw, _) => spell::tally::DRAWS,
        (On::Cast, TriggerEvent::Cast { spells, .. }) => cast_tally(spells)?,
        (On::GainLife, _) if n == 1 => spell::tally::LIFE_GAINED,
        (On::LoseLife, _) if n == 1 => spell::tally::LIFE_LOST,
        // CR 111.2, 603.2: "the Nth time you create a token each turn" counts
        // the seat's tokens-created tally, one per token (unfiltered tokens only).
        (
            On::CreatesToken,
            TriggerEvent::CreatesToken {
                objects: Filter::Any | Filter::Token,
                ..
            },
        ) => spell::tally::TOKENS_CREATED,
        // No M1 card gains or loses life a second or later time in a turn:
        // the tally counts points, so "the second time" is not the tally's `2`.
        (On::GainLife, _) => return Err("engine:nth life gain".into()),
        (On::LoseLife, _) => return Err("engine:nth life loss".into()),
        _ => return Err("engine:nth each turn".into()),
    };
    // CR 102.1: "during each of your turns" rides on the tally row as a flag,
    // "during each of their turns" (the event's player) as another.
    let id = match routine::trigger_cond_on(body, on, st)? {
        c if c.kind == spell::cond::NONE => id,
        c if c.kind == spell::cond::ACTIVE && c.value == 1 => id | spell::tally::YOUR_TURN,
        c if c.kind == spell::cond::ACTIVE && c.value == 3 && on == On::LoseLife => {
            id | spell::tally::EVENT_TURN
        }
        _ => return Err("engine:nth each turn with an intervening if".into()),
    };
    Ok(spell::tally_nth(id, i16::from(n)))
}

/// A trigger row's condition and its extra `this` bits for the count `nth`
/// of its event (`None` for a plain trigger); `once` marks the "only once
/// each turn" limit (CR 603.2h), whose `nth` is `Some(1)`. A counters row
/// carries its own once-each-turn mark (`counters::ONCE`), so it adds no
/// condition here.
pub(super) fn cond(
    (on, ev): (On, &TriggerEvent),
    nth: Option<u8>,
    once: bool,
    counters: bool,
    own_attack: bool,
    body: &Body,
    st: &Subtypes,
) -> Result<(spell::Cond, u8), Refusal> {
    Ok(match nth {
        // CR 603.2, 508.1: "the first time this attacks each turn" counts the
        // object's own declared attacks, never the once-each-turn mark.
        Some(1) if own_attack && !once => attack(on, body, st)?,
        // CR 603.2h: the once-each-turn mark is on the row, not a tally.
        Some(_) if counters => (spell::Cond::NONE, 0),
        // CR 603.2h: once each turn is the row's own mark, never the tally.
        Some(1) if once => (
            routine::trigger_cond_on(body, on, st)?,
            this::ONCE_EACH_TURN,
        ),
        // Wrong compile (scenario mutant): "the first time" as the once-each-turn
        // mark (CR 603.2h: a loss before the source arrived leaves the next first).
        Some(1)
            if (on == On::LoseLife && crate::toggle::on("first-life-loss-is-once-each-turn"))
                || (on == On::CreatesToken
                    && crate::toggle::on("first-token-created-is-once-each-turn")) =>
        {
            (
                routine::trigger_cond_on(body, on, st)?,
                this::ONCE_EACH_TURN,
            )
        }
        Some(n)
            if matches!(
                on,
                On::Draw | On::GainLife | On::LoseLife | On::Cast | On::CreatesToken
            ) =>
        {
            (tally(on, n, ev, body, st)?, 0)
        }
        // CR 603.2h, 603.4: once each turn, and any intervening "if" too.
        Some(1) => (
            routine::trigger_cond_on(body, on, st)?,
            this::ONCE_EACH_TURN,
        ),
        Some(_) => return Err("engine:nth each turn".into()),
        None => (routine::trigger_cond_on(body, on, st)?, 0),
    })
}

/// The condition and `this` bits of the source's "first time this attacks each
/// turn" (CR 603.2, 508.1). Wrong compiles (scenario mutants): the
/// once-each-turn mark in the count's place (CR 603.2h: an attack that did
/// not trigger leaves the next one the first), or no count at all.
fn attack(on: On, body: &Body, st: &Subtypes) -> Result<(spell::Cond, u8), Refusal> {
    if crate::toggle::on("first-attack-is-once-each-turn") {
        return Ok((
            routine::trigger_cond_on(body, on, st)?,
            this::ONCE_EACH_TURN,
        ));
    }
    if crate::toggle::on("first-attack-counts-every-attack") {
        return Ok((routine::trigger_cond_on(body, on, st)?, 0));
    }
    Ok((attack_row(body, on, st)?, 0))
}

/// The row condition of the source's "first time this attacks each turn"
/// (CR 603.2, 508.1, 508.4): its declared attacks this turn equal one
/// (`cond::OBJ_TURN_NTH`). With an intervening "if" of the body (CR 603.4) the
/// row is both: [`cond::ALL_OF`], its members from [`members`].
fn attack_row(body: &Body, on: On, st: &Subtypes) -> Result<spell::Cond, Refusal> {
    let own = attack_count();
    Ok(match routine::trigger_cond_on(body, on, st)? {
        c if c.kind == spell::cond::NONE => own,
        c if c.kind == spell::cond::ANY_OF || c.kind == spell::cond::ALL_OF => {
            return Err("engine:nth each turn with an intervening if".into());
        }
        _ => spell::Cond {
            kind: spell::cond::ALL_OF,
            ..spell::Cond::NONE
        },
    })
}

/// The attack count's row: this object's declared attacks this turn are one.
fn attack_count() -> spell::Cond {
    spell::obj_turn_nth(spell::ATTACKS_TURN, gx_prog::filter::cmp::EQ, 1)
}

/// The two members of a trigger row's compound condition: of a source's first
/// attack with an intervening "if", the attack count and that "if"
/// ([`attack_row`]); else the compound intervening "if"'s own members.
pub(super) fn members(
    on: On,
    first_attack: bool,
    body: &Body,
    cond: spell::Cond,
    st: &Subtypes,
) -> Result<[spell::Cond; 2], Refusal> {
    if first_attack && cond.kind == spell::cond::ALL_OF {
        return Ok([attack_count(), routine::trigger_cond_on(body, on, st)?]);
    }
    routine::trigger_members(body, on, cond, st)
}

/// A trigger event without its "the first time in the game" wrapper
/// (`TriggerEvent::FirstEachGame`, CR 603.2, 503.1), and whether it had one.
/// Only an upkeep of named players is wrapped, each one's own first: "at the
/// beginning of your first upkeep". Over every player the text means the
/// first upkeep of the game, which the row's test does not say.
pub(super) fn peel_first(ev: &TriggerEvent) -> Result<(&TriggerEvent, bool), Refusal> {
    use gx_ir::ability::Step;
    match ev {
        TriggerEvent::FirstEachGame(inner) => match inner.as_ref() {
            TriggerEvent::Step {
                step: Step::Upkeep,
                players: gx_ir::filter::PlayerSet::All,
            } => Err("engine:first upkeep of the game".into()),
            e @ TriggerEvent::Step {
                step: Step::Upkeep, ..
            } => Ok((e, true)),
            _ => Err("engine:first each game".into()),
        },
        other => Ok((other, false)),
    }
}

/// The refusal of a count wrapper found inside another event, where no row
/// can hold it.
pub(super) fn nested(ev: &TriggerEvent) -> Refusal {
    match ev {
        TriggerEvent::FirstEachGame(_) => "engine:first each game".into(),
        _ => "engine:nested nth each turn".into(),
    }
}

/// The row condition of a first upkeep: the turns begun of the player whose
/// upkeep it is are one (`cond::ACTIVE_TURNS`; CR 500.1, 503.1).
fn first_turn() -> spell::Cond {
    spell::Cond {
        kind: spell::cond::ACTIVE_TURNS,
        cmp: gx_prog::filter::cmp::EQ,
        value: 1,
        ..spell::Cond::NONE
    }
}

/// A row's condition and members with the first-upkeep test added, when its
/// event had the wrapper (`first`): alone, or [`cond::ALL_OF`] with the body's
/// one intervening "if" (CR 603.4).
pub(super) fn first_cond(
    first: bool,
    cond: spell::Cond,
    members: [spell::Cond; 2],
) -> Result<(spell::Cond, [spell::Cond; 2]), Refusal> {
    if !first {
        return Ok((cond, members));
    }
    Ok(match cond.kind {
        spell::cond::NONE => (first_turn(), members),
        spell::cond::ANY_OF | spell::cond::ALL_OF => {
            return Err("engine:first each game with a compound if".into());
        }
        _ => (
            spell::Cond {
                kind: spell::cond::ALL_OF,
                ..spell::Cond::NONE
            },
            [first_turn(), cond],
        ),
    })
}
