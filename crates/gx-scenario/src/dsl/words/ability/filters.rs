//! `gx-scenario::dsl::words::ability::filters`: the target-kind, `where` and
//! quoted-filter words of the ability words (CR 115.1c, 115.4, 400.1, 404.1).
//! Parsing is tooling: it allocates.

use super::FilterWords;
use crate::dsl::def::{Read, SUPERTYPES, TYPES, TargetKind, Where};
use crate::dsl::{Cur, Problem, err};
use gx_prog::filter::cmp;

/// A target word: `player`, `creature`, `permanent`, `any` (a player, or a
/// creature, planeswalker or battle, CR 115.4), `player-or-planeswalker` or
/// `graveyard-card` (a card in its owner's graveyard, CR 400.1, 404.1).
pub(in crate::dsl) fn target_kind(line: u32, w: &str) -> Result<TargetKind, Problem> {
    Ok(match w {
        "player" => TargetKind::Player,
        "opponent" => TargetKind::Opponent,
        "creature" => TargetKind::Creature,
        "permanent" => TargetKind::Permanent,
        "any" => TargetKind::Any,
        "player-or-planeswalker" => TargetKind::PlayerOrPlaneswalker,
        "graveyard-card" => TargetKind::GraveyardCard,
        "spell" => TargetKind::Spell,
        "spell-or-permanent" => TargetKind::SpellOrPermanent,
        t => {
            return err(
                line,
                format!(
                    "target {t:?}: player, opponent, creature, permanent, any, player-or-planeswalker, graveyard-card, spell or spell-or-permanent"
                ),
            );
        }
    })
}

/// One `where` word, from `c` (`subtype`, `not-subtype` and `with` take the
/// next word as their argument).
pub(in crate::dsl) fn where_word(c: &mut Cur<'_>) -> Result<Where, Problem> {
    let line = c.line;
    let w = c.word("a where word")?;
    where_of(line, w, |what| c.word(what).map(str::to_string))
}

fn where_of(
    line: u32,
    w: &str,
    mut next: impl FnMut(&str) -> Result<String, Problem>,
) -> Result<Where, Problem> {
    let at = w
        .strip_prefix("power<=")
        .and_then(|n| n.parse().ok())
        .map(Where::PowerAtMost)
        .or_else(|| {
            w.strip_prefix("power>=")
                .and_then(|n| n.parse().ok())
                .map(Where::PowerAtLeast)
        })
        .or_else(|| {
            w.strip_prefix("another-target-")
                .and_then(|n| n.parse().ok())
                .map(Where::AnotherTarget)
        });
    Ok(match (w, at) {
        ("you-control", _) => Where::YouControl,
        ("opponent-controls", _) => Where::OpponentControls,
        ("you-own", _) => Where::YouOwn,
        ("another", _) => Where::Another,
        ("attached", _) => Where::Attached,
        ("not-attached", _) => Where::NotAttached,
        ("commander", _) => Where::Commander,
        ("has-cycling", _) => Where::HasCycling,
        ("has-reinforce", _) => Where::HasReinforce,
        ("protector-controls", _) => Where::ProtectorControls,
        ("defending-controls", _) => Where::DefendingControls,
        ("chosen-type", _) => Where::ChosenType,
        ("chosen-colour", _) => Where::ChosenColour,
        ("not-source-card", _) => Where::NotSourceCard,
        ("source-card", _) => Where::SourceCard,
        ("meld-partner", _) => Where::MeldPartner,
        ("same-name", _) => Where::SameName,
        ("attacking-you", _) => Where::AttackingYou,
        ("attacked-you", _) => Where::AttackedYou,
        ("activated-this-turn", _) => Where::ActivatedThisTurn,
        ("attacking", _) => Where::Attacking,
        ("blocking", _) => Where::Blocking,
        // CR 110.5, 701.27h: status literals (a quoted filter reads `tapped` earlier).
        ("tapped", _) => Where::Tapped,
        ("untapped", _) => Where::Untapped,
        ("transformed", _) => Where::Transformed,
        ("with-plus-one", _) => Where::WithPlusOne,
        ("power<=x", _) => Where::PowerAtMostX,
        ("power<=lands", _) => Where::PowerRead(cmp::LE, Read::Lands),
        ("power<=source", _) => Where::PowerRead(cmp::LE, Read::SourcePower),
        ("power<=r1", _) => Where::PowerRead(cmp::LE, Read::Reg(1)),
        ("power>source", _) => Where::PowerRead(cmp::GT, Read::SourcePower),
        ("mv=x", _) => Where::ManaValueIsX,
        ("subtype", _) => Where::Subtype(next("a subtype name")?),
        ("not-subtype", _) => Where::NotSubtype(next("a subtype name")?),
        ("with", _) => {
            let k = next("a keyword name")?;
            let Some(bit) = super::super::face::keyword(&k) else {
                return err(line, format!("where with {k:?}: unknown keyword"));
            };
            Where::HasKeyword(bit)
        }
        (_, Some(x)) => x,
        _ => return err(line, format!("where {w:?}")),
    })
}

/// A quoted filter: card type words and `where` words, split on spaces.
pub(in crate::dsl) fn filter_words(line: u32, s: &str) -> Result<FilterWords, Problem> {
    let mut f = FilterWords::default();
    let mut it = s.split_whitespace();
    while let Some(w) = it.next() {
        if let Some(i) = TYPES.iter().position(|t| *t == w) {
            f.types |= 1 << i;
            continue;
        }
        if let Some(i) = SUPERTYPES.iter().position(|s| *s == w) {
            f.supertypes |= 1 << i;
            continue;
        }
        if let Some(i) = ["W", "U", "B", "R", "G"].iter().position(|k| *k == w) {
            f.colour |= 1 << i;
            continue;
        }
        match w {
            "in-library" => f.zone = 1,
            "in-hand" => f.zone = 2,
            "in-graveyard" => f.zone = 8,
            "in-exile" => f.zone = 32,
            "in-stack" => f.zone = 16,
            "in-any-zone" => f.zone = u8::MAX,
            "tapped" => f.tapped = Some(true),
            "untapped" => f.tapped = Some(false),
            "event-group" => f.event_group = true,
            _ => {
                let x = where_of(line, w, |_| {
                    it.next().map(str::to_string).ok_or_else(|| Problem {
                        line,
                        msg: format!("filter {s:?}: {w} needs a name"),
                    })
                })?;
                f.wheres.push(x);
                continue;
            }
        }
    }
    Ok(f)
}
