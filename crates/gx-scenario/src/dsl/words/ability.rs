//! `gx-scenario::dsl::words::ability`: the card-table words of activated
//! and triggered abilities: `activated`, `adds`, `triggered`, `as-sorcery`,
//! `filter`, and the ability halves of `cost`, `target` and `where` (CR
//! 602.1, 603.1, 115.1c, 115.1d). A `target` or `where` after an
//! `activated` or `triggered` word belongs to that ability; before any, to
//! the spell. A `filter "WORDS"` goes to the constant pool of the same
//! routine. Parsing is tooling: it allocates.

use super::Word;
mod counters;
mod once;
mod tapped;
use crate::dsl::def::{Read, SUPERTYPES, TYPES, TargetKind, Where};
use crate::dsl::{Cur, Def, Problem, err, is_mana};
use counters::counters_put_trigger;
use gx_prog::filter::cmp;
use tapped::tapped_for_mana_trigger;
mod cost_counters;
mod legs;
use legs::leg;

/// Which routine the last `activated` or `triggered` word opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Owner {
    /// The spell (no ability word yet).
    #[default]
    Spell,
    /// Activated ability `i`.
    Activated(usize),
    /// Triggered ability `i`.
    Triggered(usize),
}

/// The targets, `where` words and filters of one ability (CR 115.1c,
/// 115.1d).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Aim {
    pub targets: Vec<TargetKind>,
    /// `where` words, each for the target before it (index, word).
    pub wheres: Vec<(u8, Where)>,
    /// `filter "WORDS"`: filters for the routine's constant pool, in order.
    pub filters: Vec<FilterWords>,
}

/// One filter in words: card types (any listed type is required, all of
/// them) and `where` words (02 "Filter form").
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FilterWords {
    /// Card type bits (02-signature order), all required.
    pub types: u16,
    /// Supertype bits (02-signature order), all required.
    pub supertypes: u8,
    /// Colour bits `W U B R G` (02-signature order), all required.
    pub colour: u8,
    pub wheres: Vec<Where>,
    /// `in-library`, `in-hand`, `in-graveyard`, `in-stack`, `in-exile`: the zone
    /// literal (`zone_bit`); `in-any-zone` is `u8::MAX`; 0 is the routine's own (CR 109.2a).
    pub zone: u8,
    /// `tapped` (`Some(true)`) or `untapped` (`Some(false)`): the status literal (CR 110.5).
    pub tapped: Option<bool>,
    /// `event-group`: members of a resolving batch trigger's event group (CR 603.2c).
    pub event_group: bool,
    /// `activate-only-if-controls-either`: a second filter, an alternative arm.
    pub alt: Option<Box<FilterWords>>,
}

