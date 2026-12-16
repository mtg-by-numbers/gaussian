//! `gx-scenario::run::engine::program::cr2_pwbattle`: the `pwbattle` lane's
//! card-table words compiled for the engine (CR 209.1, 210.1, 306.5b, 310.4b).
//!
//! `row` compiles `loyalty N` and `defense N` into `row.entry.counters` using
//! `sba_cand::counter::{LOYALTY, DEFENSE}`. `link` runs once after the base
//! links; `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_pwbattle::TRIGGERS`).

use super::{Ids, PLANESWALKER, Row, ScenarioProgram, TriggerWord, words};
use crate::dsl::GrantOn;
use crate::dsl::{Def, Where};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_pwbattle::M;
use crate::run::engine::mutant::m1_l21::M as M1L21;
use crate::run::engine::mutant::pb13b::M as MPb;
use gx_prog::enter::{Entry, Grant, flags, grant_flags};
use gx_prog::filter::cmp;
use gx_prog::spell::{Cond, cond};
use gx_view::ce::part::zone_bit;
use gx_view::sba_cand::counter as obj;

/// Battle card-type bit (02-signature `types` bit 1).
const BATTLE: u16 = 1 << 1;

/// The `pwbattle` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// Appends one `(id, count)` entry counter to `entry` when `count > 0`.
fn push_counter(entry: &mut Entry, id: u8, n: u8) -> Result<(), String> {
    if n == 0 {
        return Ok(());
    }
    let i = free(entry).ok_or("a def has at most 2 entry counters")?;
    entry.counters[i] = (id, n);
    Ok(())
}

/// The object counter kind a scenario name stands for (as `counter` expects).
fn kind_id(name: &str) -> Option<u8> {
    Some(match name {
        "+1/+1" => obj::PLUS_ONE,
        "-1/-1" => obj::MINUS_ONE,
        "loyalty" => obj::LOYALTY,
        "defense" => obj::DEFENSE,
        _ => return None,
    })
}

/// `enters-with KIND N|x`: the next free pair, X-flagged for `x` (CR 107.3m).
fn push_enters_with(entry: &mut Entry, name: &str, n: Option<u8>) -> Result<(), String> {
    let id = kind_id(name).ok_or_else(|| format!("enters-with: unknown counter kind {name}"))?;
    match n {
        Some(n) => push_counter(entry, id, n),
        None => {
            let i = free(entry).ok_or("a def has at most 2 entry counters")?;
            entry.counters[i].0 = id;
            entry.flags |= if i == 0 { flags::X0 } else { flags::X1 };
            Ok(())
        }
    }
}

/// The first entry counter pair holding nothing: no amount and no X flag.
fn free(entry: &Entry) -> Option<usize> {
    (0..2).find(|&k| {
        let bit = if k == 0 { flags::X0 } else { flags::X1 };
        entry.counters[k].1 == 0 && entry.flags & bit == 0
    })
}

/// `enters-with-per-in-graveyard KIND "SUBTYPE"`: counter pair 0 counts the
/// subtype's cards in the controller's graveyard (`Entry::counted`, CR 614.1c,
/// 122.6, 614.12). `CountedEntryZero` leaves the pair uncounted: it enters with
/// no counters.
fn counted_per_yard(
    row: &mut Row,
    d: &Def,
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), String> {
    for (name, n) in &d.cr2_pwbattle.transforms_with {
        push_enters_with(&mut row.turn_entry, name, Some(*n))?;
    }
    let Some((name, subtype)) = &d.cr2_pwbattle.enters_with_per_yard else {
        return Ok(());
    };
    let id = kind_id(name).ok_or_else(|| format!("enters-with: unknown counter kind {name}"))?;
    if mutation == Mutation::M1L21(M1L21::CountedEntryZero) {
        return Ok(());
    }
    if row.entry.counters[0] != (0, 0) || row.entry.flags & (flags::X0 | flags::TAPPED_IF) != 0 {
        return Err("enters-with-per-in-graveyard takes counter pair 0 alone".into());
    }
    let sub = Where::Subtype(subtype.to_owned());
    let filter = words::filter(
        0,
        &[&sub, &Where::YouOwn],
        zone_bit::GRAVEYARD,
        ids,
        mutation,
    )?;
    row.entry.counters[0] = (id, 0);
    row.entry.conds[1] = Cond {
        kind: cond::COUNT,
        filter,
        ..Cond::NONE
    };
    Ok(())
}

