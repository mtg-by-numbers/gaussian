//! `gx-compile::routine::acts`: the record that a player or an object did an act (CR 603.2).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `KeywordAct::Did(p, deed)` | `DESIGNATE p, #DESIGNATE_ACT, #kind` | 701.16a, 702.174c |
//! | the end of a discover | the same with its number: `MUL`, `ADD`, `DESIGNATE` | 701.57b |
//! | a die rolled (`dice`) | the same with its result | 706.1 |
//! | `KeywordAct::Evolve(n)` | `COUNT_COUNTERS` before and after `ADD_COUNTERS`; more than before: `DESIGNATE ctx.self, #DESIGNATE_ACT, #kind` | 702.100b |
//!
//! The one place that writes such a record, and that says which `act_kind` a deed is ([`kind_of`]).

use super::counter::PLUS_ONE;
use super::flow::{fill, hole};
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::ability::PlayerDeed;
use gx_ir::filter::PlayerRef;
use gx_ir::value::Value;
use gx_prog::enter::{DESIGNATE_ACT, acts};

/// The act of `deed`, or `None` for one that has an event of its own.
pub(crate) fn kind_of(deed: PlayerDeed) -> Option<u8> {
    Some(match deed {
        PlayerDeed::RollsDice => acts::ROLLED,
        PlayerDeed::SearchesLibrary => acts::SEARCHED,
        PlayerDeed::Discovers => acts::DISCOVERED,
        PlayerDeed::Investigates => acts::INVESTIGATED,
        PlayerDeed::WinsClash => acts::WON_CLASH,
        PlayerDeed::GivesGift => acts::GAVE_GIFT,
        PlayerDeed::ChoosesRingBearer => acts::CHOSE_BEARER,
        PlayerDeed::CollectsEvidence => acts::COLLECTED_EVIDENCE,
        PlayerDeed::Forages => acts::FORAGED,
        PlayerDeed::RollsToVisit => acts::ROLLED_TO_VISIT,
        PlayerDeed::OpensAttraction => acts::OPENED,
        PlayerDeed::ClaimsPrize => acts::CLAIMED,
        PlayerDeed::RingTempts
        | PlayerDeed::ManifestsDread
        | PlayerDeed::Proliferates
        | PlayerDeed::CompletesDungeon
        | PlayerDeed::Shuffles
        | PlayerDeed::WinsFlip
        | PlayerDeed::RollsADie
        | PlayerDeed::BecomesMonarch => return None,
    })
}

/// Records that `who`, a seat or an object, did the act `kind`.
pub(super) fn did(who: &str, kind: u8, t: &mut Text<'_>) {
    // Test-only wrong compile (CR 603.2): no trigger hears an act.
    if !crate::toggle::on("act-not-recorded") {
        t.lines
            .push(format!("DESIGNATE {who}, #{DESIGNATE_ACT}, #{kind}"));
    }
}

/// Records that `who` did the act `kind` with the amount in operand `n`; nothing for one that is dead.
pub(in crate::routine) fn did_with(
    who: &str,
    kind: u8,
    n: &str,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let v = t.reg()?;
    if n.starts_with('#') {
        t.lines.push(format!("LOAD r{v}, {n}"));
        t.lines.push(format!("MUL r{v}, r{v}, #256"));
    } else {
        t.lines.push(format!("MUL r{v}, {n}, #256"));
    }
    t.lines.push(format!("ADD r{v}, r{v}, #{kind}"));
    t.lines
        .push(format!("DESIGNATE {who}, #{DESIGNATE_ACT}, r{v}"));
    t.next = mark;
    Ok(())
}

/// `KeywordAct::Did`.
pub(super) fn line(p: &PlayerRef, deed: PlayerDeed, t: &mut Text<'_>) -> Result<(), Refusal> {
    let kind = kind_of(deed).ok_or("compile:record of an act with its own event")?;
    let who = super::player(p, t)?;
    did(&who, kind, t);
    Ok(())
}

/// `KeywordAct::Evolve(n)`: the source evolved when one or more counters were put on it (CR 702.100b).
pub(super) fn evolve(n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:evolve in a batch".into());
    }
    let n = super::amount(n, c, t)?;
    let mark = t.next;
    let (had, has) = (t.reg()?, t.reg()?);
    t.lines
        .push(format!("COUNT_COUNTERS r{had}, ctx.self, #{PLUS_ONE}"));
    t.lines
        .push(format!("ADD_COUNTERS ctx.self, #{PLUS_ONE}, {n}"));
    t.lines
        .push(format!("COUNT_COUNTERS r{has}, ctx.self, #{PLUS_ONE}"));
    t.lines.push(format!("LT r{had}, r{had}, r{has}"));
    let none = hole(t);
    did("ctx.self", acts::EVOLVED, t);
    let end = t.pc();
    // Test-only wrong compile (CR 702.100b): it evolves though no counter was put on it.
    let at = if crate::toggle::on("evolves-without-a-counter") {
        none + 1
    } else {
        end
    };
    fill(t, none, format!("JUMP_IF_NOT r{had}, #{at}"));
    t.next = mark;
    Ok(())
}