/// One cost part past mana and `{T}` (CR 118.3, 602.2b): `gx_prog::spell::Leg`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegWord {
    /// `cost sacrifice this` (CR 701.21a).
    SacrificeThis,
    /// `cost sacrifice N "FILTER"`: N permanents its controller controls.
    Sacrifice(u16, FilterWords),
    /// `cost sacrifice-another-as-x "FILTER"`: sacrifice exactly one
    /// permanent other than the source, and its power as it is sacrificed is
    /// the ability's X (CR 602.2b, 400.7j, 608.2h).
    SacrificeAnotherAsX(FilterWords),
    /// `cost sacrifice-as-x power|toughness|mana-value|another-toughness
    /// "FILTER"`: one permanent (the source too unless "another"), whose number
    /// is X: the recording leg kind (`gx_prog::spell::leg`, CR 400.7j).
    SacrificeAsX(u8, FilterWords),
    /// `cost record-paid LEG PROP`: X is that paid object's number (CR 400.7j).
    RecordPaid(u8, u8),
    /// `cost discard N ["FILTER"]` (CR 701.9a), or `discard-random` (701.9b).
    Discard(u16, FilterWords),
    DiscardRandom(u16, FilterWords),
    /// `cost tap N "FILTER"`: tap N untapped permanents its controller
    /// controls that pass the filter, the source too if it does (CR 602.2b).
    Tap(u16, FilterWords),
    /// `cost tap-power N "FILTER"`: tap any number of untapped creatures
    /// other than the source whose total power is at least N (CR 702.122a).
    TapPower(u16, FilterWords),
    /// `cost move-to-hand N "FILTER"`: return N permanents its controller
    /// controls that pass the filter to their owners' hands, the activator
    /// choosing (CR 118.3, 602.2b, 400.3).
    MoveToHand(u16, FilterWords),
    /// `cost move-to-exile N "FILTER"`: exile N such permanents (CR 118.3,
    /// 602.2b, 406.2).
    MoveToExile(u16, FilterWords),
    /// `cost exile-from-graveyard N "FILTER"`: exile N such cards of its
    /// controller's graveyard (CR 118.3, 602.2b, 406.2).
    ExileFromGraveyard(u16, FilterWords),
    /// `cost return-from-graveyard N "FILTER"`: return N cards of its
    /// controller's graveyard to their owner's hand (CR 118.3, 602.2b, 400.3).
    ReturnFromGraveyard(u16, FilterWords),
    /// `cost move-this-to-hand`: the source itself returns to its owner's hand
    /// as the cost (CR 118.3, 602.2b, 400.3), one object and no choice
    /// (`gx_prog::spell_legs::MOVE_SELF`).
    MoveThisToHand,
    /// `cost move-this-to-exile`: the source itself is exiled as the cost
    /// (CR 118.3, 602.2b, 406.2, `gx_prog::spell_legs::MOVE_SELF_EXILE`).
    MoveThisToExile,
    /// `cost untap-this`: `{Q}` untaps the source as the cost (CR 107.6, 602.2b, 302.6).
    UntapThis,
    /// `cost add-counter KIND N`: put N counters of KIND on the source as a
    /// cost (CR 118.3, 602.2b); KIND is a counter id name (`stun`, `page`,
    /// `+1/+1`, ...) and N is 1 to 255.
    AddCountersSelf(u8, u8),
    /// `cost remove-counter KIND N`: remove N counters of KIND from the source
    /// as a cost (CR 118.3, 602.2b, 122.6), unpayable while it has fewer.
    RemoveCountersSelf(u8, u8),
    /// `cost pay life N` (CR 119.4).
    Life(u16),
    /// `cost pay life identity`: life equal to the colours in the activator's
    /// commanders' colour identity (CR 903.4, 119.4); unpayable without a
    /// commander (CR 903.4f).
    LifeIdentity,
    /// `cost pay life half`: half the activator's life, rounded up (CR 119.4).
    LifeHalf,
    /// `loyalty-ability +N|0`: put `N` loyalty counters on the source (CR 606.2, 606.4).
    LoyaltyAdd(u16),
    /// `loyalty-ability -N`: remove `N` loyalty counters from the source (CR 606.2, 606.4, 606.6).
    LoyaltyRemove(u16),
    /// `once-each-turn`: activate only once each turn per permanent (CR 602.5b).
    OncePerTurn,
    /// `once-ever`: activate only once per object (CR 602.5b, 400.7).
    OnceEver,
    /// `activate-only-if-controls N "FILTER"`: activate only while its
    /// controller controls at least N permanents that pass the filter (CR
    /// 602.1b, 602.5); a restriction, never paid.
    RequiresControl(u16, FilterWords),
    /// `requires-same-name "FILTER" N` (CR 602.5b, 201.2): never paid.
    RequiresSameName(u16, FilterWords),
    /// `reduce-each "FILTER" N`: N generic less per permanent (CR 601.2f, 118.7).
    ReduceEach(u8, FilterWords),
    /// `reduce-if "FILTER" K N`: N generic less while one opponent has K such.
    ReduceIf(u8, u8, FilterWords),
}

