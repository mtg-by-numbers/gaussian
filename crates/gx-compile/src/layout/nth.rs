//! `gx-compile::layout::nth`: a triggered ability's "the Nth time this turn"
//! and "this ability triggers only once each turn" (`TriggerEvent::
//! NthEachTurn`, CR 603.2, 603.2h).
//!
//! A draw, a life gain or loss and a spell cast counts the tally of the event's
//! player (CR 603.2, 121.2, 119.9, 119.3, 601.2i): a cast of "not a creature"
//! or of "an instant or a sorcery" its own tally, any other kind of spell a watch (`edge::CAST`),
//! never the all-spells one. "This ability triggers only once each turn"
//! (`TriggerEvent::OnceEachTurn`, CR 603.2h) on any event, a draw or a life
//! gain included, and any other event wrapped with a count of one, carry
//! [`this::ONCE_EACH_TURN`], which `gx-view::trig_index` turns into the
//! entry's once-each-turn flag and `gx-core::trigger` stamps when it fires:
//! never the tally, which would miss a turn in which the event happened
//! before the source arrived.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::{Step, TriggerEvent};
use gx_ir::arith::WatchEdge;
use gx_ir::effect::Body;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation, Zone};
use gx_prog::spell::tally::Watch;
use gx_prog::spell::{self, On, this};

use crate::filter::{Refusal, Subtypes};
use crate::routine;

/// The trigger-time condition of "the Nth time this turn" (CR 603.2): the
/// tally of the event's player, `gx_prog::spell::tally_nth`. A draw counts one
/// per card (CR 121.2), so the card that makes the count `n` fires it; a life
/// gain counts its points (CR 119.9), so only `n == 1` — "the
/// first time" — has a meaning (the tally equals the event's own amount). A
/// condition of the body is asked beside the count ([`both`]; CR 603.4).
fn tally(
    on: On,
    (n, which): (u8, Which),
    ev: &TriggerEvent,
    body: &Body,
    (st, c): (&Subtypes, &mut routine::Compiled),
) -> Result<Row, Refusal> {
    if n == 0 {
        return Err("engine:nth each turn".into());
    }
    let id = match (on, ev) {
        (On::Draw, _) => spell::tally::DRAWS,
        (On::Cast, TriggerEvent::Cast { spells, .. } | TriggerEvent::CastGiven { spells, .. }) => {
            routine::m1p::history::cast_tally(spells, &mut c.watches, st)?
        }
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
        // CR 702.29c, 603.2: each card its controller cycles counts once.
        (
            On::Discard,
            TriggerEvent::Discarded {
                players: PlayerSet::One(PlayerRef::You),
                cards,
                cycled: true,
                by_player: false,
            },
        ) if n == 1 => {
            routine::m1p::history::watch_in(WatchEdge::Cycled, cards, &mut c.watches, st)?
        }
        (On::Discard, _) | (_, TriggerEvent::ZoneChange { .. }) if n == 1 => {
            first_batch(ev, &mut c.watches, st)?
        }
        // CR 701.25d: each surveil counts once, however many cards.
        (On::Surveils, _) if n == 1 => routine::m1p::history::watch_in(
            WatchEdge::Surveilled,
            &Filter::Any,
            &mut c.watches,
            st,
        )?,
        // CR 603.2, 503.1: every upkeep of the turn counts, also one before the source was there.
        (On::Step(_), _) if n == 1 => routine::m1p::history::watch_in(
            WatchEdge::UpkeepBegan,
            &Filter::Any,
            &mut c.watches,
            st,
        )?,
        // CR 701.16a: each time they investigate counts once.
        (On::Acts(gx_prog::enter::acts::INVESTIGATED), _) if n == 1 => {
            let edge = WatchEdge::Investigated;
            routine::m1p::history::watch_in(edge, &Filter::Any, &mut c.watches, st)?
        }
        // No M1 card gains or loses life a second or later time in a turn:
        // the tally counts points, so "the second time" is not the tally's `2`.
        (On::GainLife, _) => return Err("engine:nth life gain".into()),
        (On::LoseLife, _) => return Err("engine:nth life loss".into()),
        _ => return Err("engine:nth each turn".into()),
    };
    // CR 603.2: "other than your first" hears each count from the second on.
    let mut nth = spell::tally_nth(spell::tally::CASTS, i16::from(n));
    if which == Which::FromNth {
        nth.cmp = gx_prog::filter::cmp::GE;
    }
    // CR 603.2: "of a turn" adds up what every player did.
    let every = match which {
        Which::OfTurn => spell::tally::EVERY_SEAT,
        _ => 0,
    };
    let own = |id| spell::Cond {
        filter: spell::tally_nth(id | every, i16::from(n)).filter,
        ..nth
    };
    // CR 102.1: "during each of your turns" rides on the tally row as a flag,
    // "during each of their turns" (the event's player) as another.
    Ok(match asked((on, ev), body, (st, c))? {
        c if c.kind == spell::cond::ACTIVE && c.value == 1 => {
            alone(own(id | spell::tally::YOUR_TURN))
        }
        c if c.kind == spell::cond::ACTIVE && c.value == 3 && on == On::LoseLife => {
            alone(own(id | spell::tally::EVENT_TURN))
        }
        c => both(own(id), c)?,
    })
}

