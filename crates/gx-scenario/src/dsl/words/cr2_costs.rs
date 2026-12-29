//! `gx-scenario::dsl::words::cr2_costs`: the `costs` lane's card-table words
//! (CR 118.7, 118.8, 118.9, 601.2f).
//!
//! - `additional "{1}"`: the spell has an additional mana cost (CR 118.8).
//! - `cost-reduce "{1}" SCOPE ["TYPES"]` and `cost-increase "{1}" SCOPE ["TYPES"]`:
//!   a static that takes from or adds to the cost of the spells of `SCOPE`
//!   (`you`, `opponents` or `all`) that have every card type in `TYPES`
//!   (CR 118.7, 601.2f).
//! - `self-reduce "{1}"`: "this spell costs {1} less to cast" (CR 118.7).
//! - `alt-cost "{2}"`: the card may be cast from its owner's graveyard for
//!   that cost instead of its mana cost, as a spell cast with an alternative
//!   cost (CR 118.9, 702.34a). The cast verb is `cast @h as flashback`.
//! - `yard-cast-while "Subtype"`: the card may be cast from its owner's
//!   graveyard at its own mana cost while its controller controls a permanent
//!   with that subtype (CR 601.3, 113.6). The cast verb is `cast @h as yard`.
//! - a card a resolving ability granted a this-turn cast permission is cast
//!   the same way from its owner's graveyard, at its own mana cost, with the
//!   cast verb `cast @h as turn` and the expectations `castable-turn` and
//!   `not-castable-turn` (CR 601.3).
//! - `modes-pick MIN MAX`: a modal spell chooses MIN to MAX of its modes, each
//!   at most once (CR 700.2, 700.2d; "choose two", "choose one or more").
//! - `modes-chosen-by another`: another player chooses the modes, the caster
//!   picking which when there are several (CR 700.2e).
//! - `surcharge {G}`: after `modes-pick`, the cost of each mode chosen past
//!   the first (CR 702.120a escalate, 601.2f).
//! - `mode-budget N`, `mode-weights A,B,..`, `mode-costs {C},{D},..` and
//!   `mode-same I,J,..`: after `modes-pick` (whose MIN may be 0 with a
//!   budget), what the chosen modes' weights may sum to (CR 107.18, 700.2i),
//!   the weight and the own cost of each mode (CR 700.2h), and the modes that
//!   repeat the mode before them (CR 700.2d).
//! - `activate-only-if-controls N "FILTER"`: the last activated ability may
//!   be activated only while its controller controls at least N permanents
//!   that pass the filter (CR 602.1b, 602.5): a restriction leg of that
//!   ability (`LegWord::RequiresControl`), never paid.
//! - `requires-same-name "FILTER" N`: as `activate-only-if-controls`, but the
//!   N permanents must share one name (CR 602.5b, 201.2; `LegWord::RequiresSameName`).
//! - `reduce-each "FILTER" N`: the last activated ability's mana cost is N
//!   generic less for each permanent its controller controls that passes the
//!   filter (CR 601.2f, 118.7): a reduction leg of that ability
//!   (`LegWord::ReduceEach`), never paid.
//!
//! `Def::cr2_costs` ([`Cr2CostsWords`]) holds what they fill; the engine
//! reads it in `run::engine::program::cr2_costs`. Parsing is tooling: it
//! allocates.

mod table;

use super::ability::{FilterWords, LegWord, Owner};
use super::{Def, Problem, Word};
use crate::dsl::def::TYPES;
use crate::dsl::{Cur, Tok, err, is_mana};

/// One `kicker-sacrifice` word: a kicker whose cost sacrifices permanents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KickSacWord {
    /// The permanents the caster may sacrifice.
    pub filter: FilterWords,
    /// How many.
    pub n: u16,
    /// The mana part of the kicker cost, or empty for none.
    pub mana: String,
}

