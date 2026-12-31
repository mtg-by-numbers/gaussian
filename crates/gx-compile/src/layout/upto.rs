//! `gx-compile::layout::upto`: the targets of an "up to N target ..." word
//! (CR 115.1, 601.2c) as the row's up-to mask (`Program::up_to_targets`).
//!
//! The front lowers the word as N specs, each `TargetKind::UpTo(base, k)` at
//! its place `k` in the word, every later place filtered to differ from the
//! earlier ones. A spec compiles as its plain base; the row keeps the mask:
//! bit `i` (low byte) when target `i` may be left unchosen, bit `8 + i` when
//! target `i` continues the word of target `i - 1`, so leaving one unchosen
//! leaves the rest of its word unchosen.
//!
//! Cost: one pass over a body's targets at compile time; nothing at run time
//! for a row whose mask is 0.

use super::MAX_TARGETS;
use crate::filter::Refusal;
use gx_ir::effect::{Body, Chooser, Target, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, PlayerRef};
use gx_prog::filter::MAX_TARGET_REFS;

/// The plain kind of `k`: an up-to target's base, any other kind as it is.
pub(super) fn plain(k: TargetKind) -> TargetKind {
    match k {
        TargetKind::UpTo(TargetBase::Player, _) => TargetKind::Player,
        TargetKind::UpTo(TargetBase::Object(z), _) => TargetKind::Object(z),
        TargetKind::UpTo(TargetBase::Any, _) => TargetKind::Any,
        TargetKind::UpTo(TargetBase::Either(a, b), _) => TargetKind::Either(a, b),
        k => k,
    }
}

/// The target-count mask of body `b` (CR 601.2c, 107.3a): for each target of
/// a word the announced X bounds, bit `i` when no more than X are chosen and
/// bit `8 + i` when no fewer than X may be. The word must be `places`
/// optional targets in a row from `start`, the first with no continuation. A
/// count with neither (an "any number" word) is one place a run word reads.
pub fn counts(b: &Body) -> Result<u16, Refusal> {
    let mut m = 0u16;
    // One of exactly a number read from the game is bounded by no X (`CountRead::exact`).
    for c in b
        .counts
        .iter()
        .filter(|c| !exact(b, c) || crate::routine::run_index(b) == 0)
    {
        let (lo, hi) = (
            usize::from(c.start),
            usize::from(c.start) + usize::from(c.places),
        );
        let word = b.targets.get(lo..hi).filter(|w| !w.is_empty() && hi <= 8);
        let ok = word.is_some_and(|w| {
            w.iter()
                .enumerate()
                .all(|(k, t)| matches!(t.kind, TargetKind::UpTo(_, p) if usize::from(p) == k))
        });
        // CR 115.1d, 601.2c: a count X bounds neither way is an "any number" word's
        // one place, and only a run word holds its picks. Its place must be identifiable
        // by the engine (last place, or named by `read` or a 1-place `total`).
        let known = usize::from(c.start) + 1 == b.targets.len()
            || b.read.as_ref().is_some_and(|r| r.start == c.start)
            || b.totals.iter().any(|t| t.start == c.start && t.places == 1);
        let any =
            !c.max_x && !c.min_x && c.places == 1 && crate::routine::run_index(b) != 0 && known;
        if !ok || !(c.max_x || any) {
            return Err("compile:target count".into());
        }
        for i in lo..hi {
            m |= u16::from(c.max_x) << i | u16::from(c.min_x) << (8 + i);
        }
    }
    Ok(m)
}

/// Whether the word of count `c` takes exactly as many targets as a number `b` reads from the game.
fn exact(b: &Body, c: &gx_ir::effect::TargetCount) -> bool {
    c.min_x && !c.max_x && b.read.as_ref().is_some_and(|r| r.start == c.start)
}

/// The places of the run words of spell body `b` that need a target (CR 601.2c): one of exactly a number
/// read from the game, which is at least one, so the spell is not cast with none.
pub(super) fn needed(b: &Body) -> u16 {
    if crate::toggle::on("kicked-word-needs-none") {
        return 0;
    }
    let all = b.counts.iter().filter(|c| exact(b, c));
    all.fold(0, |m, c| m | 1 << c.start.min(15))
}

