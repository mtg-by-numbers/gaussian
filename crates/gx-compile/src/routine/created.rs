//! `gx-compile::routine::created`: the objects a token-making instruction just
//! made, read by the next instruction ("create a 0/0 Fractal token, put X
//! +1/+1 counters on it"; "create three tokens, they gain haste until end of
//! turn"; CR 111.1, 608.2c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | a `CreateTokens` the next instruction reads as `Created(_)` | `COLLECT_NEXT s0` ahead of its creation ops | 111.1 |
//! | a `Library::Put` of a zone set onto the battlefield the next instruction reads as `Created(_)` | `COLLECT_NEXT s0` ahead of its put loop: the objects that arrived | 400.7, 608.2c |
//! | a `Library::PutAttacking` of any set the next instruction reads as `Created(_)` | the same, the attack of what arrived after it | 508.4, 608.2c |
//! | `AddCounters { on: Created(_) }` and every other per-object instruction | `BATCH_OPEN`; `FOR_EACH_IN r, s0, #end`; the op on `r`; `NEXT`; `BATCH_CLOSE` | 608.2c |
//! | tokens a face makes that another ability of it asks for as "created with this" | `COLLECT_NEXT s0`, the creation, `FOR_EACH_IN r, s0`: `LINK r, CREATED_WITH_LINK` | 607.2c |
//! | `If` on the count of `Created(_)` ("if you can't") | `COUNT_SET r, s0` | 608.2c |
//! | an act on `Without(set, Created(_))` | `SET_OP sR, sR, #0`; `FOR_EACH_OBJ` of the set: `SET_ADD sR`; `SET_OP sR, s0, #3`; the loop over `sR` | 608.2c |
//! | `Continuous { on: Objects(Created(_)) }` | `ADD_EFFECT #part\|SET_SCOPE` over `s0` as it is (CR 611.2c) | 611.2c |
//! | `Continuous` on, or the count of, `CreatedWhere(_, f)` | `SET_OP sR, sR, #0`; `FOR_EACH_IN r, s0`: `TEST` of `f`, `SET_ADD sR`; then as above over `sR` | 608.2c, 611.2c |
//!
//! A loop over players or objects whose passes only make tokens is one creation (`loop_makes`), read the same way.
//!
//! A reader may stand in an arm of an `If` or in what a clash's winner does.
//!
//! `s0` collects the creation batch, as for a fight (`routine::fight`); a move
//! before it that a later line reads is kept in another register (`reserve`). Only
//! the instruction right after one `CreateTokens` of the same list reads it,
//! and only when nothing between wrote `s0`; any other shape keeps the
//! refusal `compile:one object as a set`.

use gx_ir::effect::{AttachHost, CopyTo, Effect, KeywordAct, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet};

use super::{Compiled, Text};
use crate::filter::Refusal;

/// The refusal for a `Created` set this module cannot read.
const AS_SET: &str = "compile:one object as a set";

/// The key a put onto the battlefield has among the creation lines of a collect.
const PUT: &str = "put";

/// The collect line a `CreateTokens` read by its next instruction gets.
const COLLECT: &str = "COLLECT_NEXT s0";

/// The clear line a `Manifest` read by its next instruction gets (each `MANIFEST` adds its result to `s0`).
const CLEAR_S0: &str = "SET_OP s0, s0, #0";

/// Whether any instruction of `list` reads a `Created` set.
pub(super) fn any_reads(list: &[Effect]) -> bool {
    list.iter().any(reads)
}

/// Whether `s` is what an earlier instruction created, or a set without it.
fn of_created(s: &ObjSet) -> bool {
    match s {
        ObjSet::Without(_, those) => matches!(**those, ObjSet::Created(_)),
        s => matches!(s, ObjSet::Created(_) | ObjSet::CreatedWhere(..)),
    }
}