/// The row condition of `body`'s own intervening "if" (CR 603.4): the kind that asks it, else
/// the ops its routine `c` asks it with ([`super::tested`]).
fn asked(
    (on, ev): (On, &TriggerEvent),
    body: &Body,
    (st, c): (&Subtypes, &routine::Compiled),
) -> Result<spell::Cond, Refusal> {
    // CR 603.8: a state, and the "if" beside it.
    if let TriggerEvent::State(k) = ev {
        return super::statetrig::row(k, c, st);
    }
    // CR 508.3a: the row kinds that read the event's player read an attacker's controller.
    if ev.names_attacked() && super::tested::reads_player(c) {
        return super::tested::row((on, ev), c, "engine:intervening if of that player".into());
    }
    routine::trigger_cond_on(body, on, st).or_else(|why| super::tested::row((on, ev), c, why))
}

/// The watch that counts the times "one or more" of `ev` happened to its controller: cards they
/// discard (CR 701.9a), or cards put into their graveyard from anywhere (CR 404.1; a token is no
/// card, CR 111.7, and the watch counts for the graveyard's owner). It counts what happened before
/// the source was there too, which the once-each-turn mark would miss.
fn first_batch(ev: &TriggerEvent, watches: &mut Vec<Watch>, st: &Subtypes) -> Result<u16, Refusal> {
    let (edge, cards) = match ev {
        TriggerEvent::Discarded {
            players: PlayerSet::One(PlayerRef::You),
            cards,
            cycled: false,
            ..
        } => (WatchEdge::Discarded, cards.clone()),
        TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Graveyard,
            objects: Filter::AllOf(all),
        } if all.contains(&Filter::Owner(Relation::You)) => {
            let implied = [
                Filter::Owner(Relation::You),
                Filter::Not(Box::new(Filter::Token)),
            ];
            let rest = all.iter().filter(|f| !implied.contains(f)).cloned();
            (WatchEdge::PutIntoGraveyard, Filter::AllOf(rest.collect()))
        }
        _ => return Err("engine:first time each turn of a batch".into()),
    };
    routine::m1p::history::batches_of(edge, &cards, watches, st)
}

/// Whether the first time each turn of `ev` is counted by a watch: a surveil, an investigation, a cycled card, any batch of
/// discards, and a batch of cards put into a graveyard from anywhere ([`first_batch`]). So is an upkeep (CR 500.9): the
/// once-each-turn mark would take an added one for the first if the source came late.
fn by_watch((on, batch): (On, bool), ev: &TriggerEvent) -> bool {
    matches!(on, On::Surveils | On::Acts(_))
        || matches!(
            ev,
            TriggerEvent::Discarded { cycled: true, .. }
                | TriggerEvent::Step {
                    step: Step::Upkeep,
                    ..
                }
        )
        || batch
            && (on == On::Discard
                || matches!(
                    ev,
                    TriggerEvent::ZoneChange {
                        from: None,
                        to: Zone::Graveyard,
                        ..
                    }
                ))
}

/// Whether a wrong compile takes the first time of `on` (event `ev`) for the once-each-turn mark.
fn marked_first(on: On, ev: &TriggerEvent) -> bool {
    if on == On::Surveils {
        crate::toggle::on("first-surveil-is-once-each-turn")
    } else if matches!(ev, TriggerEvent::Step { .. }) {
        crate::toggle::on("first-upkeep-is-once-each-turn")
    } else {
        crate::toggle::on("first-batch-is-once-each-turn")
    }
}

