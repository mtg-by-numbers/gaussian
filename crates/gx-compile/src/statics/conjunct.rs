//! `gx-compile::statics::conjunct`: folds one conjunct of a static's set filter
//! into the walk's five scope tests (CR 611.3a), or names the filter atom the
//! walk cannot test (`engine:static filter <atom>`).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Rel, Scope};
use crate::filter::{Refusal, type_bit};
use gx_ir::filter::{Filter, ObjRef, Relation, Zone};

/// The refusal of the damage-history filter in a static's scope (CR 510.2).
pub(super) const HISTORY_IN_STATIC: &str = "engine:history filter in a static";

pub(super) fn atom(why: &str) -> Refusal {
    format!("engine:static filter {why}")
}

pub(super) const EMPTY_ANY_OF: &str = "empty any of";
pub(super) const CONTRADICTORY: &str = "contradictory controllers";

/// Folds "you control" or "an opponent controls" into `s` (CR 109.4).
fn controller(r: Relation, s: &mut Scope) -> Result<(), Refusal> {
    let want = [Rel::Opponent, Rel::You][usize::from(r == Relation::You)];
    if s.ctl != Rel::Any && s.ctl != want {
        return Err(atom(CONTRADICTORY));
    }
    s.ctl = want;
    Ok(())
}

/// Folds one conjunct of a set's filter into `s`, or names the atom the
/// walk cannot test.
pub(super) fn conjunct(f: &Filter, s: &mut Scope) -> Result<(), Refusal> {
    let types = |v: &[Filter]| {
        v.iter().try_fold(0u16, |m, x| match x {
            Filter::Type(t) => Some(m | 1 << type_bit(*t)),
            _ => None,
        })
    };
    match f {
        Filter::Any | Filter::Permanent | Filter::Zone(Zone::Battlefield) => {}
        Filter::AllOf(v) => v.iter().try_for_each(|x| conjunct(x, s))?,
        Filter::Type(t) if s.types_any == 0 || s.types_any == 1 << type_bit(*t) => {
            s.types_any = 1 << type_bit(*t);
        }
        Filter::Type(_) => return Err(atom("two types")),
        Filter::AnyOf(v) if v.is_empty() => return Err(atom(EMPTY_ANY_OF)),
        Filter::AnyOf(v) => match types(v) {
            Some(m) if s.types_any == 0 => s.types_any = m,
            Some(_) => return Err(atom("two types")),
            None => return Err(atom("any of")),
        },
        Filter::Controller(r @ (Relation::You | Relation::Opponent)) => controller(*r, s)?,
        Filter::Controller(_) => return Err("engine:target player static".into()),
        Filter::Not(b) if **b == Filter::SameObject(ObjRef::Source) => s.other = true,
        Filter::Not(_) => return Err(atom("not")),
        // The program filter reads the source's choice (CR 607.2).
        Filter::ChosenType
        | Filter::ChosenColour
        | Filter::ChosenName
        | Filter::ChosenQuality(_) => {
            return Err(atom("chosen"));
        }
        Filter::AttackingPlayer(_) | Filter::AttackingPlayerOrWalker(_) => {
            return Err("engine:attacking player not built".into());
        }
        // CR 122.1, 611.3a: a count of counters is no walk test; the program
        // scope counts them (`program_scope`, FILT-14).
        Filter::Counters { .. } => return Err(atom("counters")),
        // CR 510.2 (M1S-7): the damage record is read where an ability runs, with
        // the source's seat mask; a static's affected set is read with none.
        Filter::DealtDamageToControllerBySource
        | Filter::WasDealtDamageBy(_)
        | Filter::DealtDamageTo(_)
        | Filter::DealtDamageToPlayer { .. } => return Err(HISTORY_IN_STATIC.into()),
        Filter::Crewed(..) | Filter::CrewedBy(..) => return Err(atom("crewed or saddled")),
        // CR 122.6: the program scope reads the turn's mark (`program_scope`).
        Filter::CountersPut { .. } => return Err(atom("counters put")),
        // CR 702.95b: the program scope reads the pair (`program_scope`).
        Filter::Paired { .. } => return Err(atom("paired")),
        // CR 508.1: the program scope reads the mark of the last turns (`program_scope`).
        Filter::AttackedLastTurn { .. } | Filter::ThisTurn(_) => return Err(atom("turn fact")),
        Filter::AttackedControllerThisCombat => {
            return Err("engine:attacked controller this combat not built".into());
        }
        // CR 607.2a: the walk reads no link rows.
        Filter::ExiledWith { .. } | Filter::CreatedWith => return Err(atom("exiled with")),
        // CR 712.6: the walk tests no status atom; refused by name.
        Filter::Transformed => return Err(atom("transformed")),
        // CR 708.2: face-down status is tested by the program scope (`program_scope`).
        Filter::FaceDown => return Err(atom("face down")),
        // CR 509.1h, 506.7: unblocked and had-to-attack read combat rows, not a static walk.
        Filter::Unblocked
        | Filter::Blocked
        | Filter::HadToAttack
        | Filter::Goaded
        | Filter::Alone => {
            return Err(atom("a combat row"));
        }
        Filter::EnteredThisTurn
        | Filter::WasDealtDamageThisTurn
        | Filter::AttackedThisTurn
        | Filter::DealtDamageThisTurn
        | Filter::ActivatedThisTurn
        | Filter::ArrivedThisTurn(_) => return Err(atom("turn history")),
        // CR 701.37b: a designation is tested by the program scope (`program_scope`).
        Filter::Designated(_) => return Err(atom("designation")),
        Filter::PowerVsToughness(_) | Filter::TotalSize(..) | Filter::BaseSize(..) => {
            return Err(atom("compare"));
        }
        // CR 301.5, 303.4: permanents attached to an object are tested by the
        // program scope (`program_scope`).
        Filter::AttachedTo(_) | Filter::AttachedToMatching(_) => return Err(atom("attached to")),
        // CR 509.1h, 509.2: creatures blocked by an object are tested by the
        // program scope (`program_scope`).
        Filter::BlockedBy(_) => return Err(atom("blocked by")),
        Filter::BlockingObject(_) => return Err(atom("blocking an object")),
        // CR 700.9: a static's scope does not read the attachment chain yet.
        Filter::Modified
        | Filter::Equipped
        | Filter::Enchanted
        | Filter::HasAttached(_)
        | Filter::IsAttached => {
            return Err(atom("attachment state"));
        }
        // CR 702.51a: a face fact the scope walk does not read.
        Filter::HasFamily(_) => return Err(atom("keyword family")),
        // CR 601.2a: the zone a spell is cast from is read only as a cost is set.
        Filter::CastFrom(_) => return Err(atom("cast from")),
        // CR 702.51c: convoking creatures are read from the source's link rows, not a static walk.
        Filter::ConvokedSource => return Err(atom("convoked")),
        other => return Err(atom(plain_refusal(other))),
    }
    Ok(())
}

