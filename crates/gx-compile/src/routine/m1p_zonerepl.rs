//! `gx-compile::routine::m1p_zonerepl`: the M1P-8b lane's compile path (CR 614.1a,
//! 614.1c, 614.12, 113.6, 401.3). `replace::row` calls [`row`] with the
//! replacement and the face's definitions so far; each of the three IR shapes
//! compiles to one `ZoneMove` row:
//!
//! - [`Repl::EntersTapped`] of exactly "a creature an opponent controls": the
//!   entering move ([`ENTER`]) with affected filter
//!   [`filter::ENTERING_OPPONENT_CREATURE`] and the routine
//!   [`routine::ZONE_REPL`] argument [`TAPPED`]; over any other filter that reads
//!   only types, colours, subtypes, controller and owner, the row is a program
//!   filter tested on the object as it would enter (issue 2726, CR 614.12);
//! - [`Repl::ToGraveyardInstead`] of exactly "an instant or sorcery card, not a
//!   token" to exile: every move to a graveyard ([`GRAVEYARD`]) of an object
//!   passing [`filter::SPELL_CARD`], by `REDIRECT` to exile;
//! - [`Repl::SelfToLibraryShuffled`]: the same moves of the source itself in
//!   whatever zone it is ([`filter::SELF_ANYWHERE`], CR 113.6), by
//!   [`routine::ZONE_REPL`] argument [`SHUFFLED`] or [`REVEALED_SHUFFLED`].
//!
//! - [`Repl::ToGraveyardInstead`] of `Any` (sb-run16): every move to a
//!   graveyard, by `REDIRECT` to exile, affected [`filter::ANY`];
//! - [`Repl::DiesInstead`] (sb-run16): each move from the battlefield to a
//!   graveyard of the source, any permanent or a creature an opponent
//!   controls, by `REDIRECT` to exile.
//!
//! - [`Repl::RegenerateSelf`]: each destruction of the source itself, by
//!   the `REGENERATE` routine with no shield row (CR 701.19b, 614.8).
//!
//! - [`Repl::CantEnter`] (CR 614.17d): a `CANT` drop of the entering move
//!   of an object passing the filter, from the named zone only.
//!
//! Every other filter or destination refuses by name.

use crate::filter::Refusal;
use crate::replace::{ProgFilters, ReplDef, class, filter, kind, qual, routine};
use gx_ir::ability::Repl;
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType, Filter, ObjRef, Relation, Zone};

/// The zone-move class bit of any zone to the battlefield (`ZoneClass::Enter`).
pub const ENTER: u16 = 1 << 0;

/// The zone-move class bit of any zone other than the battlefield to a
/// graveyard (`ZoneClass::ToGraveyard`: discard, mill, countered, resolved).
pub const TO_GRAVEYARD: u16 = 1 << 7;

/// The zone-move class bits of every move to a graveyard: from the battlefield
/// (`ZoneClass::Die`) or from any other zone (`ZoneClass::ToGraveyard`).
pub const GRAVEYARD: u16 = 1 << 1 | TO_GRAVEYARD;

/// The qualifier rows of a move from a graveyard and from a library
/// (`gx_view::repl_index::rebound::FROM_GRAVEYARD`, `FROM_LIBRARY`).
const FROM_GRAVEYARD: u8 = 13;
const FROM_LIBRARY: u8 = 14;

/// [`routine::ZONE_REPL`]'s argument: the entering object enters tapped.
pub const TAPPED: u16 = 2;

/// [`routine::ZONE_REPL`]'s argument: the entering object enters untapped,
/// whatever tapped it (CR 614.1c, 614.12).
pub const UNTAPPED: u16 = 3;

/// [`routine::ZONE_REPL`]'s argument: the move goes to its owner's library and
/// that library is shuffled (CR 401.3, 701.24).
pub const SHUFFLED: u16 = 0;

/// [`routine::ZONE_REPL`]'s argument: as [`SHUFFLED`], the object revealed
/// first (CR 701.20a).
pub const REVEALED_SHUFFLED: u16 = 1;

/// The exec zone code of exile (`gx_core::exec::zone_code::EXILE`), the
/// argument of `REDIRECT`.
const EXILE: u16 = 5;

