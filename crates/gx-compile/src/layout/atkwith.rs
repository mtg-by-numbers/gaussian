//! `gx-compile::layout::atkwith`: a player's counted declaration of attackers
//! (`TriggerEvent::AttacksWith`; CR 508.1, 508.3a, 508.3d): "whenever you
//! attack with two or more creatures".
//!
//! The row is the plain attack row (`On::Attacks`) with the attacking
//! player's relation (the attacker's controller, CR 508.1a), the attackers'
//! filter, `this::BATCH`, and a trigger-time [`cond::COUNT`] of the attacking
//! creatures passing that filter at least `min` (`cmp::GE`). Because attack
//! triggers are observed once in the closing batch of attacker declaration
//! (CR 508.1k, 508.1m, 508.2a), the count sees every declared attacker and
//! `this::BATCH` fires the row once for the whole declaration (CR 508.3a),
//! never once per creature, and not at all when fewer attack. The condition
//! is tested when the event occurs only; the routine holds no copy of it, so
//! resolution does not test it again.
//!
//! A routine that reads the event group ("that many", "each of those
//! creatures", their total power) carries the attackers that pass the filter:
//! the row keeps `this::GROUP` beside `this::BATCH`, so the declaration's
//! matching attackers join the first as one group (CR 508.3a, 603.2c), and
//! with fewer than `min` of them the row does not match at all.
//!
//! An intervening "if" stands in the row's count when the declaration needs
//! one attacker of any kind ("whenever you attack, if ..."): the event
//! itself is that count (CR 508.3a). Beside any other count, or "attacks alone", it is the
//! second member of the row's [`cond::ALL_OF`] (CR 603.4). Refused: an "if" of several parts
//! there, a batch around it, and "this" or "another" among the attackers.

use gx_ir::ability::{Alone, TriggerEvent, WholeAttack};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Zone};
use gx_prog::filter::cmp;
use gx_prog::spell::{self, Cond, cond, this};

use super::nth::Row;
use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine::Compiled;

/// The row's condition with its members and extra `this` bits: for an `AttacksWith` event the
/// count of its attackers (`got`, from `nth::cond`, must be empty), for an attack on a player the
/// count beside `got`, else `got` unchanged. `bits` is the row's `this` byte so far.
pub(super) fn cond(
    ev: &TriggerEvent,
    (got, marks): (Row, u8),
    bits: u8,
    st: &Subtypes,
) -> Result<(Row, u8), Refusal> {
    let (attackers, min, kind) = match ev {
        TriggerEvent::AttacksPlayer { attackers, min }
        | TriggerEvent::AttacksEnchantedPlayer { attackers, min } => {
            (attackers, *min, cond::ATTACKERS_ON_PLAYER)
        }
        TriggerEvent::AttacksEachDefender {
            attackers,
            min,
            walkers,
            ..
        } => {
            let kind = match walkers {
                true => cond::ATTACKERS_ON_DEFENDER,
                false => cond::ATTACKERS_ON_PLAYER,
            };
            (attackers, *min, kind)
        }
        _ => return beside(ev, (got, marks), bits, st),
    };
    let (count, marks) = per_player(attackers, min, kind, (marks, bits), st)?;
    Ok((super::nth::both(count, got.0)?, marks))
}

/// [`this::PER_PLAYER`] when the event is an attack on a player it names and the routine `c` or one
/// of the `targets` reads "that player" (CR 508.3a, 603.2): the row then names the one attacked.
pub(super) fn named(ev: &TriggerEvent, c: &Compiled, targets: &[spell::Target]) -> u8 {
    let read = c.reads_event_subject || targets.iter().any(|t| t.filter.reads_event_player());
    u8::from(ev.names_attacked() && read) * this::PER_PLAYER
}

/// The `seat` bits of the players whose attackers an `AttacksEachDefender` row counts (CR 508.3a, 508.3b).
pub(super) fn defenders(players: &PlayerSet) -> Result<u8, Refusal> {
    match players {
        PlayerSet::All => Ok(0),
        PlayerSet::Opponents(PlayerRef::You) => Ok(spell::seat::OTHERS),
        PlayerSet::One(PlayerRef::You) => Ok(spell::seat::DEFENDER),
        _ => Err("engine:attacks a player of another set".into()),
    }
}