/// `enters-tapped-unless-reveal "SUBTYPE"`: a card of the subtype in its
/// controller's hand can be revealed (`Entry::reveal`; CR 614.1c, 614.12,
/// 701.20a, 118.12).
fn reveal_land(row: &mut Row, d: &Def, ids: &mut Ids, mutation: Mutation) -> Result<(), String> {
    let Some(sub) = &d.cr2_pwbattle.tapped_unless_reveal else {
        return Ok(());
    };
    let sub = Where::Subtype(sub.to_owned());
    let filter = words::filter(0, &[&sub, &Where::YouOwn], zone_bit::HAND, ids, mutation)?;
    row.entry.reveal = Cond {
        kind: cond::COUNT,
        filter,
        cmp: cmp::GE,
        value: 1,
    };
    Ok(())
}

/// The `pwbattle` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    let w = &d.cr2_pwbattle;
    if let Some(n) = w.loyalty
        && row.face.types & PLANESWALKER != 0
        && mutation != Mutation::Cr2Pwbattle(M::NoLoyaltyEntry)
    {
        let n = crate::run::engine::mutant::cr_2xx_3xx_a::printed(
            n,
            row.face.mana_value,
            (true, mutation),
        );
        push_counter(&mut row.entry, obj::LOYALTY, n)?;
    }
    if let Some(n) = w.defense
        && row.face.types & BATTLE != 0
        && mutation != Mutation::Cr2Pwbattle(M::NoDefenseEntry)
    {
        let n = crate::run::engine::mutant::cr_2xx_3xx_a::printed(
            n,
            row.face.mana_value,
            (false, mutation),
        );
        push_counter(&mut row.entry, obj::DEFENSE, n)?;
    }
    for (name, n) in &w.enters_with {
        if mutation == Mutation::Cr2Pwbattle(M::EnterCountersIgnored) {
            continue;
        }
        let n = if mutation == Mutation::Cr2Pwbattle(M::EnterXIgnored) && n.is_none() {
            Some(0)
        } else {
            *n
        };
        push_enters_with(&mut row.entry, name, n)?;
    }
    counted_per_yard(row, d, ids, mutation)?;
    if let Some([a, b]) = w.enters_as_size {
        // CR 208.2b, 614.12a: the controller chooses one of the sizes as it
        // enters; the chosen one is the base power and toughness. The wrong
        // engine gives the printed size the last listed one instead, so no
        // choice is posed with the entry.
        if mutation == Mutation::Pb13b(MPb::EntrySizeAfterEntry) {
            (row.face.power, row.face.toughness) = b;
        } else {
            row.entry.sizes = [Some(a), Some(b)];
        }
    }
    row.entry.bound = w.bound;
    let tapped = w.enters_tapped && mutation != Mutation::Cr2Pwbattle(M::EnterTappedIgnored);
    row.entry.flags |= flags::TAPPED * u8::from(tapped);
    // The wrong engine of `EnterConditionIgnored` drops the condition, so the
    // permanent always enters untapped (CR 614.1c broken).
    if let Some(n) = w.tapped_unless_opponents
        && mutation != Mutation::Cr2Pwbattle(M::EnterConditionIgnored)
    {
        row.entry.flags |= flags::TAPPED_IF;
        row.entry.conds[0] = Cond {
            kind: cond::OPPONENTS,
            cmp: cmp::LT,
            value: i16::from(n),
            ..Cond::NONE
        };
    }
    reveal_land(row, d, ids, mutation)?;
    for (on, n, per) in &w.grant_entries {
        if mutation == Mutation::Cr2Pwbattle(M::EntryGrantsIgnored) {
            continue;
        }
        let (types_any, subtype) = match on {
            GrantOn::Subtype(sub) => (0, ids.id(sub)),
            GrantOn::Types(t) => (*t, 0),
            GrantOn::Chosen => (0, 0),
        };
        // The wrong engine of `EntryGrantIgnoresChosenType` reads a
        // chosen-type grant as a bare `any` grant (CR 607.2 broken).
        let chosen = matches!(on, GrantOn::Chosen)
            && mutation != Mutation::Cr2Pwbattle(M::EntryGrantIgnoresChosenType);
        let flags = if chosen { grant_flags::CHOSEN_TYPE } else { 0 };
        row.grants.push(Grant {
            types_any,
            subtype,
            counter: obj::PLUS_ONE,
            n: *n,
            per_types: 0,
            per_subtype: per.as_deref().map_or(0, |p| ids.id(p)),
            flags,
        });
    }
    Ok(())
}

/// The `pwbattle` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}