/// One `additional-discard` or `additional-sacrifice` word: a required
/// additional cost of a discard or a sacrifice (CR 601.2b, 601.2h, 118.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddlLegWord {
    /// The permanents sacrificed; `None` for a discard of any card.
    pub filter: Option<FilterWords>,
    /// How many.
    pub n: u16,
    /// The mana part of the cost, or empty for none.
    pub mana: String,
}

/// One `cost-reduce`, `cost-increase`, or `reduce-per-counter` word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostModWord {
    /// `cost-increase` (CR 118.7: adds instead of taking).
    pub increase: bool,
    /// Whose spells it changes: 1 `you`, 2 `opponents`, 3 `all`
    /// (`gx_prog::costmod::flag`).
    pub scope: u8,
    /// The pips it moves, as a mana string.
    pub pips: String,
    /// Card type bits (02-signature order) a spell must all have.
    pub types: u16,
    /// Optional rich filter (`reduce-per-counter` takes `filter_words`).
    pub filter: Option<FilterWords>,
    /// Counter kind id (`gx_view::sba_cand::counter`) scaling `pips` by the
    /// source permanent's counters, or 0 for a fixed modifier (CR 601.2f).
    pub per_counter: u8,
    /// `cost-reduce-coloured-only`: lowers coloured mana only (CR 601.2f, 118.7).
    pub coloured_only: bool,
}

/// What the `costs` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2CostsWords {
    /// `additional "{1}"`: an additional mana cost (CR 118.8).
    pub additional: Option<String>,
    /// `cost-reduce` and `cost-increase`, in the order written.
    pub mods: Vec<CostModWord>,
    /// `self-reduce "{1}"`: the spell's own reduction (CR 118.7).
    pub self_reduce: Option<String>,
    /// `alt-cost "{2}"`: a cost the card may be cast for from its owner's graveyard (CR 118.9).
    pub alt: Option<String>,
    /// `yard-cast-while "Subtype"`: a subtype its controller must control a
    /// permanent of for the card to be cast from the graveyard at its own
    /// cost (CR 601.3, 113.6).
    pub yard_cast_while: Option<String>,
    /// `kicker "{1}{R}"`: optional additional kicker costs in card order (CR 702.33a-b).
    pub kickers: Vec<String>,
    /// `kicker-sacrifice "FILTER" N ["{1}"]`: one more kicker, after the
    /// mana ones, whose cost sacrifices `N` permanents (CR 702.33a, 118.3).
    pub kicker_sac: Option<KickSacWord>,
    /// `additional-discard N ["{1}"]` or `additional-sacrifice "FILTER" N
    /// ["{1}"]`: a required additional cost paid while casting (CR 601.2b, 118.8).
    pub addl_leg: Option<AddlLegWord>,
    /// `alt-tap "FILTER" N ["{1}"]` (`words::alt_tap`): an alternative cost that taps permanents.
    pub alt_tap: Option<super::alt_tap::AltTapWord>,
    /// `alt-life N` (`words::alt_tap`): the flashback cost (`alt-cost`) also pays `N` life.
    pub alt_life: Option<u16>,
    /// `multikicker "{1}"`: optional multikicker cost (CR 702.33c).
    pub multikicker: Option<String>,
    /// `gift`: the spell has gift (CR 702.174a).
    pub gift: bool,
    /// `if-gift`: gates the def's triggered abilities on the gift having been
    /// promised (CR 702.174b, 603.4).
    pub if_gift: bool,
    /// `gift-only`: target indices chosen only when the gift was promised
    /// (CR 702.174m).
    pub gift_only: Vec<u8>,
    /// `affinity "TYPE"`: card-type bit masks per affinity instance (CR 702.41a-b).
    pub affinity: Vec<u16>,
    /// `affinity-subtype NAME`: subtype names per subtype-affinity instance (CR 702.41a, 205.3).
    pub affinity_subtype: Vec<String>,
    /// `reduce-by-power "TYPE"`: card-type bit masks per total-power reduction
    /// instance (CR 601.2f, 118.7a).
    pub reduce_by_power: Vec<u16>,
    /// `reduce-by-count ZONE "TYPES"` and `reduce-if-target` (`count_reduce`):
    /// one counted or conditional reduction each (CR 601.2f, 118.7a).
    pub reduce_by_count: Vec<super::count_reduce::CountReduce>,
    /// `if-kicked`: gates the def's triggered abilities on the source's spell
    /// having been kicked (CR 702.33d, 603.4).
    pub if_kicked: bool,
    /// `if-kicked-with N`: gates the def's triggered abilities on the source's
    /// spell having been kicked with its `N`th kicker cost, 0 or 1 (CR 702.33f,
    /// 603.4).
    pub if_kicked_with: Option<u8>,
    /// `modes-pick MIN MAX`: how many modes are chosen (CR 700.2, 700.2d).
    pub modes_pick: Option<(u8, u8)>,
    /// `modes-chosen-by another`: a player other than the caster chooses the
    /// modes (CR 700.2e).
    pub modes_another: bool,
    /// `surcharge {G}`: added per mode chosen past the first (CR 702.120a).
    pub surcharge: Option<String>,
    /// `mode-budget N`: the most the chosen modes' weights sum to (CR 700.2i).
    pub mode_budget: u8,
    /// `mode-weights`: the weight of each mode (CR 107.18).
    pub mode_weights: Vec<u8>,
    /// `mode-costs`: the own cost of each mode, as `cost` takes it (CR 700.2h).
    pub mode_costs: Vec<String>,
    /// `mode-same`: the modes that repeat the mode before them (CR 700.2d).
    pub mode_same: Vec<u8>,
    /// `convoke`: tap untapped creatures to help pay mana (CR 702.51a).
    pub convoke: bool,
    /// `improvise`: tap untapped artifacts to help pay generic mana (CR 702.126a).
    pub improvise: bool,
    /// `delve`: exile graveyard cards to help pay generic mana (CR 702.66a).
    pub delve: bool,
}

