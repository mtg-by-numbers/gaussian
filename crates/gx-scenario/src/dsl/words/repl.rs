//! `gx-scenario::dsl::words::repl`: `replacement ...`: a card's replacement
//! or prevention definition, served as `Program::repl_defs` so a scenario
//! uses a real card's definition rather than a stub (07 "Data"; CR 614.1,
//! 615.1).
//!
//! A word is either a named definition ([`NAMES`]: the two the M1 cards
//! carry) or the general form `replacement KIND ROUTINE ARG affected=WORD
//! [combat]`, whose fields fill one [`ReplDef`] the way the stub table fills
//! its own. A zone-move replacement needs its zone-move classes, which the
//! general form does not name: use a replacement stub for one.
//!
//! `replacement-routine KIND ROUTINE ARG affected=WORD [combat]` is the same
//! general form for the replacement a castable def's own resolution creates
//! (D-M1S-3): it fills [`ReplWords::routine`], which the program serves by the
//! creating routine id (`Program::repl_routine`).

use super::Word;
use crate::dsl::{Cur, Def, Problem, err};
use gx_state::event::EventKind;
use gx_state::zone::ZoneClass;
use gx_view::repl_index::{ReplDef, class, filter, flags, program, qual, routine};

/// The replacement routines the general form names, by word.
const ROUTINES: &[(&str, u8)] = &[
    ("drop", routine::DROP),
    ("prevent", routine::PREVENT),
    ("multiply", routine::MULTIPLY),
    ("add", routine::ADD),
    ("redirect", routine::REDIRECT),
    ("repeat", routine::REPEAT),
    ("gain-instead", routine::GAIN_INSTEAD),
    // Form 15 with a sub-code argument: 1 damage to the source, 2 to the controller (CR 614.9).
    ("to-other", routine::UMBRA_ARMOR),
];

/// The event kinds the general form names, by word: every kind a replacement
/// can name but `ZoneMove`, which needs its zone-move classes.
const KINDS: &[(&str, EventKind)] = &[
    ("damage", EventKind::DamageDealt),
    ("draw", EventKind::Draw),
    ("gain-life", EventKind::GainLife),
    ("lose-life", EventKind::LoseLife),
    ("add-counters", EventKind::AddCounters),
    ("clear-damage", EventKind::ClearDamage),
    ("step-begin", EventKind::StepBegin),
    ("turn-begin", EventKind::TurnBegin),
    ("set-face", EventKind::SetFace),
    ("seat-leaves", EventKind::SeatLeaves),
    ("copy-stack", EventKind::CopyStack),
];

/// The affected and source relations the general form names, by word.
const FILTERS: &[(&str, u16)] = &[
    ("any", filter::ANY),
    ("source", filter::SELF),
    ("controller", filter::YOU),
    ("opponent", filter::OPPONENT),
    ("enchanted-player", program::PLAYER_ENCHANTED),
];

/// One named definition: its word and the [`ReplDef`] it stands for.
pub struct Name {
    /// The word after `replacement`.
    pub name: &'static str,
    /// The definition it adds.
    pub def: ReplDef,
}

/// "If a permanent would enter, put it into zone `to` instead" (an exec zone code).
const fn entering(name: &'static str, to: u16) -> Name {
    Name {
        name,
        def: ReplDef {
            kind: EventKind::ZoneMove,
            zq: 1 << ZoneClass::Enter as u16,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REDIRECT, to),
            affected: filter::ANY,
            source: filter::ANY,
        },
    }
}