/// The exec zone code of the battlefield (`gx_core::exec::zone_code::BATTLEFIELD`).
const BATTLEFIELD: u16 = 2;

/// The qualifier row of a discard only (`gx_view::repl_index::qual::DISCARDED`).
const DISCARDED: u8 = 8;

/// Refuses a filter that reads what an object about to enter does not have yet
/// (a token's status, counters, tapped or combat state, history); the engine
/// builds only its types, colours, subtypes, controller and owner (CR 614.12).
fn entering_reads(f: &Filter) -> Result<(), Refusal> {
    match f {
        Filter::Any
        | Filter::Type(_)
        | Filter::Subtype(_)
        | Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        | Filter::Controller(_)
        | Filter::Owner(_)
        | Filter::SameObject(_) => Ok(()),
        Filter::AllOf(ps) | Filter::AnyOf(ps) => ps.iter().try_for_each(entering_reads),
        Filter::Not(p) => entering_reads(p),
        _ => Err("engine:zonerepl entering filter reads".into()),
    }
}

/// "A creature an opponent controls", as the front lowers it.
fn opponent_creature(f: &Filter) -> bool {
    *f == Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ])
}

/// "A creature dealt damage by this permanent this turn", as the front lowers it.
fn dealt_by_source_creature(f: &Filter) -> bool {
    *f == Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::WasDealtDamageBy(ObjRef::Source),
    ])
}

/// "An instant or sorcery card, not a token", as the front lowers it.
fn spell_card(f: &Filter) -> bool {
    *f == Filter::AllOf(vec![
        Filter::AnyOf(vec![
            Filter::Type(CardType::Instant),
            Filter::Type(CardType::Sorcery),
        ]),
        Filter::Any,
        Filter::Not(Box::new(Filter::Token)),
    ])
}

/// "A nontoken creature an opponent owns", as the front lowers it.
fn opponent_owned_nontoken_creature(f: &Filter) -> bool {
    *f == Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Owner(Relation::Opponent),
        Filter::Not(Box::new(Filter::Token)),
    ])
}

/// "A creature card not on the battlefield owned by an opponent", as the front
/// lowers it.
fn opponent_owned_off_battlefield_creature(f: &Filter) -> bool {
    *f == Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
        Filter::Owner(Relation::Opponent),
    ])
}

/// [`Repl::DiesInstead`] (sb-run16; CR 614.1a, 700.4): each move of the
/// affected object from the battlefield to a graveyard (`ZoneClass::Die`)
/// goes to exile by `REDIRECT`: the source itself (`SELF`), any permanent
/// (`ANY`), a creature an opponent controls ([`filter::OPPONENT_CREATURE`]),
/// or a nontoken creature an opponent owns
/// ([`filter::OPPONENT_OWNED_NONTOKEN_CREATURE`]).
fn dies_instead(
    objects: &Filter,
    to: &Destination,
    pf: &mut ProgFilters<'_>,
) -> Result<(u16, u16, u16), Refusal> {
    if *to != Destination::Exile {
        return Err("engine:zonerepl dies destination".into());
    }
    let affected = match objects {
        Filter::SameObject(ObjRef::Source) => filter::SELF,
        Filter::Any => filter::ANY,
        f if opponent_creature(f) => filter::OPPONENT_CREATURE,
        f if opponent_owned_nontoken_creature(f) => filter::OPPONENT_OWNED_NONTOKEN_CREATURE,
        // "A creature dealt damage by this permanent this turn" (CR 120.3): a
        // row of the card's filters, read on the object as it dies.
        f if dealt_by_source_creature(f) => pf.code(f)?,
        _ => return Err("engine:zonerepl dies objects".into()),
    };
    let affected = if crate::toggle::on("dies-instead-any-object") {
        filter::ANY
    } else {
        affected
    };
    Ok((
        crate::replace::DIE,
        routine::code(routine::REDIRECT, EXILE),
        affected,
    ))
}