/// A quoted mana string, checked.
fn mana(c: &mut Cur<'_>, what: &str) -> Result<String, Problem> {
    let line = c.line;
    let m = c.string(what)?;
    if !is_mana(&m) {
        return err(line, format!("{what}: bad mana {m:?}"));
    }
    Ok(m)
}

fn additional(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.additional = Some(mana(c, "an additional mana cost")?);
    Ok(())
}

fn self_reduce(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.self_reduce = Some(mana(c, "a mana reduction")?);
    Ok(())
}

fn alt_cost(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.alt = Some(mana(c, "an alternative mana cost")?);
    Ok(())
}

fn yard_cast_while(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let s = c.string("a subtype name")?;
    if s.is_empty() {
        return err(line, "yard-cast-while: an empty subtype name");
    }
    d.cr2_costs.yard_cast_while = Some(s);
    Ok(())
}

fn kicker(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_costs.kickers.len() >= 2 {
        return err(line, "a def has at most 2 kicker costs");
    }
    d.cr2_costs.kickers.push(mana(c, "a kicker mana cost")?);
    Ok(())
}

/// `FILTER N ["{1}"]` after `kicker-sacrifice`.
fn kicker_sacrifice(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_costs.kicker_sac.is_some() {
        return err(line, "a def has at most one kicker-sacrifice");
    }
    let filter = super::ability::filter_words(line, &c.string("a filter")?)?;
    let n = c.uint("a count")?;
    if n == 0 {
        return err(line, "kicker-sacrifice: a count of at least 1");
    }
    let mana = if matches!(c.toks.get(c.i), Some(Tok::Str(_))) {
        mana(c, "a kicker mana cost")?
    } else {
        String::new()
    };
    d.cr2_costs.kicker_sac = Some(KickSacWord {
        filter,
        n: n.try_into().unwrap_or(u16::MAX),
        mana,
    });
    Ok(())
}