/// The refusal label of a filter atom the five-field static walk never reads.
fn plain_refusal(f: &Filter) -> &'static str {
    match f {
        Filter::Subtype(_) => "subtype",
        // CR 120.2a: the program scope reads the mark of the damage it dealt (`program_scope`).
        Filter::HasDealtDamage { .. } => "has dealt damage",
        Filter::Stickered(_) => "has a sticker",
        Filter::Supertype(_) => "supertype",
        Filter::Colour(_) | Filter::Colourless | Filter::Multicoloured => "colour",
        Filter::Owner(_) => "owner",
        Filter::Zone(_) => "zone",
        Filter::SameObject(_) | Filter::WordPlace(_) => "same object",
        Filter::Compare(..) | Filter::Parity(..) => "compare",
        Filter::Tapped => "tapped",
        Filter::Attacking => "attacking",
        Filter::Blocking => "blocking",
        Filter::Token => "token",
        Filter::Card => "card",
        Filter::Keyword(_) => "keyword",
        Filter::Spell => "spell",
        // CR 113.7: a static's scope holds permanents and spells, no ability.
        Filter::StackAbility(_) | Filter::AbilityOf(_) => "ability on the stack",
        Filter::Commander => "commander",
        Filter::Named(_) | Filter::Nameless => "name",
        Filter::SharesNameWith(_) => "shares name",
        Filter::SharesWith(..) | Filter::Alike { .. } => "shares",
        Filter::SharesColourAmong(_) => "common colour",
        Filter::SharesWithSet(..) | Filter::SharesWithOther(..) => "shares with a set",
        Filter::HasTargetMatching(_)
        | Filter::HasTargetPlayer(_)
        | Filter::SingleTarget
        | Filter::OneSameTarget => "spell targets",
        _ => "other",
    }
}