/// [`cond`] of an event of the whole declaration, or of any other event. The test the row itself
/// makes of the declaration and an intervening "if" of the body stand beside each other (CR 603.4).
fn beside(
    ev: &TriggerEvent,
    (got, marks): (Row, u8),
    bits: u8,
    st: &Subtypes,
) -> Result<(Row, u8), Refusal> {
    let whole = matches!(
        ev,
        TriggerEvent::AttacksAlone(..)
            | TriggerEvent::AttacksTogether { .. }
            | TriggerEvent::AttacksWith { .. }
            | TriggerEvent::AttacksWhole { .. }
    );
    if whole
        && got.0.kind != cond::NONE
        && let Ok((c, m)) = declared(ev, (Cond::NONE, marks), bits, st)
        && !any_attack(ev)
    {
        // Wrong compile (CR 603.4): the "if" of the body is left out.
        if crate::toggle::on("if-beside-attack-unread") {
            return Ok(((c, got.1), m));
        }
        return Ok((super::nth::both(c, got.0)?, m));
    }
    declared(ev, (got.0, marks), bits, st).map(|(c, m)| ((c, got.1), m))
}

/// Whether the event is a player's attack with one creature of any kind or more: its count holds
/// whenever there is an attack, so an intervening "if" takes its place.
fn any_attack(ev: &TriggerEvent) -> bool {
    let TriggerEvent::AttacksWith { attackers, min, .. } = ev else {
        return false;
    };
    // CR 508.1a: only creatures attack, so the creature filter is any attacker.
    *min <= 1
        && matches!(
            attackers,
            Filter::Any | Filter::Type(gx_ir::filter::CardType::Creature)
        )
}

/// The row's one condition for the event alone, or with a body that has none beside it.
fn declared(
    ev: &TriggerEvent,
    got: (Cond, u8),
    bits: u8,
    st: &Subtypes,
) -> Result<(Cond, u8), Refusal> {
    if let TriggerEvent::AttacksAlone(_, of) = ev {
        return alone(got, *of, st);
    }
    if let TriggerEvent::AttacksTogether { attackers, min, .. } = ev {
        return together(attackers, *min, got, st);
    }
    if let TriggerEvent::AttacksWhole { attackers, test } = ev {
        return whole(attackers, *test, got, st);
    }
    let TriggerEvent::AttacksWith { attackers, min, .. } = ev else {
        return Ok(got);
    };
    // CR 508.3a: with no filter a declaration of one attacker is any
    // declaration, so the row's own count would always hold and the
    // intervening "if" may stand in its place.
    let own = got.0.kind != cond::NONE;
    let lone = any_attack(ev);
    // CR 603.2h: "only once each turn" is the row's own mark, not a second test:
    // it is spent when the row fires, after the count of attackers holds
    // (a declaration with too few matching attackers never triggers it).
    let once = if crate::toggle::on("attacks-with-drops-once-each-turn") {
        0
    } else {
        got.1 & this::ONCE_EACH_TURN
    };
    let limit = got.1 & !this::ONCE_EACH_TURN;
    if (own || limit != 0) && !(own && limit == 0 && once == 0 && lone) {
        return Err("engine:attacks with an intervening if".into());
    }
    if bits & this::BATCH != 0 {
        return Err("engine:nested batch trigger".into());
    }
    if bits & this::RELATION_MASK != this::ANY {
        return Err("engine:attacks with this".into());
    }
    if own {
        let batch = if crate::toggle::on("attacks-with-counts-every-attacker") {
            0
        } else {
            this::BATCH
        };
        return Ok((got.0, batch));
    }
    let value = if crate::toggle::on("attacks-with-ignores-count") {
        1
    } else {
        i16::from(*min)
    };
    let per_attacker = crate::toggle::on("attacks-with-counts-every-attacker");
    Ok((
        count(attackers, value, st)?,
        once | if per_attacker { 0 } else { this::BATCH },
    ))
}

/// The trigger-time test that at least `value` attacking creatures pass `attackers`.
fn count(attackers: &Filter, value: i16, st: &Subtypes) -> Result<Cond, Refusal> {
    let counted = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Attacking,
        attackers.clone(),
    ]);
    Ok(Cond {
        kind: cond::COUNT,
        filter: filter::compile_with(&counted, Site::Other, st, filter::fills::TRIGGER_COUNT)?,
        cmp: cmp::GE,
        value,
    })
}

/// The row of "this and at least N others attack" (CR 508.3a): the source's
/// own attack row with the count of the declaration. No `this::BATCH`: the
/// source attacking is one occurrence. Tested as the event occurs only.
fn together(
    attackers: &Filter,
    min: u8,
    got: (Cond, u8),
    st: &Subtypes,
) -> Result<(Cond, u8), Refusal> {
    if got.0.kind != cond::NONE || got.1 & !this::ONCE_EACH_TURN != 0 {
        return Err("engine:attacks with an intervening if".into());
    }
    Ok((count(attackers, i16::from(min), st)?, got.1))
}

