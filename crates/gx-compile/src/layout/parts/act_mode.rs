//! `gx-compile::layout::parts::act_mode`: the activation conditions that ride
//! in a `leg::REQUIRES_CONTROL` leg's `n` as mode bits (CR 602.5b):
//! a this-turn tally against a constant (`tally::ACT_HISTORY`, CR 500.4),
//! "activate only during your turn" (`leg::YOUR_TURN`, CR 102.1) and a count
//! of every card in the activator's graveyard or hand (`leg::CARDS_IN`, with
//! `leg::IN_HAND` and `leg::EXACT`; CR 404.1, 402.1). The engine tests them
//! as the ability is offered (`gx-core::control::activate::costs::requires`).
//!
//! "Activate only if an opponent ..." ([`opponent`], CR 102.2) is one of those
//! tests, or a count of permanents, or a poison count (`spell_legs::OPP_POISON`),
//! under the kind `spell_legs::REQUIRES_OPPONENT`: the engine asks it of each
//! opponent in the activator's place.
//!
//! [`more`] makes the legs of different names or colours
//! (`spell_legs::DIFF_NAMES`, `DIFF_COLOURS`, CR 201.2, 105.2), of a count of
//! the activator's permanents and graveyard cards together
//! (`spell_legs::YARD_AND_BOARD`, CR 404.1), of "fewer than" a permanent or
//! card count (`spell_legs::FEWER`, `CARDS_FEWER`) and of a life total
//! (`spell_legs::LIFE_ABSOLUTE`, CR 119.1); and of the cards in exile the
//! activator owns (`spell_legs::IN_EXILE`, CR 406.1), a test of the source's
//! host (`spell_legs::HOST_MATCHES`, CR 303.4) and a per-turn maximum that is
//! a count (`spell_legs::MAX_PER_COUNT`, CR 602.5). An opponent leg may ask
//! for more permanents than the activator's (`spell_legs::OPP_MORE`).

use super::Refusal;
use gx_ir::ability::ActCond;
use gx_ir::arith::{DistinctProp, History, WatchEdge};
use gx_ir::effect::Counter;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{self, leg, tally};
use gx_prog::spell_legs;

