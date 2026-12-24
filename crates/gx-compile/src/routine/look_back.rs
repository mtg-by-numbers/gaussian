//! `gx-compile::routine::look_back`: reads of what an earlier move of the same body did, kept
//! from the time of that move (CR 608.2i).
//!
//! "For each nonland card discarded this way" asks about cards the effect does nothing to: they
//! count although a later instruction of the effect moved them on (a draw replaced by dredge
//! takes one back to the hand, CR 702.52a). A read of the set register as that instruction runs
//! misses them: a card that moved is a new object (CR 400.7). So when an instruction that can
//! move cards ([`moves`]) comes between a move `k` and a read of it, the read's own ops run right
//! after the move, and the register they leave is the operand at the read:
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Count(MovedWhere(k, f))`, `Sum` or `Most` of a mill's or discard's `Moved(k)`, an instruction that can move cards between | the ops of `mill_this_way::count` or `fold`, right after effect `k`'s `MOVE_SET`; the read is their register | 608.2i |
//! | the same with nothing between that moves cards | the ops at the read, unchanged | 608.2c |
//! | an instruction that acts on `Moved(k)` or `MovedWhere(k, f)` | its loop over the set as it runs: a card that moved on is not found | 608.2i, 400.7j |
//!
//! `Count(Moved(k))` is the size of the set, which no later move changes, and a permanent's
//! `MovedBefore` reads its last-known image. A card a reveal or a draw left is not a move's
//! result here ([`leaves`]): "if you didn't put the card onto the battlefield" asks where it is now.
//! The body's own top level and each mode are covered; a move and its read both inside one
//! nested list keep the read where it stands (no supported card has an instruction between them).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::targets::{self, Seen};
use super::{Compiled, Text, amount};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;
use gx_ir::library::Library;
use gx_ir::value::Value;

/// The effect index whose moved cards `v` looks back at, and whether `v` reads a property of
/// each of them rather than how many pass a test.
fn looks_at(v: &Value) -> Option<(u8, bool)> {
    match v {
        Value::Count(s) => match &**s {
            ObjSet::MovedWhere(k, _) => Some((*k, false)),
            _ => None,
        },
        Value::Expr(e) => match &**e {
            Expr::Sum(_, ObjSet::Moved(k)) | Expr::Most(_, ObjSet::Moved(k)) => Some((*k, true)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether effect `e` moves cards to a zone and leaves them as the set a later read names.
fn leaves(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Discard(_)
            | Effect::Mill(..)
            | Effect::Move(..)
            | Effect::Destroy(_)
            | Effect::DestroyNoRegen(_)
            | Effect::Sacrifice { .. }
            | Effect::SacrificeN { .. }
    ) || matches!(e, Effect::Library(l) if matches!(**l, Library::ExileTop { .. }))
}

/// Whether effect `e` itself can move a card (a draw, by a replacement, any card): everything
/// but the instructions named here. A branch, a choice or a loop answers through its own
/// instructions, which the walk meets one by one.
fn moves(e: &Effect) -> bool {
    let still = matches!(
        e,
        Effect::If { .. }
            | Effect::May(_)
            | Effect::MayOnceEachTurn(_)
            | Effect::MayBy(..)
            | Effect::MayElse(_)
            | Effect::MayByElse(..)
            | Effect::ChooseOne(_)
            | Effect::ChooseAmong(_)
            | Effect::ForEachPlayer(_)
            | Effect::Intervening(_)
            | Effect::BindValue(..)
            | Effect::LoseLife(..)
            | Effect::AddCounters { .. }
            | Effect::RemoveCounters(..)
            | Effect::CreateTokens(_)
            | Effect::CreateTokensTapped(_)
            | Effect::Continuous(_)
            | Effect::Tap(_)
            | Effect::Untap(_)
            | Effect::Reveal(_)
    );
    let library = matches!(e, Effect::Library(l)
        if matches!(**l, Library::Shuffle(_) | Library::RevealTop { .. } | Library::RevealFound(_)));
    !still && !library
}

/// Notes, as the walk leaves effect `e`, that it can have moved cards.
pub(super) fn left(e: &Effect, seen: &mut Seen) {
    seen.stirred |= moves(e);
}

/// Notes the read `v` when an instruction that can move cards came before it.
pub(super) fn read(v: &Value, seen: &mut Seen) {
    if seen.stirred && looks_at(v).is_some() && !seen.late.contains(v) {
        seen.late.push(v.clone());
    }
}

/// Right after effect `i` of `list`: compiles each read of its moved cards that a later
/// instruction makes once cards can have moved again, and keeps the register (CR 608.2i).
pub(super) fn keep(
    list: &[Effect],
    i: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Test-only wrong compile (CR 608.2i): every read is made as its instruction runs, so a
    // card a later instruction moved on is not counted.
    if !t.this_way.read()
        || !list.get(i).is_some_and(leaves)
        || crate::toggle::on("this-way-read-after-later-moves")
    {
        return Ok(());
    }
    for v in targets::late_reads(list.get(i + 1..).unwrap_or(&[])) {
        let Some((k, property)) = looks_at(&v) else {
            continue;
        };
        // A property of a permanent is read as it last existed (`sacrifice::capture`).
        if usize::from(k) != i || (property && !t.this_way.is_milled(k)) {
            continue;
        }
        let r = amount(&v, c, t)?;
        let r = r.strip_prefix('r').and_then(|n| n.parse::<u8>().ok());
        let r = r.ok_or(super::sacrifice::THIS_WAY)?;
        t.this_way.kept.push((v, r));
        // The loop's own registers are dead; the kept one is under the floor.
        t.release(r, c);
    }
    Ok(())
}

/// The register holding the read `v`, when [`keep`] made it.
pub(super) fn kept(v: &Value, t: &Text<'_>) -> Option<String> {
    let k = t.this_way.kept.iter().find(|k| k.0 == *v)?;
    Some(format!("r{}", k.1))
}