/// The condition of "the Nth counter is put" (CR 122.7, 603.2).
fn counter(nth: u8) -> spell::Cond {
    spell::Cond {
        kind: spell::cond::COUNTER_NTH,
        value: i16::from(nth),
        ..spell::Cond::NONE
    }
}

/// The count of a row's event: which time of the turn, and whether "only once each turn", a counters row
/// or the source's own attack.
type Count = (Option<u8>, bool, bool, bool);

/// Which occurrences of a counted event a row hears (CR 603.2).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    /// The Nth of the event's player.
    Nth,
    /// The Nth of that player and each later one.
    FromNth,
    /// The Nth of all players together.
    OfTurn,
}

impl Which {
    /// The occurrences the wrapper around `ev` names.
    pub(super) fn of(ev: &TriggerEvent) -> Self {
        match ev {
            TriggerEvent::FromNthEachTurn(..) => Self::FromNth,
            TriggerEvent::NthOfTurn(..) => Self::OfTurn,
            _ => Self::Nth,
        }
    }
}

/// A trigger row's condition and the members of a compound one.
pub(super) type Row = (spell::Cond, [spell::Cond; 2]);

/// The row of one condition.
pub(super) fn alone(c: spell::Cond) -> Row {
    (c, [spell::Cond::NONE; 2])
}

/// The row that asks the count `nth` of the event and the condition `c` of the body (CR 603.4):
/// [`spell::cond::ALL_OF`] over the two. A `c` that is compound itself refuses.
pub(super) fn both(nth: spell::Cond, c: spell::Cond) -> Result<Row, Refusal> {
    use spell::cond::{ALL_OF, ANY_OF, NONE};
    match c.kind {
        NONE => Ok(alone(nth)),
        ANY_OF | ALL_OF => Err("engine:nth each turn with an intervening if".into()),
        _ => {
            let all = spell::Cond {
                kind: ALL_OF,
                ..spell::Cond::NONE
            };
            Ok((all, [nth, c]))
        }
    }
}

