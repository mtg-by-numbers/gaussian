//! `gx-compile::routine::m1p_zonerepl`: the M1P-8b lane's compile path (CR 614.1a,
//! 614.1c, 614.12, 113.6, 401.3). `replace::row` calls [`row`] with the
//! replacement and the face's definitions so far; each of the three IR shapes
//! compiles to one `ZoneMove` row:
//!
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
use gx_ir::ability::{Repl, ResolvesTo};
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType, Filter, ObjRef, Relation, Zone};

/// The zone-move class bit of any zone to the battlefield (`ZoneClass::Enter`).
pub const ENTER: u16 = 1 << 0;

/// The zone-move class bit of any zone other than the battlefield to a
/// graveyard (`ZoneClass::ToGraveyard`: discard, mill, countered, resolved).
pub const TO_GRAVEYARD: u16 = 1 << 7;

/// The zone-move class bit of any zone other than the battlefield to exile (`ZoneClass::ToExile`).
const TO_EXILE: u16 = 1 << 8;

/// The zone-move class bits of every move to a graveyard: from the battlefield
/// (`ZoneClass::Die`) or from any other zone (`ZoneClass::ToGraveyard`).
pub const GRAVEYARD: u16 = 1 << 1 | TO_GRAVEYARD;

/// "A creature an opponent controls", as the front lowers it.
pub(crate) fn opponent_creature(f: &Filter) -> bool {
    *f == Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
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
/// goes to exile, or to its owner's hand, by `REDIRECT`: the source itself (`SELF`), any permanent
/// (`ANY`), a creature an opponent controls ([`filter::OPPONENT_CREATURE`]),
/// or a nontoken creature an opponent owns
/// ([`filter::OPPONENT_OWNED_NONTOKEN_CREATURE`]).
fn dies_instead(
    objects: &Filter,
    to: &Destination,
    pf: &mut ProgFilters<'_>,
) -> Result<(u16, u16, u16), Refusal> {
    let to = match to {
        // CR 401.4: their owner orders those that go there at one time.
        Destination::LibraryTop | Destination::LibraryBottom => {
            crate::routine::linked::refuse_unlinked("a replacement")?;
            return Ok((
                crate::replace::DIE,
                to_library(to, false)?,
                dying(objects, pf)?,
            ));
        }
        Destination::Exile => routine::ZONE_EXILE,
        // Wrong compile (scenario mutant `DiesToHandExiled`): it is exiled, as others say.
        Destination::Hand if crate::toggle::on("dies-to-hand-exiled") => routine::ZONE_EXILE,
        Destination::Hand => routine::ZONE_HAND,
        _ => return Err("engine:zonerepl dies destination".into()),
    };
    crate::routine::linked::refuse_unlinked("a replacement")?;
    let affected = dying(objects, pf)?;
    Ok((
        crate::replace::DIE,
        routine::code(routine::REDIRECT, to),
        affected,
    ))
}

/// The routine that puts a card on an end of its owner's library in place of a graveyard (CR 401.4, 614.1a).
fn to_library(to: &Destination, reveal: bool) -> Result<u16, Refusal> {
    let end = match (to, reveal) {
        (Destination::LibraryTop, false) => routine::LIBRARY_TOP,
        (Destination::LibraryBottom, false) => routine::LIBRARY_BOTTOM,
        (Destination::LibraryBottom, true) => routine::REVEALED_BOTTOM,
        _ => return Err("engine:zonerepl graveyard destination".into()),
    };
    Ok(routine::code(routine::ZONE_REPL, end))
}

/// The move of a permanent that leaves the battlefield, wherever it goes.
fn leaving() -> u16 {
    // Wrong compile (scenario mutant `LeavesExiledAsItDies`): only its death is changed.
    if crate::toggle::on("leaves-exiled-as-it-dies") {
        crate::replace::DIE
    } else {
        crate::replace::LEAVES
    }
}

/// The qualifier and the filter of the spells sent elsewhere as they resolve (CR 608.2n).
fn resolving(spells: &Filter, pf: &mut ProgFilters<'_>) -> Result<(u8, u16), Refusal> {
    crate::routine::linked::refuse_unlinked("a replacement")?;
    let affected = match spells {
        Filter::SameObject(ObjRef::Source) => filter::SELF,
        f => pf.going(f)?,
    };
    // Wrong compile (scenario mutant `CounteredExiledToo`): a countered spell goes there too.
    let any = crate::toggle::on("as-resolves-however-it-leaves");
    Ok((if any { qual::ANY } else { qual::RESOLVED }, affected))
}

/// The routine that sends a spell elsewhere than to a graveyard as it resolves (CR 608.2n, 614.1a).
fn resolves(to: ResolvesTo) -> u16 {
    match to {
        ResolvesTo::Exile => routine::code(routine::REDIRECT, routine::ZONE_EXILE),
        ResolvesTo::Rebound => routine::code(routine::MADNESS, gx_prog::repl::rebound::ARG),
    }
}

impl crate::replace::ReplDef {
    /// Whether it exiles a spell with rebound's delayed trigger (CR 702.88a).
    pub fn gives_rebound(&self) -> bool {
        self.routine == resolves(ResolvesTo::Rebound)
    }
}

/// The filter of what dies.
fn dying(objects: &Filter, pf: &mut ProgFilters<'_>) -> Result<u16, Refusal> {
    let affected = match objects {
        Filter::SameObject(ObjRef::Source) => filter::SELF,
        Filter::Any => filter::ANY,
        f if opponent_creature(f) => filter::OPPONENT_CREATURE,
        f if opponent_owned_nontoken_creature(f) => filter::OPPONENT_OWNED_NONTOKEN_CREATURE,
        // Any other permanent filter is a row of the card's filters, read on
        // the object as it dies (CR 614.1a, 700.4).
        f => pf.code(f)?,
    };
    Ok(if crate::toggle::on("dies-instead-any-object") {
        filter::ANY
    } else {
        affected
    })
}

/// The row of `r`: one `ZoneMove` definition.
fn def(r: &Repl, pf: &mut ProgFilters<'_>) -> Result<ReplDef, Refusal> {
    let mut qualifier = qual::ANY;
    let (zq, routine, affected) = match r {
        Repl::ToGraveyardInstead {
            objects,
            to,
            uncycled,
        } => {
            if *uncycled {
                qualifier = qual::UNCYCLED;
            }
            // sb-run16: every card or token (CR 614.1a).
            let (zq, affected) = match objects {
                Filter::Any => (GRAVEYARD, filter::ANY),
                f if spell_card(f) => (GRAVEYARD, filter::SPELL_CARD),
                // The source itself in whatever zone it is (CR 113.6).
                Filter::SameObject(ObjRef::Source) => (GRAVEYARD, filter::SELF_ANYWHERE),
                f if opponent_owned_off_battlefield_creature(f) => {
                    (TO_GRAVEYARD, filter::OPPONENT_OWNED_NONTOKEN_CREATURE)
                }
                // Any other card/token filter is a row of the card's filters,
                // read on the moving object from any zone (CR 614.1a).
                f => (GRAVEYARD, pf.going(f)?),
            };
            if *to != Destination::Exile {
                return Err("engine:zonerepl graveyard destination".into());
            }
            crate::routine::linked::refuse_unlinked("a replacement")?;
            (
                zq,
                routine::code(routine::REDIRECT, routine::ZONE_EXILE),
                affected,
            )
        }
        Repl::DiesInstead { objects, to } => dies_instead(objects, to, pf)?,
        // CR 614.1a, 701.20a: from anywhere, revealed as it goes.
        Repl::Revealed(moved) => {
            let Repl::ToGraveyardInstead {
                objects,
                to,
                uncycled,
            } = &**moved
            else {
                return Err("engine:zonerepl revealed shape".into());
            };
            if *uncycled {
                qualifier = qual::UNCYCLED;
            }
            crate::routine::linked::refuse_unlinked("a replacement")?;
            (GRAVEYARD, to_library(to, true)?, pf.going(objects)?)
        }
        Repl::AsResolves(spells, to) => {
            let affected;
            (qualifier, affected) = resolving(spells, pf)?;
            (TO_GRAVEYARD, resolves(*to), affected)
        }
        Repl::LeavesExiled => (
            leaving(),
            routine::code(routine::REDIRECT, routine::ZONE_EXILE),
            filter::SELF,
        ),
        Repl::SelfToLibraryShuffled { reveal } => (
            GRAVEYARD,
            routine::code(
                routine::ZONE_REPL,
                if *reveal {
                    routine::REVEALED_SHUFFLED
                } else {
                    routine::SHUFFLED
                },
            ),
            filter::SELF_ANYWHERE,
        ),
        _ => return Err("engine:m1p zonerepl shape".into()),
    };
    Ok(ReplDef {
        kind: kind::ZONE_MOVE,
        zq,
        qualifier,
        class: class::OTHER,
        flags: 0,
        routine,
        affected,
        source: filter::ANY,
    })
}

/// [`Repl::RegenerateSelf`]: each destruction of the source itself
/// (`ZoneClass::Die`, qualifier destroyed) is replaced by its regeneration,
/// with no shield row to use up (CR 701.19b, 614.8).
const fn regenerate_self() -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq: crate::replace::DIE,
        qualifier: qual::DESTROYED,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::REGENERATE, 0),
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
        Some(Zone::Graveyard) => qual::FROM_GRAVEYARD,
        Some(Zone::Library) => qual::FROM_LIBRARY,
        Some(_) => return Err("engine:zonerepl cant-enter zone".into()),
    };
    let affected = if *cards == Filter::Any {
        filter::ANY
    } else {
        crate::replace::entering::reads(cards)?;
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
            qualifier: qual::DISCARDED,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REDIRECT, routine::ZONE_BATTLEFIELD),
            affected: filter::SELF_ANYWHERE,
            source: filter::OPPONENT,
        });
        return Ok(());
    }
    // CR 614.1a, 701.9a, 701.20a: it may go on top, wherever another effect has sent it by then.
    if let Repl::MayDiscardOnTop { by } = r {
        if *by != Relation::Opponent {
            return Err("engine:discard on top causer".into());
        }
        out.push(ReplDef {
            kind: kind::ZONE_MOVE,
            // Wrong compile (scenario mutant `AnywhereElseIsTheGraveyard`): not once it goes to exile.
            zq: if crate::toggle::on("anywhere-else-is-the-graveyard") {
                TO_GRAVEYARD
            } else {
                TO_GRAVEYARD | TO_EXILE
            },
            qualifier: qual::DISCARDED,
            class: class::OTHER,
            flags: crate::replace::flags::OPTIONAL,
            routine: routine::code(routine::ZONE_REPL, routine::REVEALED_TOP),
            affected: pf.code(&Filter::Owner(Relation::You))?,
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
            (Some(Zone::Graveyard), qual::FROM_GRAVEYARD),
            (Some(Zone::Library), qual::FROM_LIBRARY),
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
}