/// The named definitions: the M1 cards' own replacements (07 "Data").
pub const NAMES: &[Name] = &[
    // "Prevent all combat damage that would be dealt to this permanent"
    // (CR 615.1, 510.2): a prevention of the whole amount, affected source,
    // combat damage only.
    Name {
        name: "prevent-combat-damage-to-self",
        def: ReplDef {
            kind: EventKind::DamageDealt,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        },
    },
    // "If noncombat damage would be dealt to you, prevent that damage. You gain that much
    // life" (CR 615.1, 615.5).
    Name {
        name: "prevent-noncombat-damage-to-you-for-life",
        def: ReplDef {
            kind: EventKind::DamageDealt,
            zq: 0,
            qualifier: qual::NONCOMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL_GAIN_LIFE),
            affected: filter::YOU,
            source: filter::ANY,
        },
    },
    // "If you would gain life, you gain that much plus 1 instead"
    // (CR 614.1a): a modified event, affected the controller.
    Name {
        name: "gain-life-plus-one",
        def: ReplDef {
            kind: EventKind::GainLife,
            zq: 0,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ADD, 1),
            affected: filter::YOU,
            source: filter::ANY,
        },
    },
    // M1P-8b: "If this would be put into a graveyard from anywhere, reveal it
    // and shuffle it into its owner's library instead" (CR 614.1a, 113.6,
    // 401.3, 701.20a): every move to a graveyard, from any zone.
    Name {
        name: "reveal-and-shuffle-self-instead",
        def: ReplDef {
            kind: EventKind::ZoneMove,
            zq: 1 << ZoneClass::Die as u16 | 1 << ZoneClass::ToGraveyard as u16,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ZONE_REPL, 1),
            affected: filter::SELF_ANYWHERE,
            source: filter::ANY,
        },
    },
    // "An instant or sorcery card, not a token, that would be put into a
    // graveyard from anywhere is exiled instead" (CR 614.1a).
    Name {
        name: "spell-cards-to-exile-instead",
        def: ReplDef {
            kind: EventKind::ZoneMove,
            zq: 1 << ZoneClass::Die as u16 | 1 << ZoneClass::ToGraveyard as u16,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REDIRECT, 5),
            affected: filter::SPELL_CARD,
            source: filter::ANY,
        },
    },
    // "If this would be destroyed, regenerate it" (CR 701.19b, 614.8): a
    // static ability that regenerates replaces each destruction of its
    // permanent, never used up the way a shield is.
    Name {
        name: "regenerate-self",
        def: ReplDef {
            kind: EventKind::ZoneMove,
            zq: 1 << ZoneClass::Die as u16,
            qualifier: qual::DESTROYED,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REGENERATE, 0),
            affected: filter::SELF,
            source: filter::ANY,
        },
    },
    // "Creatures your opponents control enter tapped" (CR 614.1c, 614.12).
    Name {
        name: "opponents-creatures-enter-tapped",
        def: ReplDef {
            kind: EventKind::ZoneMove,
            zq: 1 << ZoneClass::Enter as u16,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ZONE_REPL, 2),
            affected: filter::ENTERING_OPPONENT_CREATURE,
            source: filter::ANY,
        },
    },
    // "If a permanent would enter, exile it instead" (CR 614.1a, 614.6), or it is put into its
    // owner's graveyard or hand.
    entering("entering-is-exiled-instead", 5),
    entering("entering-goes-to-the-graveyard-instead", 3),
    entering("entering-goes-to-the-hand-instead", 1),
    // Umbra armor (CR 702.89a, 614.1a): if enchanted permanent would be
    // destroyed, instead remove all damage from it and destroy this Aura.
    Name {
        name: "umbra-armor",
        def: ReplDef {
            kind: EventKind::ZoneMove,
            zq: 1 << ZoneClass::Die as u16,
            qualifier: qual::DESTROYED,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::UMBRA_ARMOR, 0),
            affected: filter::HOST,
            source: filter::ANY,
        },
    },
];

/// One `replacement-routine` entry attached to its owning routine (the spell,
/// or the preceding `activated` or `triggered` ability; CR 614.1, 615.1,
/// 602.2, 603.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutineRepl {
    /// Which routine of the def serves this definition.
    pub owner: super::ability::Owner,
    /// The created replacement definition.
    pub def: ReplDef,
    /// `excludes SUBTYPE`: the subtype damage sources must lack (CR 615.2).
    pub excludes: Option<String>,
}

/// A def's replacement definitions, in printed order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ReplWords {
    /// `replacement ...`: one definition per word (CR 614.1, 615.1).
    pub defs: Vec<ReplDef>,
    /// `replacement-routine ...`: created replacements per owning routine
    /// (D-M1S-3), served by `Program::repl_routine` by the creating routine id.
    pub routines: Vec<RoutineRepl>,
    /// `replacement dies-exile-instead "TOKEN"`: the def each rider's token has,
    /// in rider order (`Program::repl_token`; CR 614.1a, 111.1).
    pub riders: Vec<String>,
}