/// A trigger row's condition, its members when it is compound, and its extra
/// `this` bits for the count `nth` of its event (`None` for a plain trigger),
/// or which of its occurrences are heard (`which`), of the event's batches (`batch`); `once` marks the "only once
/// each turn" limit (CR 603.2h), whose `nth` is `Some(1)`. A counters row
/// carries its own once-each-turn mark (`counters::ONCE`), so it adds no
/// condition here.
pub(super) fn cond(
    (on, ev): (On, &TriggerEvent),
    ((nth, once, counters, own_attack), (which, batch)): (Count, (Which, bool)),
    body: &Body,
    (st, c): (&Subtypes, &mut routine::Compiled),
) -> Result<(Row, u8), Refusal> {
    match which {
        Which::FromNth if on != On::Cast => return Err("engine:nth each turn and later".into()),
        Which::OfTurn if on != On::Cast => return Err("engine:nth of a turn".into()),
        _ => {}
    }
    // The condition of the body alone, with its own members.
    let plain = || -> Result<Row, Refusal> {
        let c = asked((on, ev), body, (st, c))?;
        if let TriggerEvent::NthCounterPut { nth, .. } = ev {
            // CR 122.6, 603.4: the count, beside any condition of the body.
            return both(counter(*nth), c);
        }
        Ok((c, routine::trigger_members(body, on, c, st)?))
    };
    Ok(match nth {
        // CR 603.2, 508.1: "the first time this attacks each turn" counts the
        // object's own declared attacks, never the once-each-turn mark.
        Some(1) if own_attack && !once => attack(plain()?)?,
        // CR 603.2, 601.2c: "the first time it becomes a target each turn" counts what the permanent was
        // a target of, never the once-each-turn mark.
        Some(1) if on == On::BecomesTarget && !once => targeted(ev, plain()?)?,
        // CR 603.2, 701.26a: the first time a permanent becomes tapped each turn asks for no mark of an
        // earlier time on it, never for the once-each-turn mark.
        Some(1) if matches!(ev, TriggerEvent::BecomesTapped(_)) && !once && !batch => {
            // Wrong compile (scenario mutant): the ability triggers once each turn, for one permanent.
            if crate::toggle::on("first-tap-is-once-each-turn") {
                return Ok((plain()?, this::ONCE_EACH_TURN));
            }
            (both(spell::first_tapped(), plain()?.0)?, 0)
        }
        // CR 603.2, 122.6: the first time counters are put on the permanent, whoever puts them.
        Some(1) if super::counters::first(ev, nth, once) => {
            let bit = super::counters::first_bit(ev)?;
            (both(spell::first_time(bit), plain()?.0)?, 0)
        }
        // CR 603.2h: the once-each-turn mark is on the row, not a tally.
        Some(_) if counters => (alone(spell::Cond::NONE), 0),
        // CR 603.2h: once each turn is the row's own mark, never the tally.
        Some(1) if once => (plain()?, this::ONCE_EACH_TURN),
        // Wrong compile (scenario mutant): "the first time" as the once-each-turn
        // mark (CR 603.2h: a loss before the source arrived leaves the next first).
        Some(1)
            if (on == On::LoseLife && crate::toggle::on("first-life-loss-is-once-each-turn"))
                || (on == On::CreatesToken
                    && crate::toggle::on("first-token-created-is-once-each-turn")) =>
        {
            (plain()?, this::ONCE_EACH_TURN)
        }
        Some(n)
            if matches!(
                on,
                On::Draw | On::GainLife | On::LoseLife | On::Cast | On::CreatesToken
            ) =>
        {
            (tally(on, (n, which), ev, body, (st, c))?, 0)
        }
        // CR 603.2, 603.2c, 701.25d: "one or more", a surveil or an upkeep, for the first time each turn. Wrong
        // compile (scenario mutants): the once-each-turn mark, which misses what happened before the
        // source was there.
        Some(1) if by_watch((on, batch), ev) => {
            if marked_first(on, ev) {
                return Ok((plain()?, this::ONCE_EACH_TURN));
            }
            (tally(on, (1, Which::Nth), ev, body, (st, c))?, 0)
        }
        // CR 603.2h, 603.4: once each turn, and any intervening "if" too.
        Some(1) => (plain()?, this::ONCE_EACH_TURN),
        Some(_) => return Err("engine:nth each turn".into()),
        None => {
            let (c, members) = plain()?;
            ((crate::dmgtrig::amount_row(ev, c)?, members), 0)
        }
    })
}

/// The row and `this` bits of "for the first time each turn" of a permanent that becomes a target (CR
/// 603.2): of any spell or ability, or of one the trigger's controller controls. Wrong compile (scenario
/// mutant): the once-each-turn mark (CR 603.2h: what targeted it before it had the ability is missed).
fn targeted(ev: &TriggerEvent, plain: Row) -> Result<(Row, u8), Refusal> {
    let TriggerEvent::BecomesTarget { by, of, .. } = ev else {
        return Err("engine:nth each turn".into());
    };
    let seat = match (by, of) {
        (PlayerSet::All, Filter::Any) => false,
        (PlayerSet::One(PlayerRef::You), Filter::Any) => true,
        _ => return Err("engine:first time as a target of some spells".into()),
    };
    if crate::toggle::on("first-target-is-once-each-turn") {
        return Ok((plain, this::ONCE_EACH_TURN));
    }
    Ok((both(spell::first_targeted(seat), plain.0)?, 0))
}

/// The row and `this` bits of the source's "first time this attacks each
/// turn" (CR 603.2, 508.1, 508.4): its declared attacks this turn equal one
/// (`cond::OBJ_TURN_NTH`), beside the body's own condition `plain`. Wrong
/// compiles (scenario mutants): the once-each-turn mark in the count's place
/// (CR 603.2h: an attack that did not trigger leaves the next one the first),
/// or no count at all.
fn attack(plain: Row) -> Result<(Row, u8), Refusal> {
    if crate::toggle::on("first-attack-is-once-each-turn") {
        return Ok((plain, this::ONCE_EACH_TURN));
    }
    if crate::toggle::on("first-attack-counts-every-attack") {
        return Ok((plain, 0));
    }
    let own = spell::obj_turn_nth(spell::ATTACKS_TURN, gx_prog::filter::cmp::EQ, 1);
    Ok((both(own, plain.0)?, 0))
}