/// The row of `r`: one `ZoneMove` definition.
fn def(r: &Repl, pf: &mut ProgFilters<'_>) -> Result<ReplDef, Refusal> {
    let (zq, routine, affected) = match r {
        Repl::EntersTapped(f) if opponent_creature(f) => (
            ENTER,
            routine::code(routine::ZONE_REPL, TAPPED),
            filter::ENTERING_OPPONENT_CREATURE,
        ),
        Repl::EntersTapped(Filter::Any) => (
            ENTER,
            routine::code(routine::ZONE_REPL, TAPPED),
            filter::ANY,
        ),
        // Any other filter is a row of the card's filters, tested on the object
        // as it would exist on the battlefield (CR 614.12).
        Repl::EntersTapped(f) => {
            entering_reads(f)?;
            (
                ENTER,
                routine::code(routine::ZONE_REPL, TAPPED),
                pf.code(f)?,
            )
        }
        // "Lands you control enter untapped": a row of the card's filters, as
        // for the tapped rows over a filter (CR 614.12).
        Repl::EntersUntapped(f) => {
            entering_reads(f)?;
            (
                ENTER,
                routine::code(routine::ZONE_REPL, UNTAPPED),
                pf.code(f)?,
            )
        }
        Repl::ToGraveyardInstead { objects, to } => {
            // sb-run16: every card or token (CR 614.1a).
            let (zq, affected) = match objects {
                Filter::Any => (GRAVEYARD, filter::ANY),
                f if spell_card(f) => (GRAVEYARD, filter::SPELL_CARD),
                f if opponent_owned_off_battlefield_creature(f) => {
                    (TO_GRAVEYARD, filter::OPPONENT_OWNED_NONTOKEN_CREATURE)
                }
                _ => return Err("engine:zonerepl graveyard objects".into()),
            };
            if *to != Destination::Exile {
                return Err("engine:zonerepl graveyard destination".into());
            }
            (zq, routine::code(routine::REDIRECT, EXILE), affected)
        }
        Repl::DiesInstead { objects, to } => dies_instead(objects, to, pf)?,
        Repl::SelfToLibraryShuffled { reveal } => (
            GRAVEYARD,
            routine::code(
                routine::ZONE_REPL,
                if *reveal { REVEALED_SHUFFLED } else { SHUFFLED },
            ),
            filter::SELF_ANYWHERE,
        ),
        _ => return Err("engine:m1p zonerepl shape".into()),
    };
    Ok(ReplDef {
        kind: kind::ZONE_MOVE,
        zq,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: 0,
        routine,
        affected,
        source: filter::ANY,
    })
}

/// The routine form that regenerates the affected object instead
/// (`gx_view::repl_index::routine::REGENERATE`, CR 701.19a).
const REGENERATE: u8 = 9;

/// The qualifier row of a destruction only (`gx_view::repl_index::qual::DESTROYED`).
const DESTROYED: u8 = 1;

/// [`Repl::RegenerateSelf`]: each destruction of the source itself
/// (`ZoneClass::Die`, qualifier destroyed) is replaced by its regeneration,
/// with no shield row to use up (CR 701.19b, 614.8).
const fn regenerate_self() -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq: crate::replace::DIE,
        qualifier: DESTROYED,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(REGENERATE, 0),
        affected: filter::SELF,
        source: filter::ANY,
    }
}

/// [`Repl::CantEnter`]: a `CANT` drop of every move to the battlefield by an
/// object passing `cards`, from the one zone when named (CR 614.17d, 614.17c).
fn cant_enter(
    cards: &Filter,
    from: Option<Zone>,
    pf: &mut ProgFilters<'_>,
) -> Result<ReplDef, Refusal> {
    let qualifier = match from {
        None => qual::ANY,
        Some(Zone::Graveyard) => FROM_GRAVEYARD,
        Some(Zone::Library) => FROM_LIBRARY,
        Some(_) => return Err("engine:zonerepl cant-enter zone".into()),
    };
    let affected = if *cards == Filter::Any {
        filter::ANY
    } else {
        entering_reads(cards)?;
        pf.code(cards)?
    };
    Ok(ReplDef {
        kind: kind::ZONE_MOVE,
        zq: ENTER,
        qualifier,
        class: class::CANT,
        flags: 0,
        routine: routine::code(routine::DROP, 0),
        affected,
        source: filter::ANY,
    })
}