/// `replacement NAME` or `replacement KIND ROUTINE ARG affected=WORD [combat]`.
fn replacement(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let first = c.word("a replacement name or kind")?;
    if let Some(n) = NAMES.iter().find(|n| n.name == first) {
        d.repl.defs.push(n.def);
        return Ok(());
    }
    if first == "dies-exile-instead" || first == "dies-exile-instead-reflexive" {
        // "If a nontoken creature an opponent controls would die, instead
        // exile it and create a token" (CR 614.1a, 614.6, 111.1); the
        // `-reflexive` word is "exile it instead. When you do, create a token",
        // a reflexive trigger of the source (CR 603.12, 603.7a, 603.7f).
        let token = c.string("the token's def name")?;
        let Ok(rider) = u16::try_from(d.repl.riders.len()) else {
            return err(line, "too many riders");
        };
        d.repl.riders.push(token);
        d.repl.defs.push(ReplDef {
            kind: EventKind::ZoneMove,
            zq: 1 << ZoneClass::Die as u16,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(
                routine::EXILE_RIDER,
                rider
                    | if first == "dies-exile-instead" {
                        0
                    } else {
                        gx_view::repl_index::reflex::REFLEX
                    },
            ),
            affected: filter::OPPONENT_NONTOKEN_CREATURE,
            source: filter::ANY,
        });
        return Ok(());
    }
    d.repl.defs.push(general(c, line, first)?);
    Ok(())
}

/// `replacement-routine KIND ROUTINE ARG affected=WORD [combat]`: the one
/// replacement the def's resolution creates (D-M1S-3; CR 614.1, 615.1), in the
/// general form's tables and rules. A created prevention is a body shield row
/// (07 "Body shield rows"): its use is the shield routine, which prevents up
/// to the row's `remaining` and stages `ShieldUse` (CR 615.7), not the static
/// `PREVENT` rewrite the general form serves.
fn created(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let owner = d.last;
    if d.repl.routines.iter().filter(|r| r.owner == owner).count() >= 0x80 {
        return err(line, "too many created replacements on one routine");
    }
    let first = c.word("a replacement kind")?;
    if let Some(def) = whole(first) {
        d.repl.routines.push(RoutineRepl {
            owner,
            def,
            excludes: None,
        });
        return Ok(());
    }
    let mut def = general(c, line, first)?;
    let mut excludes = None;
    if c.peek_word() == Some("excludes") {
        c.i += 1;
        if def.flags & flags::PREVENTION == 0 {
            return err(
                line,
                format!("replacement-routine {first:?} excludes (prevention only)"),
            );
        }
        excludes = Some(c.word("a subtype")?.to_owned());
    }
    if c.peek_word() == Some("from-recorded") {
        // "Damage target creature would deal" (CR 615.1, 611.2c): the source
        // clause is the object the `SHIELD` op recorded, `filter::SELF`.
        c.i += 1;
        if def.flags & flags::PREVENTION == 0 || excludes.is_some() {
            return err(
                line,
                format!("replacement-routine {first:?} from-recorded (prevention only)"),
            );
        }
        def.source = filter::SELF;
    }
    if def.flags & flags::PREVENTION != 0 {
        def.routine = routine::code(routine::SHIELD, 0);
    }
    if c.peek_word() == Some("gains-prevented") {
        // "Prevent that damage. You gain life equal to the damage prevented":
        // the rider runs right after the prevention (CR 615.5).
        c.i += 1;
        if def.flags & flags::PREVENTION == 0 || excludes.is_some() {
            return err(
                line,
                format!("replacement-routine {first:?} gains-prevented (prevention, no excludes)"),
            );
        }
        def.routine = routine::code(routine::SHIELD_GAIN, 0);
    }
    d.repl.routines.push(RoutineRepl {
        owner,
        def,
        excludes,
    });
    Ok(())
}