/// The total caps of body `b` (CR 601.2c; `Program::target_totals`): each row
/// sums or compares one characteristic over the word's targets, `places` in a row from
/// `start`, all of them `UpTo` places of one word, or over the one place of a run word, whose picks it is
/// about. A word of any number of targets that compare is a run word, or refuses.
pub fn totals(b: &Body) -> Result<Vec<gx_prog::spell::TargetTotal>, Refusal> {
    use gx_ir::effect::{TotalCap, TotalProp};
    use gx_prog::spell as sp;
    b.totals
        .iter()
        .map(|t| {
            let (lo, hi) = (
                usize::from(t.start),
                usize::from(t.start) + usize::from(t.places),
            );
            let word = b.targets.get(lo..hi).filter(|w| !w.is_empty() && hi <= 8);
            if !word.is_some_and(|w| w.iter().all(|t| matches!(t.kind, TargetKind::UpTo(..)))) {
                return Err("compile:target total".into());
            }
            // CR 601.2c: targets that compare with each other bound no number, so a word that fills
            // every place may have one more legal target; of different players there are only eight.
            let compared = matches!(t.cap, TotalCap::Apart | TotalCap::Alike);
            if compared && t.prop != TotalProp::Controller && usize::from(t.places) == MAX_TARGETS {
                return Err("compile:registers".into());
            }
            Ok(sp::TargetTotal {
                mask: (lo..hi).fold(0u8, |m, i| m | 1 << i),
                prop: match t.prop {
                    TotalProp::ManaValue => sp::TotalProp::ManaValue,
                    TotalProp::Power => sp::TotalProp::Power,
                    TotalProp::Toughness => sp::TotalProp::Toughness,
                    TotalProp::Name => sp::TotalProp::Name,
                    TotalProp::Controller => sp::TotalProp::Controller,
                },
                cap: match t.cap {
                    TotalCap::Fixed(n) => sp::TotalCap::Fixed(n),
                    TotalCap::X => sp::TotalCap::CastX,
                    TotalCap::Apart => sp::TotalCap::Apart,
                    TotalCap::Alike => sp::TotalCap::Alike,
                },
            })
        })
        .collect()
}

/// The rules over the targets `ts` of a spell or an ability with `modes` modes (side table
/// `PICK_RULES`): who chooses them (CR 601.2c, 603.3d). The targets of a mode, of a divided
/// amount, of an "up to" word and of a run word are chosen elsewhere, by the controller, and
/// refuse another chooser. Only a triggered ability has a player its event names; only a spell
/// or an activated ability keeps the opponent named, for the one target "they control". A target
/// chosen at random is no "up to" one, and [`super::parts`] refuses it for a spell, which no card has.
pub fn picks(
    b: &Body,
    ts: &[gx_prog::spell::Target],
    (modes, trigger): (u8, bool),
) -> Result<Option<gx_prog::side::PickRules>, Refusal> {
    use gx_prog::side::{PickRules, chooser};
    let theirs = (0u8..8)
        .zip(ts)
        .filter(|(_, t)| t.filter.reads_named_opponent())
        .fold(0u8, |m, (i, _)| m | 1 << i);
    let kept = !trigger
        && b.chooser
            .is_some_and(|c| c.places == theirs && theirs.count_ones() == 1);
    if theirs != 0 && !kept {
        return Err(crate::filter::NAMED_OPPONENT_SITE.into());
    }
    let Some(c) = b.chooser else {
        return Ok(None);
    };
    let plain = modes == 0
        && usize::from(c.places) < 1 << b.targets.len()
        && b.divided.is_none()
        && b.per_player.is_none()
        && b.read.is_none()
        && b.counts.is_empty()
        && (trigger || (mask(&b.targets) == 0 && b.totals.is_empty()));
    let chooser = match c.who {
        Chooser::Player(PlayerRef::EventSubject) if plain && trigger => chooser::EVENT_PLAYER,
        Chooser::AnOpponent if plain => chooser::AN_OPPONENT,
        Chooser::AtRandom if plain && mask(&b.targets) == 0 => chooser::AT_RANDOM,
        _ => return Err("engine:target chooser".into()),
    };
    Ok(Some(PickRules {
        chooser,
        places: c.places,
    }))
}

/// The target-count mask of an activated ability with cost legs `legs`: an X
/// bounds a word only when the activator announces it (CR 602.2b, 107.3a).
pub fn ability_counts(b: &Body, legs: &[gx_prog::spell::Leg]) -> Result<u16, Refusal> {
    let m = counts(b)?;
    if m != 0 && !legs.iter().any(super::parts::announces_x) {
        return Err("compile:target count without X cost".into());
    }
    Ok(m)
}