/// The M1P-8b lane's compile path for `r`, pushing its definition onto `out`.
pub(crate) fn row(
    r: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    if *r == Repl::RegenerateSelf {
        if !crate::toggle::on("regenerate-self-dropped") {
            out.push(regenerate_self());
        }
        return Ok(());
    }
    if let Repl::CantEnter { cards, from } = r {
        out.push(cant_enter(cards, *from, pf)?);
        return Ok(());
    }
    // CR 614.1a, 701.9a, 113.6: the source's discard by a spell or ability of
    // an opponent goes onto the battlefield; the causer is read in the engine.
    if let Repl::SelfDiscardedInstead { by, to } = r {
        if *by != Relation::Opponent || *to != Destination::BattlefieldYours {
            return Err("engine:discard instead shape".into());
        }
        out.push(ReplDef {
            kind: kind::ZONE_MOVE,
            zq: TO_GRAVEYARD,
            qualifier: DISCARDED,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REDIRECT, BATTLEFIELD),
            affected: filter::SELF_ANYWHERE,
            source: filter::OPPONENT,
        });
        return Ok(());
    }
    out.push(def(r, pf)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cant_enter_compiles_to_a_can_t_drop_of_the_entering_move() {
        let st = crate::filter::Subtypes::default();
        for (from, q) in [
            (None, qual::ANY),
            (Some(Zone::Graveyard), FROM_GRAVEYARD),
            (Some(Zone::Library), FROM_LIBRARY),
        ] {
            let (mut out, mut rows) = (Vec::new(), Vec::new());
            let mut pf = ProgFilters::new(&st, &mut rows);
            let r = Repl::CantEnter {
                cards: Filter::Type(CardType::Creature),
                from,
            };
            row(&r, &mut out, &mut pf).expect("compiles");
            let [d] = out.as_slice() else {
                panic!("one row")
            };
            assert_eq!(
                (d.kind, d.zq, d.qualifier, d.class),
                (kind::ZONE_MOVE, ENTER, q, class::CANT)
            );
            assert_eq!(d.routine, routine::code(routine::DROP, 0));
            assert_ne!(d.affected, filter::ANY, "the type is read");
        }
        let (mut out, mut rows) = (Vec::new(), Vec::new());
        let mut pf = ProgFilters::new(&st, &mut rows);
        let r = Repl::CantEnter {
            cards: Filter::Any,
            from: Some(Zone::Hand),
        };
        assert!(
            row(&r, &mut out, &mut pf).is_err(),
            "a hand is no named source"
        );
    }

    #[test]
    fn enters_tapped_any_compiles() {
        let (mut out, mut rows) = (Vec::new(), Vec::new());
        let st = crate::filter::Subtypes::default();
        let mut pf = ProgFilters::new(&st, &mut rows);
        row(&Repl::EntersTapped(Filter::Any), &mut out, &mut pf).expect("compiles");
        let [d] = out.as_slice() else {
            panic!("one row")
        };
        assert_eq!(
            (d.kind, d.zq, d.affected, d.source),
            (kind::ZONE_MOVE, ENTER, filter::ANY, filter::ANY)
        );
        assert_eq!(d.routine, routine::code(routine::ZONE_REPL, TAPPED));
    }

    #[test]
    fn enters_untapped_over_a_filter_is_a_program_row() {
        let (mut out, mut rows) = (Vec::new(), Vec::new());
        let st = crate::filter::Subtypes::default();
        let mut pf = ProgFilters::new(&st, &mut rows);
        let lands = Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Controller(Relation::You),
        ]);
        row(&Repl::EntersUntapped(lands), &mut out, &mut pf).expect("compiles");
        let [d] = out.as_slice() else {
            panic!("one row")
        };
        assert_eq!(d.routine, routine::code(routine::ZONE_REPL, UNTAPPED));
        assert_ne!(d.routine, routine::code(routine::ZONE_REPL, TAPPED));
        // A row of the card's filters (bit 15 of the code), never a fixed relation.
        assert_ne!(d.affected & 0x8000, 0);
    }
}