/// Whether `e` reads the objects an earlier instruction created.
fn reads(e: &Effect) -> bool {
    match e {
        Effect::AddCounters { on, .. }
        | Effect::RemoveCounters(on, ..)
        | Effect::Tap(on)
        | Effect::Untap(on)
        | Effect::Destroy(on)
        | Effect::DestroyNoRegen(on)
        | Effect::Regenerate(on)
        | Effect::RemoveDamage(on)
        | Effect::CantBeRegenerated(on)
        | Effect::Move(on, _) => of_created(on),
        Effect::Continuous(x) => matches!(
            x.on,
            Recipient::Objects(ObjSet::Created(_) | ObjSet::CreatedWhere(..))
        ),
        Effect::DelayedTrigger(d) => {
            matches!(d.hold, Some(ObjSet::Created(_)))
                || matches!(d.subject, Some(gx_ir::ability::Followed::Created(_)))
        }
        Effect::ForEachObject(x) => of_created(&x.set),
        Effect::AttachToChosen { set, .. } => matches!(set, ObjSet::Created(_)),
        // CR 608.2c: an instruction made only under a condition reads them too
        // ("if this spell was cast from a graveyard, put a +1/+1 counter on it").
        // Its condition may count them: "if no creature entered this way".
        Effect::If {
            then,
            otherwise,
            cond,
        } => arm_reads(then) || arm_reads(otherwise) || counts(cond),
        // CR 608.2d: "put your choice of a flying or a reach counter on it".
        Effect::ChooseAmong(lists) => lists.iter().any(|l| arm_reads(l)),
        // CR 707.10d: "copy that spell. The copy targets that token".
        Effect::CopySpellTo(x) => matches!(&x.to, CopyTo::Each(ObjSet::Created(_))),
        Effect::KeywordAct(a) => match &**a {
            KeywordAct::Suspect(s)
            | KeywordAct::AttachChosen {
                host: AttachHost::Each(s) | AttachHost::Among(s),
                ..
            } => matches!(s, ObjSet::Created(_)),
            KeywordAct::Clash { won, lost, .. } => arm_reads(won) || arm_reads(lost),
            _ => false,
        },
        // "You may attach an Equipment you control to it": one pick list for each.
        Effect::May(l) => match &l[..] {
            [e @ Effect::AttachToChosen { .. }] => reads(e),
            [e @ Effect::KeywordAct(a)] => {
                matches!(**a, KeywordAct::AttachChosen { .. }) && reads(e)
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether `c` compares the number of objects an earlier instruction created.
fn counts(c: &gx_ir::flow::Cond) -> bool {
    use gx_ir::{flow::Cond, value::Value};
    // CR 608.2c: "if the token is an Aura" counts those of them that pass.
    matches!(c, Cond::Compare(Value::Count(s), ..) if matches!(**s, ObjSet::Created(_) | ObjSet::CreatedWhere(..)))
}

/// Whether the arm `list` reads what was created before it, ahead of a creation of its own.
fn arm_reads(list: &[Effect]) -> bool {
    list.iter().take_while(|e| !is_creation(e)).any(reads)
}

fn is_creation(e: &Effect) -> bool {
    use gx_ir::library::{Chosen, Dest, Library};
    // CR 400.7, 608.2c: cards a player chooses to put onto the battlefield
    // make new objects.
    if let Effect::ChooseCards(c) = e {
        return c.to.is_none();
    }
    // CR 508.4: so does whatever is put onto the battlefield attacking, a kept pick too.
    if matches!(e, Effect::Library(l) if matches!(**l, Library::PutAttacking { from: Chosen::Set(_), .. }))
    {
        return true;
    }
    // CR 400.7, 608.2c: a zone set (or the cards an exile left in exile) put
    // onto the battlefield makes new objects.
    if let Effect::Library(l) = e {
        return matches!(
            &**l,
            Library::Put {
                from: Chosen::Set(s),
                to: Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_),
                ..
            } if matches!(
                s,
                ObjSet::Zone { .. }
                    | ObjSet::Held
                    | ObjSet::One(ObjRef::Target(_))
                    | ObjSet::Union(_)
                    | ObjSet::RunWord
            ) || super::results::read(s).is_some_and(|r| r.filter.is_some())
        );
    }
    if is_manifest(e) {
        return true;
    }
    makes_tokens(e)
}

/// Whether `e` manifests, cloaks or manifests dread (CR 701.40a, 701.58a, 701.62a).
pub(super) fn is_manifest(e: &Effect) -> bool {
    matches!(e, Effect::KeywordAct(k) if matches!(**k, KeywordAct::Manifest { .. }))
}

/// Emits the collection opener for top-level effect `i` (either `SET_OP s0, s0, #0` for a
/// collected manifest or `COLLECT_NEXT s0` for any other collected creation) and returns whether
/// `t.collect_manifest` should be armed while compiling `i`.
pub(super) fn open_top(effects: &[Effect], i: usize, e: &Effect, t: &mut Text<'_>) -> bool {
    let manifest = collects(effects, i) && is_manifest(e);
    if super::fight::collects(effects, i) || collects(effects, i) {
        let line = if manifest { CLEAR_S0 } else { COLLECT };
        t.lines.push(line.into());
    }
    manifest
}

/// Runs `f` with `t.collect_manifest` set to `arm`, restoring it on exit.
pub(super) fn with_manifest<R>(
    t: &mut Text<'_>,
    arm: bool,
    f: impl FnOnce(&mut Text<'_>) -> R,
) -> R {
    let prev = core::mem::replace(&mut t.collect_manifest, arm);
    let out = f(t);
    t.collect_manifest = prev;
    out
}

/// Whether `e` is one creation of tokens (CR 111.1).
fn makes_tokens(e: &Effect) -> bool {
    matches!(
        e,
        Effect::CreateTokens(_)
            | Effect::CreateTokensSized(..)
            | Effect::TokensEnter(_)
            | Effect::CreateTokenCopies(_)
            | Effect::CreateTokenCopiesEach(_)
            | Effect::Populate(_)
    )
}

/// Whether `e` is a loop whose every pass makes tokens and does nothing else but say how they enter: one batch of
/// all the passes' tokens (CR 608.2f), which its body doesn't read.
fn loop_makes(e: &Effect) -> bool {
    let body = match e {
        Effect::ForEachPlayer(x) => &x.body,
        Effect::ForEachObject(x) => &x.body,
        _ => return false,
    };
    body.first().is_some_and(is_creation)
        && (1..body.len()).all(|i| super::entering::follows(body, i))
}

/// Whether the tokens effect `i` of `list` makes are linked to the ability's source, which another ability of the
/// face asks for (CR 607.2c).
fn links(list: &[Effect], i: usize) -> bool {
    let makes = |e: &Effect| match e {
        Effect::ForEachPlayer(x) => loop_makes(e) && makes_tokens(&x.body[0]),
        Effect::ForEachObject(x) => loop_makes(e) && makes_tokens(&x.body[0]),
        e => makes_tokens(e),
    };
    super::linked::links_created() && list.get(i).is_some_and(makes)
}

/// Links what effect `i` of `list` just collected ([`links`]).
pub(super) fn link(list: &[Effect], i: usize, t: &mut Text<'_>) -> Result<(), Refusal> {
    if links(list, i) {
        super::linked::created(0, t)?;
    }
    Ok(())
}

/// Refuses a creation of a face whose tokens are linked that no line links (CR 607.2c): the ability that asks for
/// them would find too few.
pub(super) fn all_linked(lines: &[String]) -> Result<(), Refusal> {
    let row = format!(", #{}", gx_prog::enter::CREATED_WITH_LINK);
    let mut open = false;
    for l in lines.iter().filter(|_| super::linked::links_created()) {
        if l.starts_with("LINK ") && l.ends_with(&row) {
            open = false;
        } else if open && l == COLLECT {
            break;
        } else {
            open |= l.starts_with("CREATE_TOKEN");
        }
    }
    if open {
        return Err("engine:a token created with the source by another way".into());
    }
    Ok(())
}

/// Whether what effect `i` of `list` makes is collected: it is read later in the list, or linked to the source.
pub(super) fn collects(list: &[Effect], i: usize) -> bool {
    links(list, i) || read_later(list, i)
}

/// Whether effect `i` of `list` is a token creation read before any second creation (CR 111.1).
pub(super) fn read_later(list: &[Effect], i: usize) -> bool {
    if list.get(i).is_some_and(loop_makes) {
        let made = |e: &&Effect| is_creation(e) || loop_makes(e);
        return list.iter().filter(made).count() == 1 && any_reads(&list[i + 1..]);
    }
    list.get(i).is_some_and(is_creation)
        && !list[..i].iter().any(is_creation)
        && list[i + 1..]
            .iter()
            .take_while(|e| !is_creation(e))
            .any(reads)
}

/// Names `s0` ahead of a collect that follows an earlier instruction of
/// `list`, so that instruction's own set register is another one
/// (`sacrifice::free_set`): `COLLECT_NEXT s0` empties its register, and a
/// destroy a choice reads (CR 608.2c) would lose its set. The same for any
/// collected creation after a move a later line reads.
pub(super) fn reserve(list: &[Effect], t: &mut Text<'_>) {
    let later = |j: usize| {
        j > 0
            && ((matches!(list[j], Effect::ChooseCards(_) | Effect::Library(_))
                && collects(list, j))
                // CR 608.2c: a move a later line reads keeps its set past a
                // collected creation ("exile all creatures, then make a
                // token with a counter for each creature exiled this way").
                || (collects(list, j) && t.this_way.reads_before(j))
                || matches!(&list[j], Effect::ForEachPlayer(x)
                    if (0..x.body.len()).any(|i| collects(&x.body, i))))
    };
    if (1..list.len()).any(later) {
        t.lines.push("SET_OP s0, s0, #0".into());
    }
}

/// Compiles the instructions of `list` in order, each `CreateTokens` the next
/// one reads collecting its objects first ([`collects`]), releasing scratch
/// registers after each instruction.
pub(super) fn lines(list: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    each(list, false, c, t)
}

/// [`lines`] for one mode's effects: each is the effect `i` of its mode, the
/// index a `Moved(i)` read in the mode names (CR 700.2a, 608.2c).
pub(super) fn mode_lines(
    list: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    each(list, true, c, t)
}

/// Whether an `If` on `cond` holds the texts of a spell's branches: each arm is a
/// body whose reads name its own effects.
pub(super) fn own_index(cond: &gx_ir::flow::Cond) -> bool {
    use gx_ir::flow::Cond;
    matches!(
        cond,
        Cond::GiftPromised | Cond::Kicked | Cond::AltCostPaid(_)
    )
}

/// [`lines`] for one `If` arm; for a top-level spell branch (`Gift` / `Kicker`,
/// CR 702.174a, 702.33a, 702.96a) with no outer moves, gives the arm its own moved-set
/// state so a delayed return or held move inside it names its own effect `i`.
pub(super) fn branch_lines(
    cond: &gx_ir::flow::Cond,
    list: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let branch = own_index(cond);
    if !branch || t.this_way.has_moves() {
        return lines(list, c, t);
    }
    let body = gx_ir::effect::Body {
        effects: list.to_vec(),
        ..gx_ir::effect::Body::default()
    };
    let new = super::results::ThisWay::new(&body, t.targets, t.this_way.is_apart());
    let outer = core::mem::replace(&mut t.this_way, new);
    // CR 608.2c, 702.33d: "this way" in the text of an arm names a step of that arm, as in a mode.
    let own = super::arith::Performed::of_mode(&body, &t.performed);
    let amounts = core::mem::replace(&mut t.performed, own);
    let done = mode_lines(list, c, t);
    t.performed = amounts;
    t.this_way = outer;
    done
}

fn each(list: &[Effect], indexed: bool, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    // CR 608.2c, 700.2a: a mode's `Affected(k)` names an effect of that mode.
    let outer = core::mem::take(&mut t.affected);
    let kept = if indexed {
        super::affected::plan(list)?
    } else {
        super::affected::arm(list, t.this_way.at)?
    };
    // CR 608.2c: "if you drew no card this way" beside the draw, in the same arm.
    let measured = if indexed {
        None
    } else {
        t.performed.arm(list, t.this_way.at)?
    };
    let list = kept.as_ref().map_or(list, |p| &p.list[..]);
    if !indexed {
        t.affected.clone_from(&outer);
    }
    reserve(list, t);
    for i in 0..list.len() {
        if indexed {
            t.this_way.begin(i, t.lines.len());
        }
        let manifest_collect = collects(list, i) && is_manifest(&list[i]);
        if collects(list, i) {
            let line = if manifest_collect { CLEAR_S0 } else { COLLECT };
            t.lines.push(line.into());
        }
        super::affected::gather(kept.as_ref(), i, c, t)?;
        let prev_manifest = core::mem::replace(&mut t.collect_manifest, manifest_collect);
        let res = step(list, i, indexed, measured, c, t);
        t.collect_manifest = prev_manifest;
        res?;
        link(list, i, t)?;
        t.release(mark, c);
        if indexed {
            super::look_back::keep(list, i, c, t)?;
            super::results::set_apart(t)?;
        }
    }
    t.affected = outer;
    if measured.is_some() {
        t.performed.close_arm();
    }
    Ok(())
}

/// Compiles effect `i` of `list`, between the readings of what it does when a later one asks for it:
/// in an arm the one effect `measured`, in a mode each that a read of the mode names (CR 608.2c).
fn step(
    list: &[Effect],
    i: usize,
    indexed: bool,
    measured: Option<usize>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let open = if measured == Some(i) {
        Some(super::arith::performed_open(&list[i], c, t)?)
    } else if indexed && t.performed.is_mode() {
        super::arith::performed_before(&list[i], i, c, t)?
    } else {
        None
    };
    super::reflexive::step(list, i, c, t)?;
    if let Some(regs) = open {
        let at = if indexed { i } else { t.this_way.at };
        super::arith::performed_after(&list[i], at, regs, c, t)?;
    }
    Ok(())
}

/// The creation key of a line's operands: its second one.
fn key(r: &str) -> Option<&str> {
    r.split(", ").nth(1)
}

/// Whether a `Created` recipient's effect is made: refuses a doubling and
/// anything [`ready`] refuses. Wrong compile (CR 611.2c): the effect is
/// skipped, so it applies to none.
pub(crate) fn gate(doubles: bool, t: &Text<'_>) -> Result<bool, Refusal> {
    if doubles {
        return Err("engine:effect double created".into());
    }
    ready(t)?;
    Ok(!crate::toggle::on("created-effect-skipped"))
}

/// The set register that holds the objects just created that pass `f` as they are now (CR 608.2c).
pub(crate) fn passing(f: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    ready(t)?;
    // Wrong compile (scenario mutant, CR 608.2h): each object created passes.
    if crate::toggle::on("created-test-ignored") {
        return Ok(0);
    }
    let reg = super::sacrifice::free_set(t, "created")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let mark = t.next;
    super::mill_this_way::each_in(0, Some(f), false, c, t, |o, lines| {
        lines.push(format!("SET_ADD s{reg}, {o}, #0"));
    })?;
    t.release(mark, c);
    Ok(reg)
}

/// The routine's lines ahead of its first instruction: the counts of a moved
/// target ([`super::counters_on::pre_count`]) and the history tests of one
/// ([`super::counters_on::pre_test`]), then [`reserve`].
pub(super) fn prologue(
    b: &gx_ir::effect::Body,
    c: &mut super::Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    super::counters_on::pre_count(t)?;
    super::counters_on::pre_test(b, c, t)?;
    reserve(&b.effects, t);
    Ok(())
}

/// Refuses unless `s0` holds the objects the last collected creation made:
/// a `COLLECT_NEXT s0` was emitted, outside a union batch, no later line
/// overwrites `s0`, and at least one creation of one slot came after it.
pub(crate) fn ready(t: &Text<'_>) -> Result<(), Refusal> {
    let at = t
        .lines
        .iter()
        .rposition(|l| l == COLLECT || l == CLEAR_S0)
        .ok_or(AS_SET)?;
    let from_manifest = t.lines[at] == CLEAR_S0;
    let touched = t.lines[at + 1..].iter().any(|l| {
        !l.starts_with("FOR_EACH_IN ")
            && !l.starts_with("COUNT_SET ")
            && !(l.starts_with("SET_ADD s0,") && l.ends_with(", #1"))
            && !(from_manifest
                && ((l.starts_with("SET_ADD s0,") && l.ends_with(", #0"))
                    || (l.starts_with("SET_OP s0, s") && l.ends_with(", #1"))))
            && (l.starts_with("CHOOSE_OBJ r0,")
                || l.starts_with("CHOOSE_OBJS ")
                || l.starts_with("SEARCH ")
                || l.split([' ', ',']).any(|w| w == "s0"))
    });
    let mut keys = t.lines[at + 1..].iter().filter_map(|l| {
        if from_manifest {
            return l.starts_with("MANIFEST ").then_some((false, "manifest"));
        }
        l.strip_prefix("CREATE_TOKEN ")
            .or_else(|| l.strip_prefix("CREATE_TOKEN_SIZED "))
            .and_then(|r| key(r).map(|k| (false, k)))
            .or_else(|| {
                l.strip_prefix("CREATE_TOKEN_COPY ")
                    .or_else(|| l.strip_prefix("CREATE_TOKEN_COPY_TAPPED "))
                    .and_then(|r| key(r).map(|k| (true, k)))
            })
            .or_else(|| {
                l.strip_prefix("CREATE_TOKEN_COPY_EXCEPT ")
                    .and_then(|r| key(r).map(|k| (true, k)))
            })
            // CR 400.7, 608.2c: the objects a put onto the battlefield made.
            .or_else(|| {
                l.starts_with("PUT_ONTO_BATTLEFIELD ")
                    .then_some((false, PUT))
            })
    });
    let first = keys.next();
    if t.batched || touched || first.is_none() || keys.any(|k| Some(k) != first) {
        return Err(AS_SET.into());
    }
    Ok(())
}

/// The number of objects the instruction before made, in a register (CR 608.2c).
pub(super) fn count(t: &mut Text<'_>) -> Result<String, Refusal> {
    ready(t)?;
    let r = t.reg()?;
    t.lines.push(format!("COUNT_SET r{r}, s0, #0"));
    Ok(format!("r{r}"))
}

/// Multiple ops per created object in a `FOR_EACH_IN` loop over `s0`, inside
/// its own batch unless `alone` (CR 608.2c).
pub(super) fn each_ops(
    alone: bool,
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    ready(t)?;
    each_in(0, alone, t, emit)
}

/// [`each_ops`] for the objects of set register `set`.
pub(super) fn each_in(
    set: u8,
    alone: bool,
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let r = t.reg()?;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    emit(&format!("r{r}"), &mut t.lines);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{set}, #{end}");
    }
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}