/// A created replacement that its one word says in full.
fn whole(word: &str) -> Option<ReplDef> {
    let (to, qualifier, class, routine, affected) = match word {
        // "If it would die this turn, exile it instead" (CR 614.1a, 614.6):
        // the recipient's battlefield-to-graveyard move goes to exile
        // (`gx_compile::replace`'s `DieExileThisTurn` definition).
        "die-exile" => (
            ZoneClass::Die,
            qual::ANY,
            class::OTHER,
            routine::code(routine::REDIRECT, 5),
            filter::SELF,
        ),
        // "Cards can't be discarded" (CR 614.17b, 701.9a, 611.2a), as the test card "Stub Cant Discard" says it.
        "cant-discard" => (
            ZoneClass::ToGraveyard,
            qual::DISCARDED,
            class::CANT,
            routine::code(routine::DROP, 0),
            filter::ANY,
        ),
        _ => return None,
    };
    Some(ReplDef {
        kind: EventKind::ZoneMove,
        zq: 1 << to as u16,
        qualifier,
        class,
        flags: 0,
        routine,
        affected,
        source: filter::ANY,
    })
}

/// The general form after its first word.
fn general(c: &mut Cur<'_>, line: u32, first: &str) -> Result<ReplDef, Problem> {
    let Some(&(_, kind)) = KINDS.iter().find(|(w, _)| *w == first) else {
        return err(line, format!("unknown replacement {first:?}"));
    };
    let form = c.word("a routine (prevent, add, ...)")?;
    let Some(&(_, form)) = ROUTINES.iter().find(|(w, _)| *w == form) else {
        return err(line, format!("replacement {first:?} routine {form:?}"));
    };
    let arg = c.word("an amount or all")?;
    let arg = if arg == "all" {
        routine::ALL
    } else {
        let n: u16 = match arg.parse() {
            Ok(n) if n <= routine::ALL => n,
            _ => {
                return err(
                    line,
                    format!("replacement amount {arg:?} (0 to 4095, or all)"),
                );
            }
        };
        n
    };
    let affected = c.word("affected=source|controller|opponent|any|enchanted-player")?;
    let Some(relation) = affected.strip_prefix("affected=") else {
        return err(line, format!("replacement relation {affected:?}"));
    };
    let Some(&(_, affected)) = FILTERS.iter().find(|(w, _)| *w == relation) else {
        return err(line, format!("replacement relation {relation:?}"));
    };
    let qualifier = if c.peek_word() == Some("combat") {
        c.i += 1;
        if kind != EventKind::DamageDealt {
            return err(line, format!("replacement {first:?} combat (damage only)"));
        }
        qual::COMBAT
    } else {
        qual::ANY
    };
    let prevent = form == routine::PREVENT;
    Ok(ReplDef {
        kind,
        zq: 0,
        qualifier,
        class: class::OTHER,
        flags: if prevent { flags::PREVENTION } else { 0 },
        routine: routine::code(form, arg),
        affected,
        source: filter::ANY,
    })
}

/// The group's check after the whole `def` line: a spell's created replacement
/// comes from casting the card, so its def must carry `cost`; an ability's
/// follows its `activated` or `triggered` word.
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.repl
        .routines
        .iter()
        .any(|r| r.owner == super::ability::Owner::Spell)
        && d.cost.is_none()
    {
        return err(line, "replacement-routine needs a castable def (cost)");
    }
    Ok(())
}

/// The words of the group and their help.
pub const WORDS: &[Word] = &[
    Word {
        name: "replacement",
        parse: replacement,
        help: "replacement prevent-combat-damage-to-self | prevent-noncombat-damage-to-you-for-life | gain-life-plus-one | regenerate-self | reveal-and-shuffle-self-instead | spell-cards-to-exile-instead | opponents-creatures-enter-tapped | entering-is-exiled-instead | entering-goes-to-the-graveyard-instead | entering-goes-to-the-hand-instead | dies-exile-instead \"TOKEN\" | KIND ROUTINE ARG affected=WORD [combat]",
    },
    Word {
        name: "replacement-routine",
        parse: created,
        help: "replacement-routine die-exile | KIND ROUTINE ARG affected=WORD [combat] [excludes SUBTYPE | from-recorded] [gains-prevented]: the replacement a castable def's resolution creates (one a def; the def needs cost)",
    },
];