/// One `triggered EVENT [batch] [this|another] [from "FILTER"] "ASM"` ability (CR 603.1): a
/// program row as the compiler writes one (`gx_prog::spell::Trigger`).
/// EVENT is `enters`, `dies`, `upkeep`, `end`, `gain-life` or `draw`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Triggered {
    /// The event word.
    pub on: String,
    /// `nth-each-turn N`: the Nth time this turn, `1` for the first (CR
    /// 603.2); `None` for a plain trigger.
    pub nth: Option<u8>,
    /// `triggered-counters-put KIND`: the counter kind (`plus-one` or
    /// `minus-one`) a counters-put trigger hears (CR 603.2, 122.1a).
    pub counter: Option<String>,
    /// `once-each-turn`: this ability triggers only once each turn (CR 603.2h).
    pub once: bool,
    /// `by you|opponent`: the player who must put the counters a counters-put
    /// trigger hears (CR 122.6, 122.6a); `None` for any player.
    pub by: Option<String>,
    /// `batch`: "one or more" batch trigger (CR 603.2c).
    pub batch: bool,
    /// The object relation: 0 any, 1 `this`, 2 `another` (`spell::this`).
    pub this: u8,
    /// Optional subject/source filter (`from "FILTER"`).
    pub filter: Option<FilterWords>,
    /// The effect, statements split by `;`.
    pub does: String,
    /// Its targets, `where` words and filters (CR 115.1d).
    pub aim: Aim,
}

/// The event words of `triggered`.
pub const TRIGGER_EVENTS: [&str; 7] = [
    "enters",
    "dies",
    "upkeep",
    "end",
    "gain-life",
    "draw",
    "cast",
];

/// One `activated COST "ASM" [adds MANA]...` ability (CR 602.1): its mana
/// cost, `{T}` (CR 107.5), its effect in `gx-prog::op` assembly and the
/// mana words its `ADD_MANA` ops read as constants `k0`, `k1`, ... in order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Activated {
    /// The mana part of the cost, `{T}` removed (`""` for none).
    pub cost: String,
    /// `{T}` is part of the cost.
    pub tap: bool,
    /// The effect, statements split by `;`.
    pub does: String,
    /// The constant pool: one mana word per `adds` (`{R}`, `{G}{G}`).
    pub adds: Vec<String>,
    /// Spending restriction class of `adds` (`gx_ir::mana::ManaMore::class`,
    /// 0 = unrestricted; CR 106.6).
    pub class: u8,
    /// Cost parts past mana and `{T}` (CR 602.2b): `cost ...` words.
    pub costs: Vec<LegWord>,
    /// `as-sorcery`: activate only as a sorcery (CR 602.5d).
    pub sorcery: bool,
    /// `as-instant`: activate only as an instant (CR 602.5e).
    pub instant: bool,
    /// `any-player`: any player may activate it (CR 602.2).
    pub any_player: bool,
    /// Its targets, `where` words and filters (CR 115.1c).
    pub aim: Aim,
}

