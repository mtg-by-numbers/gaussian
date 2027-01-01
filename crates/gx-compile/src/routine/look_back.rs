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
//! | `Count(Moved(k))`, the size of the set a move, or a reveal, left (CR 701.20b), an instruction that can move cards between | `COUNT_SET` right after effect `k`; the read is its register | 608.2i, 400.7 |
//! | `Count(MovedWhere(k, f))` of what a reveal left, `f` testing that the card is in the library | the ops at the read: a card put elsewhere since is not there (CR 701.20b) | 608.2c |
//! | any of these of the one top card of a library that was revealed | the ops at the read: once cast or moved it is another object | 400.7, 608.2c |
//! | the same with nothing between that moves cards | the ops at the read, unchanged | 608.2c |
//! | `Count(MovedWhere(k, f))` of the one permanent target `i` effect `k` moves, `f` testing more than a zone and not "card" | `TEST rR, #f, ri` right before the `MOVE_SET` (`f` without its zone); `COUNT_SET rN, sK, #0` and `MUL rR, rR, rN` right after it; the read is `rR` | 109.2, 608.2i, 614.1a |
//! | the same, `f` only subtypes | refuses `compile:this way set`: the release doesn't say whether the permanent or the card is meant | 111.6, 400.7 |
//! | the same of the permanents a sacrifice moves | `LOAD rN, #0`; `FOR_EACH_IN rO, sK, #end`; `TEST rT, #f, rO`; `ADD rN, rN, rT`; `NEXT` right before the `MOVE_SET`; the read is `rN` | 109.2, 608.2h, 701.21a |
//! | the same of the one permanent a player picks and moves | the loop of the row above before the `MOVE_SET`, the `COUNT_SET` and `MUL` of the target's row after it | 109.2, 608.2h |
//! | the same of several permanents another move takes | refuses `compile:this way set` unless the front end lowered it to `MovedBefore` | 109.2 |
//! | the same reads of a step done for each player ([`mover`]), whose cards moved as one batch | as above, right after that batch | 101.4, 608.2h |
//! | an instruction that acts on `Moved(k)` or `MovedWhere(k, f)` | its loop over the set as it runs: a card that moved on is not found | 608.2i, 400.7j |
//!
//! A card that moves again is a new object, in the set no more, so the size of a set shrinks as
//! well. A permanent's `MovedBefore` reads its last-known image. A card a reveal or a draw left is not a move's
//! result here ([`leaves`]): "if you didn't put the card onto the battlefield" asks where it is now.
//! The body's own top level and each mode are covered; a move and its read both inside one
//! nested list keep the read where it stands (no supported card has an instruction between them).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::targets::{self, Seen};
use super::{Compiled, Text, amount, filter_ref, results};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::{Effect, Target, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::library::Library;
use gx_ir::value::Value;

/// The effect index whose moved cards `v` looks back at, and whether `v` reads a property of
/// each of them rather than how many pass a test.
fn looks_at(v: &Value) -> Option<(u8, bool)> {
    match v {
        Value::Count(s) => results::read(s).map(|r| (r.k, false)),
        Value::Expr(e) => match &**e {
            Expr::Sum(_, s) | Expr::Most(_, s) => results::plain(s).map(|r| (r.k, true)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether effect `e` reveals cards that stay where they are as the set a later read names
/// (CR 701.20b): the set still lists them as the objects they were, so a card moved later is
/// no longer found there, and its size too is taken right after the reveal.
pub(super) fn reveals(e: &Effect) -> bool {
    match e {
        Effect::Library(l) => matches!(
            **l,
            Library::RevealMatching { .. }
                | Library::RevealTops { .. }
                | Library::RevealAtRandom { .. }
        ),
        Effect::ForEachPlayer(x) => matches!(
            &x.body[..],
            [Effect::If { cond: gx_ir::flow::Cond::Kept(p), then, otherwise }]
                if otherwise.is_empty()
                    && matches!(
                        &then[..],
                        [Effect::Library(l)] if matches!(&**l, Library::RevealTops { players: gx_ir::filter::PlayerSet::One(q), .. } if q == p)
                    )
        ),
        _ => false,
    }
}

/// Whether effect `e` reveals the one top card of a library: a later "it" is that card, and asks what it
/// is only while it is still the object that was revealed (CR 400.7, 608.2c).
fn one_card(e: &Effect) -> bool {
    matches!(e, Effect::Library(l) if super::reveal_set::is_top_card(l))
}

/// The instruction of `e` that moves the cards: `e` itself, or the one a step done for each
/// player makes, whose cards move as one batch (`players::gather`, CR 101.4).
fn mover(e: &Effect) -> &Effect {
    let Effect::ForEachPlayer(x) = e else {
        return e;
    };
    // Test-only wrong compile (CR 608.2h): the counts are made after the later draws.
    if crate::toggle::on("per-player-kinds-read-late") {
        return e;
    }
    let mut list = &x.body[..];
    loop {
        match list {
            [one] if super::sacrifice::counted_pick(one).is_some() => return one,
            [Effect::MayBy(_, v)] => list = v,
            [
                Effect::If {
                    then, otherwise, ..
                },
            ] if otherwise.is_empty() => list = then,
            [one] => return one,
            _ => return e,
        }
    }
}

/// Whether effect `e` moves cards to a zone and leaves them as the set a later read names.
fn leaves(e: &Effect) -> bool {
    let e = mover(e);
    super::sacrifice::counted_pick(e).is_some()
        || matches!(
            e,
            Effect::Discard(_)
                | Effect::Mill(..)
                | Effect::Move(..)
                | Effect::ChooseMove { .. }
                | Effect::Destroy(_)
                | Effect::DestroyNoRegen(_)
                | Effect::Sacrifice { .. }
                | Effect::SacrificeN { .. }
        )
        || matches!(e, Effect::Library(l) if matches!(**l, Library::ExileTop { .. } | Library::ExileTopFaceDown { .. }))
        || (reveals(e) && (!one_card(e) || crate::toggle::on("shown-in-library-read-early")))
}

/// Whether the moving effect `e` ([`leaves`]) moves permanents only.
fn moves_permanents(e: &Effect, t: &Text<'_>) -> bool {
    let e = mover(e);
    super::sacrifice::counted_pick(e).is_some()
        || match e {
            Effect::Move(s, _) => permanents(s, t.targets),
            Effect::ChooseMove { .. }
            | Effect::Destroy(_)
            | Effect::DestroyNoRegen(_)
            | Effect::Sacrifice { .. }
            | Effect::SacrificeN { .. } => true,
            _ => false,
        }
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
            | Effect::ChooseAmongBy(..)
            | Effect::ForEachPlayer(_)
            | Effect::ForEachObject(_)
            | Effect::Intervening(_)
            | Effect::BindValue(..)
            | Effect::LoseLife(..)
            | Effect::AddCounters { .. }
            | Effect::RemoveCounters(..)
            | Effect::CreateTokens(_)
            | Effect::Continuous(_)
            | Effect::Tap(_)
            | Effect::Untap(_)
            | Effect::Reveal(_)
    );
    let library = matches!(e, Effect::Library(l)
        if matches!(**l, Library::Shuffle(_) | Library::RevealFound(_)));
    !still && !library && !reveals(e)
}

/// Notes, as the walk leaves effect `e`, that it can have moved cards.
pub(super) fn left(e: &Effect, seen: &mut Seen) {
    seen.stirred |= moves(e);
}

/// Notes the read `v` when an instruction that can move cards came before it.
pub(super) fn read(v: &Value, seen: &mut Seen) {
    if looks_at(v).is_none() {
        return;
    }
    match seen.back.iter_mut().find(|b| b.0 == *v) {
        Some(b) => b.1 |= seen.stirred,
        None => seen.back.push((v.clone(), seen.stirred)),
    }
}

/// The test a count `v` of effect `k`'s moved objects makes of a permanent: its filter without
/// the zone the move went to. `None` when it tests nothing else, or says "card" (CR 109.2).
fn permanent_test(v: &Value, k: usize) -> Option<Filter> {
    let Value::Count(s) = v else {
        return None;
    };
    let r = results::read(s)?;
    let f = r.filter?;
    let mut tests = Vec::new();
    flatten(f, &mut tests);
    tests.retain(|x| !matches!(x, Filter::Zone(_)));
    if usize::from(r.k) != k || tests.is_empty() || tests.contains(&Filter::Card) {
        return None;
    }
    Some(Filter::AllOf(tests))
}

/// Whether the count `v` tests subtypes and names no zone.
fn subtypes_alone(v: &Value) -> bool {
    let mut tests = Vec::new();
    if let Value::Count(s) = v
        && let Some(f) = results::read(s).and_then(|r| r.filter)
    {
        flatten(f, &mut tests);
    }
    !tests.is_empty() && tests.iter().all(|x| matches!(x, Filter::Subtype(_)))
}

/// The conjuncts of `f`.
fn flatten(f: &Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::AllOf(v) => v.iter().for_each(|x| flatten(x, out)),
        x => out.push(x.clone()),
    }
}

/// Whether target `i` is a permanent.
fn permanent_target(i: u8, targets: &[Target]) -> bool {
    const HERE: TargetBase = TargetBase::Object(Zone::Battlefield);
    targets.get(usize::from(i)).is_some_and(|x| {
        matches!(
            x.kind,
            TargetKind::Object(Zone::Battlefield)
                | TargetKind::GiftOnly(HERE)
                | TargetKind::KickedOnly(HERE)
                | TargetKind::UnkickedOnly(HERE)
                | TargetKind::UpTo(HERE, _)
                | TargetKind::UnpaidAltOnly(HERE)
                | TargetKind::PaidAltOnly(HERE)
        )
    })
}

/// Whether every object of `s` is a permanent.
pub(super) fn permanents(s: &ObjSet, targets: &[Target]) -> bool {
    match s {
        ObjSet::One(ObjRef::Target(i)) => permanent_target(*i, targets),
        ObjSet::Zone { zone, .. } => *zone == Zone::Battlefield,
        ObjSet::Union(v) => v.iter().all(|x| permanents(x, targets)),
        ObjSet::ChosenUpTo(x) => permanents(&x.set, targets),
        _ => false,
    }
}

/// Whether the reads of a move of permanents test the card where it went. Test-only wrong
/// compiles: "a Pirate was exiled" asks about the card in exile (CR 109.2, 608.2i), or every
/// read is made as its own instruction runs.
fn tests_the_card() -> bool {
    crate::toggle::on("moved-permanent-tested-as-card")
        || crate::toggle::on("this-way-read-after-later-moves")
}

/// Right before the move of `s` by the effect being compiled: tests the one permanent it moves
/// for each later count that describes it ([`permanent_test`]), as it last existed on the
/// battlefield (CR 109.2, 608.2i). The registers go to [`arrived`].
pub(super) fn before(
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Vec<(Value, u8)>, Refusal> {
    let ObjSet::One(ObjRef::Target(i)) = s else {
        return Ok(Vec::new());
    };
    if tests_the_card() || !permanent_target(*i, t.targets) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for v in t.this_way.reads_back.clone() {
        if let Some(f) = permanent_test(&v, t.this_way.at) {
            // A subtype with no zone may be asked of the permanent or of the card it became (CR 109.2,
            // 111.6, 400.7): the release writes both the same.
            if subtypes_alone(&v) {
                return Err(results::THIS_WAY.into());
            }
            let f = filter_ref(c, &f, t)?;
            let r = t.reg()?;
            t.lines.push(format!("TEST r{r}, {f}, r{i}"));
            out.push((v, r));
        }
    }
    Ok(out)
}

/// Right before the sacrifice of set register `s` by the effect being compiled: counts, for each
/// later read that describes the permanents ([`permanent_test`]), those that pass its test as
/// they last existed on the battlefield (CR 109.2, 608.2h). A permanent a replacement sent
/// elsewhere was sacrificed all the same (CR 701.21a), so nothing is asked after the move.
pub(super) fn sacrificed(s: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let counts = picked(s, c, t)?;
    t.this_way.kept.extend(counts);
    Ok(())
}

/// Right before the move of the permanents in set register `s` by the effect being compiled: the
/// counts [`sacrificed`] keeps, for the caller to keep. Of one permanent that a move takes they go
/// to [`arrived`].
pub(super) fn picked(
    s: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Vec<(Value, u8)>, Refusal> {
    let mut out = Vec::new();
    if tests_the_card() {
        return Ok(out);
    }
    for v in t.this_way.reads_back.clone() {
        let Some((k, _)) = looks_at(&v) else {
            continue;
        };
        let k = usize::from(k);
        let (Some(skips), Some(f)) = (t.this_way.moving(k, &t.lines), permanent_test(&v, k)) else {
            continue;
        };
        let n = super::results::count_reg(skips, t)?;
        t.lines.push(format!("LOAD r{n}, #0"));
        let mark = t.next;
        let f = filter_ref(c, &f, t)?;
        let (o, r) = (t.reg()?, t.reg()?);
        let head = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("TEST r{r}, {f}, r{o}"));
        t.lines.push(format!("ADD r{n}, r{n}, r{r}"));
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(head) {
            *l = format!("FOR_EACH_IN r{o}, s{s}, #{end}");
        }
        c.regs = c.regs.max(t.next);
        t.next = mark;
        out.push((v, n));
    }
    Ok(out)
}

/// Right after that move left its set in register `set`: a permanent that did not arrive (a
/// replacement sent it elsewhere, CR 614.1a) was not moved this way.
pub(super) fn arrived(tested: Vec<(Value, u8)>, set: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    for (v, r) in tested {
        let n = t.reg()?;
        t.lines.push(format!("COUNT_SET r{n}, s{set}, #0"));
        t.lines.push(format!("MUL r{r}, r{r}, r{n}"));
        t.next = n;
        t.this_way.kept.push((v, r));
    }
    Ok(())
}

/// Whether `v` counts the cards `e` revealed that are in the library: a revealed card stays
/// there (CR 701.20b) until something moves it, so this asks where it is as the read's
/// instruction runs.
fn asks_if_there(e: &Effect, v: &Value) -> bool {
    let (true, Value::Count(s)) = (reveals(e), v) else {
        return false;
    };
    !crate::toggle::on("shown-in-library-read-early")
        && results::read(s).is_some_and(|r| in_zone(&r, Zone::Library))
}

/// Whether the moved cards `r` are tested for being in `zone`.
fn in_zone(r: &results::Read<'_>, zone: Zone) -> bool {
    let mut tests = Vec::new();
    if let Some(f) = r.filter {
        flatten(f, &mut tests);
    }
    tests.contains(&Filter::Zone(zone))
}

/// Whether a later read asks for the spells the effect being compiled cast (CR 601.2a). The effects of
/// one branch share an index, so a read of the cards themselves names the instruction that moved them.
pub(super) fn casts_read(t: &Text<'_>) -> bool {
    let of = |s: &ObjSet| {
        results::read(s)
            .is_some_and(|r| usize::from(r.k) == t.this_way.at && in_zone(&r, Zone::Stack))
    };
    t.this_way.reads_back.iter().any(|v| match v {
        Value::Count(s) => of(s),
        Value::Expr(e) => matches!(&**e, Expr::Sum(_, s) | Expr::Most(_, s) if of(s)),
        _ => false,
    })
}

/// Wrong compile (scenario mutant, CR 608.2i): the size `v` of a set is read as its instruction
/// runs, so only the cards that have not moved on since are counted.
fn size_read_late(v: &Value) -> bool {
    crate::toggle::on("shown-count-read-late")
        && matches!(v, Value::Count(s) if results::plain(s).is_some())
}

/// Whether a property fold over effect `k` can be captured right after `e` (milled or revealed).
fn fold_early(k: u8, e: &Effect, t: &Text<'_>) -> bool {
    results::facts(k, t) & results::fact::MILLED != 0 || reveals(e)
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
    let Some(e) = list.get(i).filter(|e| leaves(e)) else {
        return Ok(());
    };
    if !t.this_way.read() || crate::toggle::on("this-way-read-after-later-moves") {
        return Ok(());
    }
    let described = !tests_the_card() && moves_permanents(e, t);
    for (v, late) in targets::reads_back(list.get(i + 1..).unwrap_or(&[])) {
        let Some((k, property)) = looks_at(&v) else {
            continue;
        };
        if kept(&v, t).is_some() {
            continue;
        }
        // No op tests several permanents, each as it last existed, for this filter and counts
        // the ones that arrived: the card in its new zone is not what the text describes.
        if described && permanent_test(&v, i).is_some() {
            return Err(super::sacrifice::THIS_WAY.into());
        }
        if !late || size_read_late(&v) || asks_if_there(e, &v) {
            continue;
        }
        // A property of a permanent is read as it last existed (`sacrifice::capture`).
        if usize::from(k) != i || (property && !fold_early(k, e, t)) {
            continue;
        }
        // A read by player is made for one seat at a time, so no register here holds it. In
        // the loop's own pass it comes before that seat's cards move on.
        if format!("{v:?}").contains("Bound(") {
            if matches!(e, Effect::ForEachPlayer(_))
                && moved_first(list.get(i + 1..).unwrap_or(&[]), &format!("{v:?}"))
            {
                return Err("engine:loop read after later moves".into());
            }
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

/// Whether an instruction that can move cards comes before the first one of `list` that makes
/// the read whose debug text is `v`, in the list itself or in a loop's body.
fn moved_first(list: &[Effect], v: &str) -> bool {
    let Some(j) = list.iter().position(|e| format!("{e:?}").contains(v)) else {
        return false;
    };
    targets::stirs(&list[..j])
        || matches!(&list[j], Effect::ForEachPlayer(x) if moved_first(&x.body, v))
}

/// The register holding the read `v`, when [`keep`] made it.
pub(super) fn kept(v: &Value, t: &Text<'_>) -> Option<String> {
    let k = t.this_way.kept.iter().find(|k| k.0 == *v)?;
    Some(format!("r{}", k.1))
}
