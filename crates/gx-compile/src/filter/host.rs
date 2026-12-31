//! `gx-compile::filter::host`: [`Filter::AttachedToMatching`], the filter on
//! the permanent an attachment is attached to (CR 301.5, 303.4, 613), as one
//! [`atom::HOST`] literal over the host's fact bits.
//!
//! The gx-prog filter is flat atoms over one candidate, so the host's filter
//! must be a conjunction of host facts: card types, "you" or "an opponent"
//! controls, attacking. Anything else (a subtype, a colour, a disjunction)
//! refuses `engine:host filter`. An empty conjunction ("attached to a
//! permanent") tests that the host is a permanent of any controller (a player
//! can be a host, and the atom reads a permanent's characteristics).

use gx_ir::filter::{CardType, Filter, Relation};
use gx_prog::filter::{atom, cmp, worn::attached};

use super::{Lit, Refusal, Scratch, Subtypes};

const REFUSAL: &str = "engine:host filter";

/// The host-fact mask of the host filter `f` (conjunctions only).
fn mask(f: &Filter) -> Result<u8, Refusal> {
    use atom::host as h;
    Ok(match f {
        Filter::Any | Filter::Permanent => 0,
        Filter::Type(CardType::Creature) => h::CREATURE,
        Filter::Type(CardType::Land) => h::LAND,
        Filter::Type(CardType::Artifact) => h::ARTIFACT,
        Filter::Type(CardType::Enchantment) => h::ENCHANTMENT,
        Filter::Type(CardType::Planeswalker) => h::PLANESWALKER,
        Filter::Attacking => h::ATTACKING,
        Filter::Controller(Relation::You) => h::YOU,
        Filter::Controller(Relation::Opponent) => h::OPPONENT,
        Filter::AllOf(xs) => {
            let mut m = 0;
            for x in xs {
                m |= mask(x)?;
            }
            m
        }
        _ => return Err(REFUSAL.into()),
    })
}

/// The descriptor of an attached-permanent filter (CR 301.5, 303.4): a conjunction of card
/// types, colours, one controller relation and subtypes, as marked words in `Filter.subs`
/// ([`attached`]). Any other filter refuses `engine:attached permanent filter`.
fn attached_descriptor(f: &Filter, table: &Subtypes, sx: &Scratch<'_>) -> Result<i16, Refusal> {
    struct D {
        types: u16,
        colours: u8,
        controller: u8,
        ids: Vec<u16>,
    }
    fn walk(f: &Filter, table: &Subtypes, d: &mut D) -> Result<(), Refusal> {
        let refusal = || "engine:attached permanent filter".to_owned();
        match f {
            Filter::Any | Filter::Permanent => Ok(()),
            Filter::AllOf(v) => {
                for x in v {
                    walk(x, table, d)?;
                }
                Ok(())
            }
            Filter::Type(t) => {
                d.types |= 1u16 << super::type_bit(*t);
                Ok(())
            }
            Filter::Colour(c) => {
                d.colours |= 1u8 << super::colour_bit(*c);
                Ok(())
            }
            Filter::Subtype(name) => {
                let id = table.id(name)?;
                if id & attached::MARK != 0 || d.ids.len() >= 8 {
                    return Err(refusal());
                }
                if !d.ids.contains(&id) {
                    d.ids.push(id);
                }
                Ok(())
            }
            Filter::Controller(Relation::You) => {
                if d.controller != attached::ANY && d.controller != attached::YOU {
                    return Err(refusal());
                }
                d.controller = attached::YOU;
                Ok(())
            }
            Filter::Controller(Relation::Opponent) => {
                if d.controller != attached::ANY && d.controller != attached::OPPONENT {
                    return Err(refusal());
                }
                d.controller = attached::OPPONENT;
                Ok(())
            }
            _ => Err(refusal()),
        }
    }
    let mut d = D {
        types: 0,
        colours: 0,
        controller: attached::ANY,
        ids: Vec::new(),
    };
    walk(f, table, &mut d)?;
    let mut words = Vec::with_capacity(3 + d.ids.len());
    words.push(attached::MARK | d.types);
    words.push(attached::MARK | (u16::from(d.colours) << 8));
    words.push(attached::MARK | u16::from(d.controller) | ((d.ids.len() as u16) << 8));
    for id in d.ids {
        words.push(attached::MARK | id);
    }
    Ok(sx.set(words) as i16)
}

/// The attachment state of the candidate itself as an [`atom::WORN`] literal (CR 301.5, 303.4,
/// 700.9), or as a [`atom::HAS_ATTACHED`] literal whose descriptor word run names the attached
/// permanent's filter (CR 301.5, 303.4).
pub(super) fn worn(
    f: &Filter,
    neg: bool,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    if let Filter::HasAttached(inner) = f {
        let value = attached_descriptor(inner, table, sx)?;
        return Ok(Lit::Atom(atom::HAS_ATTACHED, op, value));
    }
    let mask = match f {
        Filter::Modified => atom::worn::MODIFIED,
        Filter::Equipped => atom::worn::EQUIPPED,
        Filter::Enchanted => atom::worn::ENCHANTED,
        _ => return Err("compile:filter literal".into()),
    };
    Ok(Lit::Atom(atom::WORN, op, i16::from(mask)))
}

/// Whether the wrong engine `name` is on: the host a routine reads is the
/// object itself, not the one it is attached to (a scenario mutant, CR 303.4,
/// 608.2h). The host read is the filter's relation, so its mutants live here.
pub(crate) fn reads_the_object_itself(name: &'static str) -> bool {
    crate::toggle::on(name)
}

/// Compiles `AttachedToMatching(f)` (`neg`: the complement, "not attached to
/// such a permanent").
pub(super) fn attached_to_matching(f: &Filter, neg: bool) -> Result<Lit, Refusal> {
    let mut m = mask(f)?;
    // "A permanent": any host that is one, whoever controls it.
    if m == 0 {
        m = atom::host::CONTROL;
    }
    // The attached-to filter mutant of `statics` breaks this read the same way.
    let neg = neg ^ crate::toggle::on("attached-to-filter-inverted");
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    // Wrong, on purpose, for the scenario mutants: no host test at all, or
    // the attacking bit dropped.
    if crate::toggle::on("host-filter-ignored") {
        return Ok(Lit::Atom(atom::ATTACHED_ANY, op, 1));
    }
    if crate::toggle::on("host-attacking-ignored") {
        m &= !atom::host::ATTACKING;
    }
    Ok(Lit::Atom(atom::HOST, op, i16::from(m)))
}