/// The leg of a turn or card-count condition `c`; any other condition is
/// `act_cond`'s own arm, refused here as a program error.
pub(super) fn leg(c: &ActCond) -> Result<spell::Leg, Refusal> {
    // CR 602.5b, 500.4: a this-turn tally against a constant; the tally id
    // and comparison ride in the filter slot.
    if let Some(count) = counted(c) {
        let (id, cmp, n) = count?;
        let theirs = matches!(
            c,
            ActCond::Watched {
                who: PlayerSet::Opponents(_),
                ..
            }
        );
        return Ok(spell::Leg {
            kind: if theirs {
                spell_legs::REQUIRES_OPPONENT
            } else {
                leg::REQUIRES_CONTROL
            },
            n: tally::ACT_HISTORY | u16::from(n),
            filter: tally::history_filter(id, crate::routine::m1p::history::code(cmp)),
        });
    }
    // CR 602.5: one of two tallies is enough.
    if let ActCond::Either(a, b) = c {
        let (first, second) = (leg(a)?, leg(b)?);
        let mut asked = tally::asked(&second);
        let (Some(other), None) = (asked.next(), asked.next()) else {
            return Err("compile:activation mode".into());
        };
        if [&first, &second]
            .iter()
            .any(|l| l.kind != leg::REQUIRES_CONTROL || l.n & tally::ACT_HISTORY == 0)
        {
            return Err("compile:activation mode".into());
        }
        return Ok(spell::Leg {
            filter: tally::or_history(first.filter, other),
            ..first
        });
    }
    // CR 602.5e, 605.3a: no count and no turn; a leg of its own says who pays has no time for it.
    if *c == ActCond::AsInstant {
        return Ok(spell::Leg {
            kind: leg::INSTANT_ONLY,
            n: 0,
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    let n = match *c {
        ActCond::YourTurn => leg::YOUR_TURN,
        ActCond::ByAnOpponent => leg::YOUR_TURN | gx_prog::spell_legs::NOT_CONTROLLER,
        ActCond::YourUpkeep => leg::YOUR_TURN | leg::YOUR_UPKEEP,
        ActCond::CombatWindow(w) => {
            leg::YOUR_TURN | leg::COMBAT_WINDOW | u16::from(crate::casting::combat_window_code(w))
        }
        ActCond::MaxSpeed => leg::MAX_SPEED,
        ActCond::CitysBlessing => leg::MAX_SPEED | leg::BLESSING,
        ActCond::DungeonCompleted => leg::MAX_SPEED | leg::DUNGEON,
        ActCond::CardsIn { zone, n, exact } => {
            let z = match zone {
                Zone::Graveyard => 0,
                Zone::Hand => leg::IN_HAND,
                _ => return Err("engine:activation count zone".into()),
            };
            leg::CARDS_IN | z | if exact { leg::EXACT } else { 0 } | u16::from(n)
        }
        _ => return Err("compile:activation mode".into()),
    };
    Ok(spell::Leg {
        kind: leg::REQUIRES_CONTROL,
        n,
        filter: gx_prog::filter::Filter::ANY,
    })
}

/// The leg of "activate only if an opponent ..." (CR 602.5b, 102.2, 800.4a):
/// the activator's own test of the same condition, of kind
/// `spell_legs::REQUIRES_OPPONENT`, which the engine asks of each opponent
/// still in the game. The forms are the front end's (`act_cond::opponent`): N or
/// more poison counters (CR 122.1f), a this-turn tally (CR 500.4), their turn
/// (CR 102.1), N or more cards in their graveyard (CR 404.1) or permanents
/// they control passing a filter (CR 109.5); any other refuses by name.
pub(super) fn opponent(c: &Cond, st: &crate::filter::Subtypes) -> Result<spell::Leg, Refusal> {
    let refuse = || Refusal::from("engine:activation opponent condition");
    let count = |v: &Value| match *v {
        Value::Fixed(n) => u8::try_from(n).ok().filter(|n| *n >= 1).ok_or_else(refuse),
        _ => Err(refuse()),
    };
    let own = match c {
        Cond::OpponentCounters(Counter::Poison, Cmp::Ge, v) => spell::Leg {
            kind: leg::REQUIRES_CONTROL,
            n: spell_legs::OPP_POISON | u16::from(count(v)?),
            filter: gx_prog::filter::Filter::ANY,
        },
        Cond::OpponentHistory(history, cmp, Value::Fixed(n)) => {
            // CR 800.4i: the engine asks an opponent who left as well, so only for what one did.
            crate::routine::m1p::history::finds_who_left(*history, *cmp, &Value::Fixed(*n))?;
            leg(&ActCond::TurnHistory {
                who: PlayerSet::One(PlayerRef::You),
                history: *history,
                cmp: *cmp,
                n: u8::try_from(*n).map_err(|_| refuse())?,
            })?
        }
        Cond::Not(x) if **x == Cond::ActivePlayerIs(PlayerRef::You) => leg(&ActCond::YourTurn)?,
        Cond::OpponentCount(Filter::AllOf(v), Cmp::Ge, n) => match v.as_slice() {
            [Filter::Zone(Zone::Graveyard), Filter::Owner(Relation::You)] => {
                leg(&ActCond::CardsIn {
                    zone: Zone::Graveyard,
                    n: count(n)?,
                    exact: false,
                })?
            }
            [
                Filter::Zone(Zone::Battlefield),
                Filter::Controller(Relation::You),
                f,
            ] => super::act_cond(
                &ActCond::Controls {
                    n: count(n)?,
                    filter: f.clone(),
                },
                st,
            )?,
            _ => return Err(refuse()),
        },
        // CR 602.5b, 109.5: more permanents passing the filter than the
        // activator, each side counted as the count leg counts.
        Cond::OpponentHasMore(Measure::Count(f)) => spell::Leg {
            n: spell_legs::OPP_MORE,
            ..super::act_cond(
                &ActCond::Controls {
                    n: 1,
                    filter: f.clone(),
                },
                st,
            )?
        },
        _ => return Err(refuse()),
    };
    Ok(spell::Leg {
        kind: spell_legs::REQUIRES_OPPONENT,
        ..own
    })
}

/// The id the leg of a watched count ([`counted`]) holds until [`name_watches`] names its watch: a
/// local watch id past every list, so a leg left with it reads no tally and never holds, and the
/// program's link refuses it.
const UNNAMED: u16 = tally::WATCH_LOCAL | 0xFF;

/// The tally id of a condition's this-turn count: a fixed one, or [`UNNAMED`] for a watch that
/// [`name_watches`] lists, of the activator's own events or of every seat's (CR 602.5b, 500.4).
/// `None` for a condition that counts no event of the turn.
fn counted(c: &ActCond) -> Option<Result<(u16, Cmp, u8), Refusal>> {
    let you = PlayerSet::One(PlayerRef::You);
    let (id, cmp, n) = match c {
        ActCond::TurnHistory {
            who,
            history: History::Attacked,
            cmp,
            n,
        } if *who == you => (Ok(UNNAMED), cmp, n),
        ActCond::TurnHistory {
            who,
            history,
            cmp,
            n,
        } => (
            crate::routine::m1p::history::activation_tally(who, *history),
            cmp,
            n,
        ),
        ActCond::Watched { who, cmp, n, .. } => {
            let id = match who {
                PlayerSet::All => Ok(UNNAMED | tally::EVERY_SEAT),
                w if *w == you => Ok(UNNAMED),
                // CR 102.2: once by some opponent is once by them all; the leg is asked of each.
                PlayerSet::Opponents(PlayerRef::You) if (*cmp, *n) == (Cmp::Ge, 1) => Ok(UNNAMED),
                _ => Err("engine:activation turn history".into()),
            };
            (id, cmp, n)
        }
        _ => return None,
    };
    Some(id.map(|id| (id, *cmp, *n)))
}

/// The watches the condition `c` asks for, in the order [`push`] makes their legs. "You attacked"
/// watches every declared attacker, as each is a creature (CR 508.1a); one put onto the battlefield
/// attacking was not declared (CR 508.4).
fn watched<'a>(c: &'a ActCond, out: &mut Vec<(WatchEdge, &'a Filter)>) {
    match c {
        ActCond::TurnHistory {
            who: PlayerSet::One(PlayerRef::You),
            history: History::Attacked,
            ..
        } => out.push((WatchEdge::Attacked, &Filter::Any)),
        ActCond::Watched { edge, filter, .. } => out.push((*edge, filter)),
        ActCond::AllOf(all) => all.iter().for_each(|c| watched(c, out)),
        ActCond::Either(a, b) => [a, b].into_iter().for_each(|c| watched(c, out)),
        _ => {}
    }
}

/// Lists the watches of the condition `c` in the ability's own `watches` and names each in its leg
/// of `legs` (`tally::watch_local`), as a routine's read does.
pub(in crate::layout) fn name_watches(
    c: &ActCond,
    legs: &mut [spell::Leg],
    watches: &mut Vec<tally::Watch>,
    st: &crate::filter::Subtypes,
) -> Result<(), Refusal> {
    let mut asked = Vec::new();
    watched(c, &mut asked);
    let mut asked = asked.into_iter();
    legs.iter_mut().try_for_each(|l| {
        tally::rename(l, |id| {
            if id & UNNAMED != UNNAMED {
                return Ok(None);
            }
            let (edge, f) = asked.next().ok_or("compile:activation watch")?;
            let own = crate::routine::m1p::history::watch_of_source(edge, f, watches, st)?;
            Ok(Some(id & !UNNAMED | own))
        })
    })
}

/// Pushes the legs of the condition `c` onto `legs`: one, or one for each
/// condition of an [`ActCond::AllOf`], each of which must hold (CR 602.5b).
pub(in crate::layout) fn push(
    c: &ActCond,
    legs: &mut Vec<spell::Leg>,
    st: &crate::filter::Subtypes,
) -> Result<(), Refusal> {
    match c {
        ActCond::AllOf(all) => {
            for c in all {
                legs.push(super::act_cond(c, st)?);
            }
        }
        // CR 118.7e, 601.2b: which half of a hybrid symbol of the ability's own cost the
        // source's mana cost takes away is not read.
        ActCond::PowerUp if legs.iter().any(|l| l.kind == leg::FLEX_PIP) => {
            return Err("engine:power up of a hybrid symbol".into());
        }
        c => legs.push(super::act_cond(c, st)?),
    }
    Ok(())
}

/// Refuses a power-up ability whose card's own mana cost `own` has a symbol the player paying
/// would choose a half of (CR 118.7e): `{2/colour}`, or a hybrid with both halves in the
/// ability's cost. The engine reads neither choice
/// (`gx-core::control::activate::costs::reduce`).
pub(in crate::layout) fn power_up_of(
    r: &super::super::AbilityRow,
    own: Option<&gx_ir::cost::ManaCost>,
) -> Result<(), Refusal> {
    use gx_ir::cost::FlexPip;
    if !r.legs.iter().any(|l| l.kind == leg::LESS_BY_OWN_COST) {
        return Ok(());
    }
    let asks = |c: gx_ir::filter::Colour| r.cost.get(c as usize).is_some_and(|&n| n > 0);
    let chosen = own.is_some_and(|m| {
        m.flex.iter().any(|p| match p {
            FlexPip::TwoGeneric(_) => true,
            FlexPip::Hybrid(a, b) | FlexPip::HybridPhyrexian(a, b) => asks(a) && asks(b),
            FlexPip::Phyrexian(_) => false,
        })
    });
    if chosen {
        return Err("engine:power up by a hybrid symbol".into());
    }
    Ok(())
}

/// Refuses a power-up ability that an effect grants: the permanent that gets it may have any
/// mana cost, so [`power_up_of`] cannot be asked (CR 118.7e).
pub(in crate::layout) fn not_granted(limits: &gx_ir::ability::Limits) -> Result<(), Refusal> {
    if limits.cond == Some(ActCond::PowerUp) {
        return Err("engine:power up granted".into());
    }
    Ok(())
}

/// The leg that asks every player still in the game, or each opponent against the activator (CR 602.5).
fn of_players(c: &ActCond, st: &crate::filter::Subtypes) -> Result<spell::Leg, Refusal> {
    let one = |c: &ActCond, bits: fn(u16) -> Option<u16>| {
        let l = super::act_cond(c, st)?;
        let n = bits(l.n).filter(|_| l.kind == leg::REQUIRES_CONTROL);
        let kind = spell_legs::REQUIRES_OPPONENT;
        n.map(|n| spell::Leg { kind, n, ..l })
            .ok_or_else(|| "compile:activation mode".into())
    };
    match c {
        // CR 102.1: the count of the activator's own cards, asked of every player.
        ActCond::SomePlayer(c) => one(c, |n| {
            (n & leg::CARDS_IN != 0).then_some(n | spell_legs::ANYONE)
        }),
        // CR 109.5: each side counted as the count leg counts.
        ActCond::OpponentLeads { by, filter } => {
            let filter = filter.clone();
            let mut l = one(&ActCond::Controls { n: 1, filter }, |_| {
                Some(spell_legs::OPP_MORE)
            })?;
            l.n |= u16::from(*by);
            Ok(l)
        }
        _ => Err("compile:activation mode".into()),
    }
}

/// The leg of [`ActCond::DifferentAmong`], [`ActCond::YardAndBoard`],
/// [`ActCond::Not`] of the activator's turn, a permanent count or a card count at least `n`, or
/// [`ActCond::LifeAtLeast`] (CR 602.5b); an `AllOf` is its arms' legs, each
/// made by `ability_row`, and anything else refuses by name.
pub(super) fn more(c: &ActCond, st: &crate::filter::Subtypes) -> Result<spell::Leg, Refusal> {
    let compile = |f: &Filter| crate::filter::compile(f, crate::filter::Site::Other, st);
    let (kind, n, filter) = match c {
        ActCond::AsInstant => return leg(c),
        ActCond::CountersAmong {
            kind: Counter::Loyalty,
            n,
            filter,
        } => (
            spell_legs::REQUIRES_POWERS,
            spell_legs::LOYALTY | u16::from(*n),
            compile(filter)?,
        ),
        ActCond::DifferentAmong { prop, n, filter } => {
            let bit = match prop {
                DistinctProp::Names => spell_legs::DIFF_NAMES,
                DistinctProp::Colours => spell_legs::DIFF_COLOURS,
                _ => return Err("engine:activation different values".into()),
            };
            (
                spell_legs::REQUIRES_POWERS,
                bit | u16::from(*n),
                compile(filter)?,
            )
        }
        ActCond::YardAndBoard { n, filter } => (
            spell_legs::REQUIRES_YARD,
            spell_legs::YARD_AND_BOARD | u16::from(*n),
            compile(filter)?,
        ),
        ActCond::LifeAtLeast(n @ 1..=0xFF) => (
            leg::REQUIRES_CONTROL,
            leg::LIFE_ABOVE_START | spell_legs::LIFE_ABSOLUTE | n,
            gx_prog::filter::Filter::ANY,
        ),
        // CR 102.1, 800.4j: "it's not your turn".
        ActCond::Not(x) if **x == ActCond::YourTurn => (
            leg::REQUIRES_CONTROL,
            leg::YOUR_TURN | leg::NOT_YOURS,
            gx_prog::filter::Filter::ANY,
        ),
        // CR 602.5b: "fewer than" the count the inner condition asks for.
        ActCond::Not(inner) => {
            let bit = match **inner {
                ActCond::Controls { n: 1.., .. } => spell_legs::FEWER,
                ActCond::CardsIn {
                    n: 1..,
                    exact: false,
                    ..
                } => spell_legs::CARDS_FEWER,
                _ => return Err("engine:activation negated condition".into()),
            };
            let l = super::act_cond(inner, st)?;
            return Ok(spell::Leg { n: l.n | bit, ..l });
        }
        ActCond::Either(..) => return leg(c),
        ActCond::SomePlayer(_) | ActCond::OpponentLeads { .. } => return of_players(c, st),
        // CR 406.1, 108.3: the exiled cards the activator owns.
        ActCond::ExileOwned(n @ 1..) => (
            leg::REQUIRES_CONTROL,
            leg::CARDS_IN | spell_legs::IN_EXILE | u16::from(*n),
            gx_prog::filter::Filter::ANY,
        ),
        // CR 301.5, 303.4: the permanent the source is attached to.
        ActCond::HostMatches(f) => (
            leg::REQUIRES_CONTROL,
            leg::SOURCE_MATCHES | spell_legs::HOST_MATCHES,
            compile(f)?,
        ),
        // CR 602.5: the most uses this turn is a count of the activator's
        // permanents, filled as the count leg fills them.
        ActCond::MaxPerTurnCount(f) => (
            spell_legs::MAX_PER_TURN,
            spell_legs::MAX_PER_COUNT,
            crate::filter::compile_with(
                f,
                crate::filter::Site::Other,
                st,
                crate::filter::fills::ACTIVATION,
            )?,
        ),
        _ => return Err("compile:activation mode".into()),
    };
    Ok(spell::Leg { kind, n, filter })
}