/// The row of a declaration that must be as a whole what `test` says (CR 508.3a, 603.2c): one trigger for
/// it, with the count of the attackers, or of those that could be and stay out.
fn whole(
    attackers: &Filter,
    test: WholeAttack,
    got: (Cond, u8),
    st: &Subtypes,
) -> Result<(Cond, u8), Refusal> {
    if got.0.kind != cond::NONE || got.1 & !this::ONCE_EACH_TURN != 0 {
        return Err("engine:attacks with an intervening if".into());
    }
    let c = match test {
        WholeAttack::Exactly(n) => count(attackers, i16::from(n), st)?,
        WholeAttack::All => {
            let out = Filter::AllOf(vec![
                Filter::Zone(Zone::Battlefield),
                Filter::Not(Box::new(Filter::Attacking)),
                attackers.clone(),
            ]);
            Cond {
                kind: cond::COUNT,
                filter: filter::compile_with(&out, Site::Other, st, filter::fills::TRIGGER_COUNT)?,
                cmp: cmp::GE,
                value: 0,
            }
        }
    };
    // Wrong compile (CR 508.3a): that many attackers, or that many left out, or more.
    let at_least = crate::toggle::on("whole-attack-at-least");
    let cmp = if at_least { cmp::GE } else { cmp::EQ };
    Ok((Cond { cmp, ..c }, got.1 | this::BATCH))
}

/// The row of "whenever one or more [attackers] attack a player" (CR 508.3b,
/// 603.2c): the plain attack row, `this::BATCH` and `this::PER_PLAYER`
/// (the damage row's `PER_RECIPIENT`, reused on an `On::Attacks` row: every
/// test of it also checks the row's `On`), and a trigger-time
/// [`cond::ATTACKERS_ON_PLAYER`] of at least `min` attackers passing the
/// filter that attack the event's player. `gx-core::trigger::observe` pends
/// the row once for each player attacked.
fn per_player(
    attackers: &Filter,
    min: u8,
    kind: u8,
    (marks, bits): (u8, u8),
    st: &Subtypes,
) -> Result<(Cond, u8), Refusal> {
    if marks != 0 {
        return Err("engine:attacks a player with a turn limit".into());
    }
    // The attackers of a player are the group a body reads (CR 603.2c): the
    // row keeps `this::GROUP`, and the engine joins an attacker only to the
    // leader of its own defender.
    if bits & this::BATCH != 0 {
        return Err("engine:attacks a player with a batch".into());
    }
    if bits & this::RELATION_MASK != this::ANY {
        return Err("engine:attacks with this".into());
    }
    let counted = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Attacking,
        attackers.clone(),
    ]);
    Ok((
        Cond {
            kind,
            filter: filter::compile(&counted, Site::Other, st)?,
            cmp: cmp::GE,
            value: i16::from(min),
        },
        this::BATCH | this::PER_PLAYER,
    ))
}

/// The row of "attacks alone" (CR 506.5, 603.2): the plain attack row with a
/// trigger-time [`cond::ATTACKS_ALONE`]. The row has one condition, so an
/// intervening "if" or a turn limit beside it is refused by name. "Attacks a player alone" is
/// the count of the creatures declared as attacking that player, which is one: the attacker
/// (CR 508.1b).
fn alone(got: (Cond, u8), of: Alone, st: &Subtypes) -> Result<(Cond, u8), Refusal> {
    if got.0.kind != cond::NONE || got.1 != 0 {
        return Err("engine:attacks alone with an intervening if".into());
    }
    // Wrong compile (CR 508.1b): alone against a player is read as alone in the whole combat.
    if of == Alone::Player && !crate::toggle::on("alone-against-a-player-is-alone-in-combat") {
        let any = Filter::AllOf(vec![Filter::Zone(Zone::Battlefield), Filter::Attacking]);
        // Wrong compile (CR 508.1b): the others that attack that player don't count.
        let others = crate::toggle::on("alone-against-a-player-in-company");
        return Ok((
            Cond {
                kind: cond::ATTACKERS_ON_PLAYER,
                filter: filter::compile(&any, Site::Other, st)?,
                cmp: if others { cmp::GE } else { cmp::EQ },
                value: 1,
            },
            0,
        ));
    }
    let kind = if crate::toggle::on("attacks-alone-fires-for-any-attack") {
        cond::NONE
    } else {
        cond::ATTACKS_ALONE
    };
    Ok((
        Cond {
            kind,
            filter: gx_prog::filter::Filter::ANY,
            cmp: cmp::GE,
            value: 1,
        },
        0,
    ))
}