/// `N ["{1}"]` after `additional-discard`, `"FILTER" N ["{1}"]` after `additional-sacrifice`.
fn addl_leg(c: &mut Cur<'_>, d: &mut Def, discard: bool) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_costs.addl_leg.is_some() {
        return err(
            line,
            "a def has at most one additional discard or sacrifice",
        );
    }
    let filter = if discard {
        None
    } else {
        Some(super::ability::filter_words(line, &c.string("a filter")?)?)
    };
    let n = c.uint("a count")?;
    if n == 0 {
        return err(line, "additional cost: a count of at least 1");
    }
    let mana = if matches!(c.toks.get(c.i), Some(Tok::Str(_))) {
        mana(c, "an additional mana cost")?
    } else {
        String::new()
    };
    d.cr2_costs.addl_leg = Some(AddlLegWord {
        filter,
        n: n.try_into().unwrap_or(u16::MAX),
        mana,
    });
    Ok(())
}

fn additional_discard(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    addl_leg(c, d, true)
}

fn additional_sacrifice(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    addl_leg(c, d, false)
}

fn multikicker(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.multikicker = Some(mana(c, "a multikicker mana cost")?);
    Ok(())
}

fn affinity(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let s = c.string("a card type")?;
    let Some(i) = TYPES.iter().position(|t| *t == s) else {
        return err(line, format!("affinity card type {s:?}"));
    };
    d.cr2_costs.affinity.push(1u16 << i);
    Ok(())
}

fn affinity_subtype(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let s = c.word("a subtype name")?;
    if s.is_empty() {
        return err(line, "affinity-subtype: an empty subtype name");
    }
    d.cr2_costs.affinity_subtype.push(s.to_string());
    Ok(())
}

fn reduce_by_power(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let s = c.string("a card type")?;
    let Some(i) = TYPES.iter().position(|t| *t == s) else {
        return err(line, format!("reduce-by-power card type {s:?}"));
    };
    d.cr2_costs.reduce_by_power.push(1u16 << i);
    Ok(())
}

/// `MANA SCOPE ["TYPES"]` after `cost-reduce` or `cost-increase`.
fn modifier(c: &mut Cur<'_>, d: &mut Def, increase: bool) -> Result<(), Problem> {
    let line = c.line;
    let pips = mana(c, "a mana amount")?;
    let scope = match c.word("you, opponents or all")? {
        "you" => 1,
        "opponents" => 2,
        "all" => 3,
        w => {
            return err(
                line,
                format!("cost modifier scope {w:?}: you, opponents or all"),
            );
        }
    };
    let mut types = 0u16;
    if matches!(c.toks.get(c.i), Some(Tok::Str(_))) {
        for w in c.string("card types")?.split_whitespace() {
            let Some(i) = TYPES.iter().position(|t| *t == w) else {
                return err(line, format!("cost modifier type {w:?}"));
            };
            types |= 1 << i;
        }
    }
    if d.cr2_costs.mods.len() >= gx_prog::costmod::MAX_PER_FACE {
        return err(line, "a def has at most 2 cost modifiers");
    }
    d.cr2_costs.mods.push(CostModWord {
        increase,
        scope,
        pips,
        types,
        filter: None,
        per_counter: 0,
        coloured_only: false,
    });
    Ok(())
}

fn cost_reduce(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    modifier(c, d, false)
}

fn cost_increase(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    modifier(c, d, true)
}