/// The up-to mask of target list `ts` (at most 8 targets; see the module).
pub fn mask(ts: &[Target]) -> u16 {
    let mut m = 0u16;
    for (i, t) in ts.iter().enumerate().take(8) {
        if let TargetKind::UpTo(_, k) = t.kind {
            m |= 1 << i;
            if k > 0 {
                m |= 1 << (8 + i);
            }
        }
    }
    m
}

fn accepts_player(k: TargetKind) -> bool {
    matches!(
        plain(k),
        TargetKind::Player
            | TargetKind::Any
            | TargetKind::GiftOnly(TargetBase::Player | TargetBase::Any)
            | TargetKind::KickedOnly(TargetBase::Player | TargetBase::Any)
            | TargetKind::UnkickedOnly(TargetBase::Player | TargetBase::Any)
            | TargetKind::UnpaidAltOnly(TargetBase::Player | TargetBase::Any)
            | TargetKind::PaidAltOnly(TargetBase::Player | TargetBase::Any)
    )
}

fn flatten_conjuncts(f: &Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::Any => {}
        Filter::AllOf(v) => v.iter().for_each(|x| flatten_conjuncts(x, out)),
        other => out.push(other.clone()),
    }
}

fn excl_target(f: &Filter) -> Option<u8> {
    if let Filter::Not(b) = f
        && let Filter::SameObject(ObjRef::Target(k)) = &**b
    {
        return Some(*k);
    }
    None
}

/// Promotes contiguous required pairwise-distinct words (`lo..hi`, `hi - lo >= 2`,
/// none `UpTo`) to continuation bits (`1 << (8 + i)`, low bit `0`, CR 115.3,
/// 601.2c) when the word exceeds `MAX_TARGET_REFS`, accepts players, is modal,
/// or overflows `MAX_ATOMS`.
pub(super) fn promote_fixed_distinct(
    ts: &[Target],
    in_modal: bool,
    atoms_overflow: impl Fn(&Target) -> bool,
) -> (Option<Vec<Target>>, u16) {
    let (n, mut out, mut extra, mut lo, mut parts) =
        (ts.len().min(8), None::<Vec<Target>>, 0u16, 0, Vec::new());
    while lo + 1 < n {
        if matches!(ts[lo].kind, TargetKind::UpTo(..)) {
            lo += 1;
            continue;
        }
        let mut hi = lo + 1;
        while hi < n && !matches!(ts[hi].kind, TargetKind::UpTo(..)) {
            parts.clear();
            flatten_conjuncts(&ts[hi].filter, &mut parts);
            if !(lo..hi).all(|k| parts.iter().any(|p| excl_target(p) == Some(k as u8))) {
                break;
            }
            hi += 1;
        }
        let promote = hi - lo >= 2
            && (in_modal
                || hi - lo > MAX_TARGET_REFS
                || ts[lo..hi].iter().any(|t| accepts_player(t.kind))
                || (lo + 1..hi).any(|i| atoms_overflow(&ts[i])));
        if promote {
            let buf = out.get_or_insert_with(|| ts.to_vec());
            for (i, slot) in buf.iter_mut().enumerate().take(hi).skip(lo + 1) {
                parts.clear();
                flatten_conjuncts(&slot.filter, &mut parts);
                parts
                    .retain(|p| !excl_target(p).is_some_and(|k| (lo..i).contains(&usize::from(k))));
                slot.filter = match parts.len() {
                    0 => Filter::Any,
                    1 => parts.swap_remove(0),
                    _ => Filter::AllOf(core::mem::take(&mut parts)),
                };
                extra |= 1 << (8 + i);
            }
            lo = hi;
        } else {
            lo += 1;
        }
    }
    (out, extra)
}

/// Whether `total` is the number the run word of `b` allows no more targets than: the announced X
/// or the number it reads from the game (CR 601.2c, 601.2d).
fn word_reads(b: &Body, total: &gx_ir::value::Value) -> bool {
    let by_x = *total == gx_ir::value::Value::X && b.counts.first().is_some_and(|c| c.max_x);
    crate::routine::run_index(b) != 0 && (by_x || b.read.as_ref().is_some_and(|r| r.max == *total))
}

