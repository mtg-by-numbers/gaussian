//! The filter of a target that is a player of some quality (CR 115.1, 601.2c): "another target
//! player", "target player who controls more creatures than they do"; and the same asked of the
//! player a creature would attack, or whose creatures it would block ([`combat`]).
//!
//! | IR | Filter |
//! |---|---|
//! | `Not(SameObject(Target(k)))` | `TARGET_REF NE k`, as for an object |
//! | `Player(quality)` | one `SEAT_QUALITY` atom; a count's own filter stands beside it |
//!
//! Two counts in one filter refuse: it holds one.

use gx_ir::filter::{Filter, ObjRef, PlayerRef};
use gx_ir::flow::Measure;
use gx_ir::players::{Quality, Than};
use gx_ir::value::Cmp;
use gx_prog::filter::{self as pf, Atom, atom, atom::seat_quality as q, cmp};

use crate::filter::{Site, Subtypes, cmp_code, compile_with, fills};
use crate::layout::Refusal;

/// Compiles the filter `f` of a target that is a player.
pub(super) fn filter(f: &Filter, site: Site, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    let parts = match f {
        Filter::AllOf(v) => v.as_slice(),
        one => std::slice::from_ref(one),
    };
    let refuse = || Refusal::from("compile:player target filter");
    let mut out = pf::Filter::ANY;
    let mut atoms = Vec::new();
    for p in parts {
        let mut add = |kind, cmp, value| {
            atoms.push(Atom {
                kind,
                cmp,
                value,
                clauses: 0xff,
            })
        };
        match p {
            Filter::Not(x) => match **x {
                Filter::SameObject(ObjRef::Target(k)) if usize::from(k) < pf::MAX_TARGET_REFS => {
                    add(atom::TARGET_REF, cmp::NE, i16::from(k))
                }
                _ => return Err(refuse()),
            },
            Filter::Player(x) => {
                if let Some(f) = x.counts() {
                    if !out.is_any() {
                        return Err(refuse());
                    }
                    out = compile_with(f, site, st, fills::TARGET)?;
                }
                // The link names the kept count of a combat check alone.
                if matches!(**x, Quality::AttackedInTheirTurn(_)) && !matches!(site, Site::Combat) {
                    return Err("engine:target player by an earlier turn".into());
                }
                let (cmp, value) = asked(x)?;
                add(atom::SEAT_QUALITY, cmp, value)
            }
            _ => return Err(refuse()),
        }
    }
    for a in atoms {
        *(out.atoms.get_mut(usize::from(out.atoms_n))).ok_or_else(refuse)? = a;
        out.atoms_n += 1;
    }
    Ok(out.with_reads())
}

/// Whether `f` asks what a player did in an earlier turn: only the checks of a permanent have a link to name it.
pub(crate) fn asks_kept(f: &pf::Filter) -> bool {
    (f.atoms.iter().take(usize::from(f.atoms_n)))
        .any(|a| a.kind == atom::SEAT_QUALITY && a.value & q::WHAT == q::KEPT)
}

/// The comparison and the value of the atom of `x`.
fn asked(x: &Quality) -> Result<(u8, i16), Refusal> {
    Ok(match x {
        Quality::Not(PlayerRef::OwnerOf(ObjRef::Source)) => (cmp::EQ, q::NOT_OWNER),
        Quality::Not(p) => (cmp::EQ, q::NOT | other(*p)?),
        Quality::Than(Than {
            by,
            cmp,
            other: p,
            lead,
            announced,
        }) => {
            let what = match by {
                Measure::Life => q::LIFE,
                Measure::Count(_) => q::COUNT,
                Measure::Speed => return Err("compile:player target speed".into()),
            };
            // Mutant (CR 508.1c): as many are more.
            let c = match cmp {
                Cmp::Gt if crate::toggle::on("quality-tie-is-more") => Cmp::Ge,
                Cmp::Lt if crate::toggle::on("quality-tie-is-more") => Cmp::Le,
                c => *c,
            };
            let once = if *announced { q::ANNOUNCED } else { 0 };
            (cmp_code(c), what | other(*p)? | once | q::with_lead(*lead))
        }
        Quality::AtLeast(Measure::Count(_), n) => {
            let n = i8::try_from(*n).map_err(|_| Refusal::from("compile:player target number"))?;
            (cmp::GE, q::HAS | q::with_lead(n))
        }
        // CR 205.3m: so many of them share a creature type.
        Quality::Alike(_, n) => {
            let n = i8::try_from(*n).map_err(|_| Refusal::from("compile:player target number"))?;
            (cmp::GE, q::HAS | q::ALIKE | q::with_lead(n))
        }
        Quality::MostLife => (cmp::EQ, q::MOST_LIFE),
        Quality::PossibleDefender => (cmp::EQ, q::POSSIBLE_DEFENDER),
        Quality::AtLeast(Measure::Life, _) => return Err("compile:player target life".into()),
        Quality::AtLeast(Measure::Speed, _) => return Err("compile:player target speed".into()),
        Quality::Active => (cmp::EQ, q::ACTIVE),
        Quality::Attacked => (cmp::EQ, q::ATTACKED),
        Quality::AttackedBySource => (cmp::EQ, q::ATTACKED_BY_SOURCE),
        // CR 508.6, 500.1: the players they attacked, as the program keeps them of each player's own last turn.
        Quality::AttackedInTheirTurn(PlayerRef::You) => {
            let id = gx_prog::spell::tally::OPPONENTS_ATTACKED;
            (cmp::EQ, q::KEPT | q::with_lead(id as i8))
        }
        Quality::AttackedInTheirTurn(_) => {
            return Err("compile:player target of another player".into());
        }
        Quality::LostLife => (cmp::EQ, q::LOST_LIFE),
        Quality::DamagedBySource(false) => (cmp::EQ, q::DAMAGED),
        Quality::DamagedBySource(true) => (cmp::EQ, q::COMBAT_DAMAGED),
        Quality::Poisoned => (cmp::EQ, q::POISONED),
        Quality::Monarch => (cmp::EQ, q::MONARCH),
    })
}

/// What a combat check asks of the defending or attacking player (CR 508.1c, 509.1b): only what the
/// game holds for every program, or keeps for one with such a filter.
pub(crate) fn combat(f: &Filter, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    use Quality::{
        Alike, AtLeast, AttackedBySource, AttackedInTheirTurn, Monarch, MostLife, Not, Poisoned,
        Than,
    };
    match f {
        Filter::Player(x)
            if matches!(
                **x,
                Not(PlayerRef::You)
                    | Than(..)
                    | AtLeast(..)
                    | Alike(..)
                    | MostLife
                    | AttackedBySource
                    | AttackedInTheirTurn(_)
                    | Monarch
                    | Poisoned
            ) =>
        {
            filter(f, Site::Combat, st)
        }
        _ => Err("engine:attack where player".into()),
    }
}

/// The other player of a quality: the controller, or the one the event names (CR 603.2).
fn other(p: PlayerRef) -> Result<i16, Refusal> {
    match p {
        PlayerRef::You => Ok(0),
        PlayerRef::EventSubject => Ok(q::EVENT),
        _ => Err("compile:player target of another player".into()),
    }
}