/// An activation cost word: mana symbols and `{T}`, in any order.
fn activation_cost(line: u32, w: &str) -> Result<(String, bool), Problem> {
    let tap = w.contains("{T}");
    let rest = w.replace("{T}", "");
    if !rest.is_empty() && !is_mana(&rest) {
        return err(line, format!("bad activation cost {w:?}"));
    }
    Ok((rest, tap))
}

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
        t => {
            return err(
                line,
                format!(
                    "target {t:?}: player, opponent, creature, permanent, any, player-or-planeswalker, graveyard-card or spell"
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
        ("protector-controls", _) => Where::ProtectorControls,
        ("defending-controls", _) => Where::DefendingControls,
        ("chosen-type", _) => Where::ChosenType,
        ("chosen-colour", _) => Where::ChosenColour,
        ("not-source-card", _) => Where::NotSourceCard,
        ("source-card", _) => Where::SourceCard,
        ("attacking-you", _) => Where::AttackingYou,
        ("attacked-you", _) => Where::AttackedYou,
        ("attacking", _) => Where::Attacking,
        // CR 110.5, 701.27h: status literals (a quoted filter reads `tapped` earlier).
        ("tapped", _) => Where::Tapped,
        ("untapped", _) => Where::Untapped,
        ("transformed", _) => Where::Transformed,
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
            let Some(bit) = super::face::keyword(&k) else {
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

/// Objects one cost part may choose, and cost parts one ability may have:
/// the Activate frame counts both in a 4-bit field.
pub const MAX_COST: usize = 15;

/// The ability the last ability word opened, if any.
pub(super) fn aim(d: &mut Def) -> Option<&mut Aim> {
    match d.last {
        Owner::Spell => None,
        Owner::Activated(i) => d.activated.get_mut(i).map(|a| &mut a.aim),
        Owner::Triggered(i) => d.triggered.get_mut(i).map(|t| &mut t.aim),
    }
}

/// The rest of a `triggered EVENT [this|another] "ASM"` word.
fn triggered_word(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let w = c.word("a trigger event")?;
    // CR 603.2, 603.2h, 122.1a: a trigger on counters put on the source, with
    // the once-each-turn limit. The source is the subject (no `this` word).
    if w == "counters-put" {
        return counters_put_trigger(c, d);
    }
    // CR 106.12a: a trigger on a permanent being tapped for colourless mana.
    if w == "tapped-for-mana" {
        return tapped_for_mana_trigger(c, d);
    }
    // CR 603.2: "the Nth time this turn you draw a card / gain life", one for
    // "the first time each turn". The phrase names the event itself, so it
    // takes no `batch`, `this` or `from` word.
    let (on, nth) = if w == "nth-each-turn" {
        let n = u8::try_from(c.uint("a count")?)
            .ok()
            .filter(|&n| n >= 1)
            .ok_or_else(|| Problem {
                line,
                msg: "triggered nth-each-turn N: 1 to 255".into(),
            })?;
        let on = match c.word("draws or gains-life")? {
            "draws" => "draw",
            "gains-life" => "gain-life",
            w => {
                return err(
                    line,
                    format!("triggered nth-each-turn: draws or gains-life, not {w:?}"),
                );
            }
        };
        if c.word("you")? != "you" {
            return err(
                line,
                "triggered nth-each-turn: you (the ability's controller)",
            );
        }
        if matches!(c.peek_word(), Some("batch" | "this" | "another" | "from")) {
            return err(
                line,
                "triggered nth-each-turn: no batch, this or from word: a player event names its own seat",
            );
        }
        (on, Some(n))
    } else if TRIGGER_EVENTS.contains(&w) || super::is_ext_trigger(w) {
        (w, None)
    } else {
        return err(line, format!("triggered {w:?}: one of {TRIGGER_EVENTS:?}"));
    };
    let batch = if c.peek_word() == Some("batch") {
        c.i += 1;
        true
    } else {
        false
    };
    let this = match c.peek_word() {
        Some("this") => 1,
        Some("another") => 2,
        _ => 0,
    };
    c.i += usize::from(this > 0);
    let filter = if c.peek_word() == Some("from") {
        c.i += 1;
        Some(filter_words(line, &c.string("filter words")?)?)
    } else {
        None
    };
    // CR 603.2h: "this ability triggers only once each turn".
    let once = c.peek_word() == Some("once-each-turn");
    c.i += usize::from(once);
    let does = c.string("op assembly")?;
    d.triggered.push(Triggered {
        on: on.to_string(),
        nth,
        counter: None,
        once,
        by: None,
        batch,
        this,
        filter,
        does,
        aim: Aim::default(),
    });
    d.last = Owner::Triggered(d.triggered.len() - 1);
    Ok(())
}

/// `activated COST "ASM"`: a new activated ability (CR 602.1).
fn activated(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let (cost, tap) = activation_cost(c.line, c.word("an activation cost")?)?;
    let does = c.string("op assembly")?;
    d.activated.push(Activated {
        cost,
        tap,
        does,
        ..Activated::default()
    });
    d.last = Owner::Activated(d.activated.len() - 1);
    Ok(())
}

/// `adds MANA`: a constant of the last activated ability.
fn adds(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let m = c.word("a mana word")?;
    if !is_mana(m) {
        return err(line, format!("bad mana word {m:?}"));
    }
    // The open routine's, as `cost` and `target`.
    let Some(a) = (match d.last {
        Owner::Activated(i) => d.activated.get_mut(i),
        _ => None,
    }) else {
        return err(line, "adds follows an activated ability");
    };
    a.adds.push(m.to_string());
    Ok(())
}

/// `as-sorcery`: the last activated ability only as a sorcery (CR 602.5d).
fn as_sorcery(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.sorcery = true;
            }
            Ok(())
        }
        _ => err(c.line, "as-sorcery follows an activated ability"),
    }
}

/// Parses a loyalty cost word: `+N`, `-N`, or `0` (CR 209.2, 606.2, 606.4).
fn loyalty_cost(line: u32, w: &str) -> Result<LegWord, Problem> {
    if w == "0" {
        return Ok(LegWord::LoyaltyAdd(0));
    }
    if let Some(rest) = w.strip_prefix('+')
        && let Ok(n) = rest.parse::<u16>()
    {
        return Ok(LegWord::LoyaltyAdd(n));
    }
    if let Some(rest) = w.strip_prefix('-')
        && let Ok(n) = rest.parse::<u16>()
    {
        return Ok(if n == 0 {
            LegWord::LoyaltyAdd(0)
        } else {
            LegWord::LoyaltyRemove(n)
        });
    }
    err(line, format!("bad loyalty cost {w:?}: +N, -N or 0"))
}

/// `loyalty-ability +N|-N|0 "ASM"`: a loyalty ability (CR 209.2, 306.5d, 606).
fn loyalty_ability(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let cost = loyalty_cost(c.line, c.word("a loyalty cost")?)?;
    let does = c.string("op assembly")?;
    d.activated.push(Activated {
        does,
        sorcery: true,
        costs: vec![cost],
        ..Activated::default()
    });
    d.last = Owner::Activated(d.activated.len() - 1);
    Ok(())
}

/// `cost sacrifice|discard|pay ...`: a cost part of the last activated
/// ability (CR 602.2b); the spell's `cost` calls it for those words.
pub(super) fn cost_leg(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let l = leg(c)?;
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.costs.push(l);
            }
            Ok(())
        }
        _ => err(line, "a cost part follows an activated ability"),
    }
}