/// `reduce-per-counter MANA SCOPE ["FILTER"]`: spells cost less for each +1/+1
/// counter on this permanent (CR 601.2f, 118.7).
fn reduce_per_counter(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let pips = mana(c, "a mana amount")?;
    let scope = match c.word("you, opponents or all")? {
        "you" => 1,
        "opponents" => 2,
        "all" => 3,
        w => {
            return err(
                line,
                format!("cost modifier scope {w:?}: you, opponents or all"),
            );
        }
    };
    let filter = if matches!(c.toks.get(c.i), Some(Tok::Str(_))) {
        Some(super::ability::filter_words(line, &c.string("a filter")?)?)
    } else {
        None
    };
    if d.cr2_costs.mods.len() >= gx_prog::costmod::MAX_PER_FACE {
        return err(line, "a def has at most 2 cost modifiers");
    }
    d.cr2_costs.mods.push(CostModWord {
        increase: false,
        scope,
        pips,
        types: 0,
        filter,
        per_counter: gx_view::sba_cand::counter::PLUS_ONE,
        coloured_only: false,
    });
    Ok(())
}

/// `cost-reduce-where MANA SCOPE "FILTER"`: spells that pass the filter cost
/// less, a fixed amount (CR 601.2f, 118.7); the filter may read the source's
/// choice (`chosen-type`, CR 607.2).
fn cost_reduce_where(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    reduce_where(c, d, false)
}

/// `cost-reduce-coloured-only MANA SCOPE "FILTER"`: as `cost-reduce-where`, but
/// the reduction lowers coloured mana only: never generic, the rest is
/// dropped (CR 601.2f, 118.7).
fn cost_reduce_coloured_only(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    reduce_where(c, d, true)
}

fn reduce_where(c: &mut Cur<'_>, d: &mut Def, coloured_only: bool) -> Result<(), Problem> {
    let line = c.line;
    let pips = mana(c, "a mana amount")?;
    let scope = match c.word("you, opponents or all")? {
        "you" => 1,
        "opponents" => 2,
        "all" => 3,
        w => {
            return err(
                line,
                format!("cost modifier scope {w:?}: you, opponents or all"),
            );
        }
    };
    let filter = Some(super::ability::filter_words(line, &c.string("a filter")?)?);
    if d.cr2_costs.mods.len() >= gx_prog::costmod::MAX_PER_FACE {
        return err(line, "a def has at most 2 cost modifiers");
    }
    d.cr2_costs.mods.push(CostModWord {
        increase: false,
        scope,
        pips,
        types: 0,
        filter,
        per_counter: 0,
        coloured_only,
    });
    Ok(())
}

/// `activate-only-if-controls N "FILTER"` after an activated ability.
fn activate_only_if_controls(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = u16::try_from(c.uint("a permanent count")?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: "activate-only-if-controls: a count of 1 to 65535".into(),
        })?;
    let f = super::ability::filter_words(line, &c.string("a filter")?)?;
    let Owner::Activated(i) = d.last else {
        return err(
            line,
            "activate-only-if-controls follows an activated ability",
        );
    };
    if let Some(a) = d.activated.get_mut(i) {
        a.costs.push(LegWord::RequiresControl(n, f));
    }
    Ok(())
}

/// `requires-same-name "FILTER" N` after an activated ability.
fn requires_same_name(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let f = super::ability::filter_words(line, &c.string("a filter")?)?;
    let n = u16::try_from(c.uint("a permanent count")?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: "requires-same-name: a count of 1 to 65535".into(),
        })?;
    let Owner::Activated(i) = d.last else {
        return err(line, "requires-same-name follows an activated ability");
    };
    if let Some(a) = d.activated.get_mut(i) {
        a.costs.push(LegWord::RequiresSameName(n, f));
    }
    Ok(())
}