/// The amount `b` divides among its targets at 601.2d (CR 601.2d): the
/// constant total of its divided word, at least one to each of its targets (those up to the
/// last optional one: what follows is of another word, `cast::modes::divided`);
/// 0 for a body with none. A total read as the spell is cast is the most targets its run word
/// allows ([`word_reads`]); read any other way, as over the places of a word that may name a
/// player, it refuses, and so do a share read with no division and a constant smaller than the
/// targets.
pub(super) fn divide(b: &gx_ir::effect::Body) -> Result<u16, crate::filter::Refusal> {
    use gx_ir::effect::TargetForm;
    use gx_ir::value::Value;
    let total = match &b.divided {
        None if crate::routine::targets::share_mask(&b.effects) == 0 => return Ok(0),
        None => return Err("compile:share without division".into()),
        Some(TargetForm::DividedUpTo { up_to, total, .. })
            if up_to == total && word_reads(b, total) =>
        {
            return Ok(gx_prog::spell::DIVIDE_WORD | gx_prog::spell::DIVIDE_AT_MOST);
        }
        Some(TargetForm::Divided {
            up_to: Value::Fixed(k),
            total,
            ..
        }) if (1..=8).contains(k) && word_reads(b, total) => {
            return Ok(gx_prog::spell::DIVIDE_READ | gx_prog::spell::DIVIDE_CAP | (*k as u16));
        }
        Some(TargetForm::Divided { up_to, total, .. })
            if up_to == total && word_reads(b, total) =>
        {
            return Ok(gx_prog::spell::DIVIDE_WORD);
        }
        Some(TargetForm::Divided {
            total: Value::Fixed(n),
            ..
        }) => u16::try_from(*n).ok(),
        Some(_) => None,
    };
    let optional = |t: &Target| matches!(t.kind, TargetKind::UpTo(..));
    let modal = b.effects.iter().any(|e| {
        matches!(
            e,
            gx_ir::effect::Effect::Modal(_)
                | gx_ir::effect::Effect::ModalPick(_)
                | gx_ir::effect::Effect::ModalWeighted(_)
        )
    });
    let word = match &b.divided {
        Some(TargetForm::Divided {
            up_to: Value::Fixed(u),
            ..
        }) if modal => usize::try_from(*u).unwrap_or(usize::MAX),
        _ => b
            .targets
            .iter()
            .rposition(optional)
            .map_or(b.targets.len(), |i| i + 1),
    };
    total
        .filter(|&n| n >= 1 && usize::from(n) >= word)
        .ok_or_else(|| "compile:divided total".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_ir::effect::{Effect, Players, Recipient, TargetCount, TargetForm, TargetRead};
    use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
    use gx_ir::value::Value;

    /// "`total` damage divided as you choose among any number of target creatures", its word
    /// bounded by X when `max_x`.
    fn body(total: Value, max_x: bool, read: Option<Value>) -> Body {
        let t = Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        };
        Body {
            targets: vec![t.clone()],
            effects: vec![Effect::Damage {
                to: Recipient::Objects(ObjSet::RunWord),
                amount: Value::Share(0),
            }],
            divided: Some(TargetForm::Divided {
                spec: t,
                up_to: total.clone(),
                total,
            }),
            counts: vec![TargetCount {
                start: 0,
                places: 1,
                min_x: false,
                max_x,
            }],
            read: read.map(|max| TargetRead {
                start: 0,
                places: 1,
                max,
            }),
            ..Default::default()
        }
    }

    /// CR 601.2c, 601.2d: the amount is read once, by the word it bounds; an amount the word does
    /// not read, or a word of places, refuses.
    #[test]
    fn a_total_read_at_cast_is_the_most_targets_its_word_allows() {
        let count = || Value::Count(Box::new(ObjSet::RunWord));
        let word = Ok(gx_prog::spell::DIVIDE_WORD);
        assert_eq!(divide(&body(Value::X, true, None)), word);
        assert_eq!(divide(&body(count(), false, Some(count()))), word);
        assert!(divide(&body(Value::X, false, None)).is_err());
        assert!(divide(&body(count(), true, None)).is_err());
        assert!(divide(&body(count(), false, Some(Value::Fixed(3)))).is_err());
        let mut places = body(Value::X, true, None);
        places.effects.clear();
        assert!(divide(&places).is_err());
    }
}