/// `filter "WORDS"`: a filter for the open routine's constant pool.
fn filter(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let f = filter_words(c.line, &c.string("filter words")?)?;
    match aim(d) {
        Some(a) => a.filters.push(f),
        None => d.filters.push(f),
    }
    Ok(())
}

/// `target KIND` after an ability word: that ability's target.
pub(super) fn target(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let k = target_kind(c.line, c.word("a target kind")?)?;
    if let Some(a) = aim(d) {
        a.targets.push(k);
    }
    Ok(())
}

/// `where WORD` after an ability word: for that ability's last target.
pub(super) fn where_(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let x = where_word(c)?;
    let Some(a) = aim(d) else { return Ok(()) };
    let Some(i) = a.targets.len().checked_sub(1) else {
        return err(line, "where follows a target");
    };
    a.wheres.push((i as u8, x));
    Ok(())
}

/// Whether one filter's `where` words fit it (02 "Filter form"): at most
/// one context patch word, and at most `MAX_ATOMS` residual atoms, one
/// kept free on an ability's target, where `SourceNeverTarget` adds one.
fn fits<'a>(wheres: impl Iterator<Item = &'a Where>, spare: usize) -> Result<(), String> {
    let (mut patches, mut atoms) = (0, 0);
    for w in wheres {
        match w {
            Where::YouControl | Where::OpponentControls | Where::YouOwn => patches += 1,
            Where::HasKeyword(_) => {}
            _ => atoms += 1,
        }
    }
    let room = gx_prog::filter::MAX_ATOMS - spare;
    if patches > 1 {
        return Err("one filter takes one of you-control, opponent-controls and you-own".into());
    }
    if atoms > room {
        return Err(format!("{atoms} where atoms: a filter here holds {room}"));
    }
    Ok(())
}

/// One aim's targets and filters fit (`fits`); `spare` atoms kept free
/// on each target.
fn aim_fits(
    targets: usize,
    wheres: &[(u8, Where)],
    filters: &[FilterWords],
    spare: usize,
) -> Result<(), String> {
    for i in 0..targets {
        fits(
            wheres
                .iter()
                .filter(|(at, _)| usize::from(*at) == i)
                .map(|(_, w)| w),
            spare,
        )?;
    }
    filters.iter().try_for_each(|f| fits(f.wheres.iter(), 0))
}