/// `activate-only-if-total power|powers|yard N "FILTER"` after an activated
/// ability (CR 602.5b): the leg kind (`REQUIRES_POWER_SUM`, `REQUIRES_POWERS`,
/// `REQUIRES_YARD`), the count and the filter.
fn activate_only_if_total(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    use gx_prog::spell_legs as k;
    let line = c.line;
    let kind = match c.word("power, powers or yard")? {
        "power" => k::REQUIRES_POWER_SUM,
        "powers" => k::REQUIRES_POWERS,
        "yard" => k::REQUIRES_YARD,
        _ => return err(line, "activate-only-if-total: power, powers or yard"),
    };
    let n = u16::try_from(c.uint("a count")?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: "activate-only-if-total: a count of 1 to 65535".into(),
        })?;
    let f = super::ability::filter_words(line, &c.string("a filter")?)?;
    let Owner::Activated(i) = d.last else {
        return err(line, "activate-only-if-total follows an activated ability");
    };
    if let Some(a) = d.activated.get_mut(i) {
        a.costs.push(LegWord::RequiresTotal(kind, n, f));
    }
    Ok(())
}

/// `reduce-each "FILTER" N` after an activated ability: its mana cost costs N
/// generic less for each permanent its controller controls that passes the
/// filter (CR 601.2f, 118.7).
fn reduce_each(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let f = super::ability::filter_words(line, &c.string("a filter")?)?;
    let per = u8::try_from(c.uint("a per-object amount")?)
        .ok()
        .filter(|&n| (1..=super::ability::MAX_COST as u8).contains(&n))
        .ok_or_else(|| Problem {
            line,
            msg: "reduce-each: an amount of 1 to 15".into(),
        })?;
    let Owner::Activated(i) = d.last else {
        return err(line, "reduce-each follows an activated ability");
    };
    if let Some(a) = d.activated.get_mut(i) {
        a.costs.push(LegWord::ReduceEach(per, f));
    }
    Ok(())
}

fn if_kicked(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.if_kicked = true;
    Ok(())
}

fn gift(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.gift = true;
    Ok(())
}

fn if_gift(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.if_gift = true;
    Ok(())
}

fn gift_only(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.last != Owner::Spell {
        return err(line, "gift-only follows a spell target");
    }
    let Some(i) = d.targets.len().checked_sub(1) else {
        return err(line, "gift-only follows a target");
    };
    d.cr2_costs.gift_only.push(i as u8);
    Ok(())
}

fn if_kicked_with(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = match c.word("a kicker index, 0 or 1")? {
        "0" => 0,
        "1" => 1,
        w => return err(line, format!("if-kicked-with index {w:?}: 0 or 1")),
    };
    d.cr2_costs.if_kicked_with = Some(n);
    Ok(())
}

/// `modes-pick MIN MAX`: 1 <= MIN <= MAX; the def's `modes` bounds MAX
/// (checked after the line).
fn modes_pick(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let mut n = |what| -> Result<u8, Problem> {
        u8::try_from(c.uint(what)?).map_err(|_| Problem {
            line,
            msg: format!("modes-pick: {what} 1 to 255"),
        })
    };
    let (min, max) = (n("a fewest count")?, n("a most count")?);
    if min > max {
        return err(line, "modes-pick MIN MAX: MIN <= MAX");
    }
    d.cr2_costs.modes_pick = Some((min, max));
    Ok(())
}

/// `modes-chosen-by another`: another player chooses the modes (CR 700.2e).
fn modes_chosen_by(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    match c.word("a chooser")? {
        "another" => {
            d.cr2_costs.modes_another = true;
            Ok(())
        }
        w => err(line, format!("modes-chosen-by: another, not {w:?}")),
    }
}

/// `surcharge {G}`: a mana cost per mode past the first, as `cost` takes it.
fn surcharge(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let m = c.word("a mana cost")?;
    if !is_mana(m) {
        return err(line, format!("surcharge: bad mana cost {m:?}"));
    }
    d.cr2_costs.surcharge = Some(m.to_string());
    Ok(())
}

/// `mode-budget N`: the weights of the chosen modes sum to at most N.
fn mode_budget(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = u8::try_from(c.uint("a budget")?);
    d.cr2_costs.mode_budget = n.map_err(|_| Problem {
        line,
        msg: "mode-budget: 1 to 255".into(),
    })?;
    Ok(())
}