/// At most four targets per ability (02 "Subtypes in faces and filters"),
/// at most [`MAX_COST`] cost parts per activated ability,
/// and every filter fits its words (`fits`).
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let many = d.activated.iter().any(|a| a.aim.targets.len() > 4)
        || d.triggered.iter().any(|t| t.aim.targets.len() > 4);
    if many {
        return err(line, "an ability has at most 4 targets");
    }
    if d.activated.iter().any(|a| a.costs.len() > MAX_COST) {
        return err(
            line,
            format!("an ability has at most {MAX_COST} cost parts"),
        );
    }
    let mut legs = d
        .activated
        .iter()
        .flat_map(|a| &a.costs)
        .filter_map(|l| match l {
            LegWord::Sacrifice(_, f)
            | LegWord::SacrificeAnotherAsX(f)
            | LegWord::SacrificeAsX(_, f)
            | LegWord::Discard(_, f)
            | LegWord::DiscardRandom(_, f)
            | LegWord::Tap(_, f)
            | LegWord::TapPower(_, f)
            | LegWord::MoveToHand(_, f)
            | LegWord::MoveToExile(_, f)
            | LegWord::ExileFromGraveyard(_, f)
            | LegWord::ReturnFromGraveyard(_, f)
            | LegWord::RequiresControl(_, f)
            | LegWord::RequiresSameName(_, f) => Some(f),
            _ => None,
        });
    let aims = d
        .activated
        .iter()
        .map(|a| &a.aim)
        .chain(d.triggered.iter().map(|t| &t.aim));
    let mut trig_filters = d.triggered.iter().filter_map(|t| t.filter.as_ref());
    aim_fits(d.targets.len(), &d.wheres, &d.filters, 0)
        .and_then(|()| {
            aims.clone()
                .try_for_each(|a| aim_fits(a.targets.len(), &a.wheres, &a.filters, 1))
        })
        .and_then(|()| legs.try_for_each(|f| fits(f.wheres.iter(), 0)))
        .and_then(|()| trig_filters.try_for_each(|f| fits(f.wheres.iter(), 0)))
        .or_else(|e| err(line, e))
}

/// The words of activated and triggered abilities.
pub const WORDS: &[Word] = &[
    Word {
        name: "activated",
        parse: activated,
        help: "activated COST \"ASM\": an activated ability (CR 602.1)",
    },
    Word {
        name: "adds",
        parse: adds,
        help: "adds MANA: a constant of the last activated ability",
    },
    Word {
        name: "triggered",
        parse: triggered_word,
        help: "triggered EVENT [batch] [this|another] [from \"FILTER\"] [once-each-turn] \"ASM\" (CR 603.1, 603.2h)",
    },
    Word {
        name: "triggered-tapped-for-mana",
        parse: tapped_for_mana_trigger,
        help: "triggered-tapped-for-mana \"ASM\": a trigger on tapping for {C} (CR 106.12a, 605.1b)",
    },
    Word {
        name: "triggered-counters-put",
        parse: counters_put_trigger,
        help: "triggered-counters-put plus-one|minus-one [once-each-turn] \"ASM\" (CR 603.2, 603.2h, 122.1a)",
    },
    Word {
        name: "as-sorcery",
        parse: as_sorcery,
        help: "as-sorcery: the last activated ability as a sorcery (CR 602.5d)",
    },
    Word {
        name: "as-instant",
        parse: once::as_instant,
        help: "as-instant: the last activated ability as an instant (CR 602.5e)",
    },
    Word {
        name: "once-each-turn",
        parse: once::once_each_turn,
        help: "once-each-turn: the last activated ability once per turn per permanent (CR 602.5b)",
    },
    Word {
        name: "once-ever",
        parse: once::once_ever,
        help: "once-ever: the last activated ability only once per object (CR 602.5b, 400.7)",
    },
    Word {
        name: "any-player",
        parse: once::any_player,
        help: "any-player: any player may activate the last activated ability, and pays and controls it (CR 602.2, 602.2a, 113.8)",
    },
    Word {
        name: "loyalty-ability",
        parse: loyalty_ability,
        help: "loyalty-ability +N|-N|0 \"ASM\": a loyalty ability (CR 606.2-606.6)",
    },
    Word {
        name: "filter",
        parse: filter,
        help: "filter \"WORDS\": a filter in the open routine's pool",
    },
];