/// A comma-separated list of `T`s, each parsed by `one`.
fn list<T>(c: &mut Cur<'_>, one: impl Fn(&str) -> Option<T>) -> Result<Vec<T>, Problem> {
    let line = c.line;
    let w = c.word("a comma-separated list")?;
    let v: Option<Vec<T>> = w.split(',').map(one).collect();
    v.ok_or_else(|| Problem {
        line,
        msg: format!("bad list {w:?}"),
    })
}

/// `mode-weights A,B,..`: one weight per mode.
fn mode_weights(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.mode_weights = list(c, |w| w.parse().ok())?;
    Ok(())
}

/// `mode-costs {C},{D},..`: one mana cost per mode.
fn mode_costs(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.mode_costs = list(c, |w| is_mana(w).then(|| w.to_string()))?;
    Ok(())
}

/// `mode-same I,J,..`: the modes that repeat the mode before them.
fn mode_same(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.mode_same = list(c, |w| w.parse().ok().filter(|&m| (1..32).contains(&m)))?;
    Ok(())
}

fn convoke(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.convoke = true;
    Ok(())
}

fn improvise(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.improvise = true;
    Ok(())
}

fn delve(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_costs.delve = true;
    Ok(())
}

pub use table::WORDS;

/// Trigger event words (`triggered WORD ...`) the `costs` lane adds; the
/// engine maps each in `run::engine::program::cr2_costs::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `costs` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let w = &d.cr2_costs;
    if (!w.kickers.is_empty() || w.kicker_sac.is_some()) && w.multikicker.is_some() {
        return err(line, "kicker and multikicker cannot both appear on one def");
    }
    if w.kickers.len() + usize::from(w.kicker_sac.is_some()) > 2 {
        return err(line, "a def has at most 2 kicker costs");
    }
    let records = usize::from(w.self_reduce.is_some())
        + usize::from(w.alt.is_some())
        + usize::from(w.yard_cast_while.is_some())
        + w.kickers.len()
        + usize::from(w.kicker_sac.is_some())
        + usize::from(w.addl_leg.is_some())
        + usize::from(w.alt_tap.is_some())
        + usize::from(w.multikicker.is_some())
        + w.affinity.len()
        + w.affinity_subtype.len()
        + w.reduce_by_power.len()
        + w.reduce_by_count.len()
        + usize::from(w.convoke)
        + usize::from(w.improvise)
        + usize::from(w.delve);
    if records > gx_prog::casting::MAX_PER_FACE {
        return err(line, "too many casting records on one def");
    }
    // CR 702.174m, 601.2c: a gift-only target comes after every other target,
    // so the resolution reads it by a fixed index.
    let mut gift_only = false;
    for i in 0..d.targets.len() {
        let marked = w.gift_only.contains(&(i as u8));
        if marked {
            gift_only = true;
        } else if gift_only {
            return err(line, "gift-only targets come after every other target");
        }
    }
    let m = usize::from(d.modes);
    if w.mode_weights.len() > m || w.mode_costs.len() > m {
        return err(line, "mode-weights and mode-costs: at most one per mode");
    }
    match w.modes_pick {
        Some((0, _)) if w.mode_budget == 0 => err(line, "modes-pick 0 MAX needs a mode-budget"),
        None if w.mode_budget > 0 || !w.mode_weights.is_empty() || !w.mode_costs.is_empty() => err(
            line,
            "mode-budget, mode-weights and mode-costs follow modes-pick",
        ),
        Some((_, max)) if max > d.modes => err(line, "modes-pick: MAX is at most the def's modes"),
        // The listing's total holds no surcharge, so the fewest modes pay none.
        Some((min, _)) if min > 1 && w.surcharge.is_some() => {
            err(line, "surcharge needs modes-pick 1 MAX (one or more)")
        }
        None if w.surcharge.is_some() => err(line, "surcharge follows modes-pick"),
        _ => Ok(()),
    }
}
