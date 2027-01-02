//! `gx-compile::routine::guards`: runtime loop guards split out of an
//! `ObjSet::Zone` filter (`Not(SameObject(_))`, dynamic owner, dynamic
//! `Filter::Compare`, and "a target player controls"; CR 107.1, 107.3, 109.2,
//! 115.1).
//!
//! Every guard is a skip: an object the filter excludes, or whose owner or
//! number does not match, does not take the loop body. Each one compiles to
//! two ops, a jump over its own skip when the object passes and an
//! unconditional `JUMP` past the body, because a guard whose register is dead
//! takes neither jump (CR 608.2b): the second one then skips the body rather
//! than running it for an object the guard could not decide.

use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;

use super::{Compiled, Text};
use crate::filter::Refusal;

/// `Tap(One(AttachedToSourceLki))`: taps the object the source is attached to
/// or, once the source left the battlefield, the object it was last attached
/// to (CR 608.2h, 303.4). `GET .., #ATTACHED` reads the source's live link, else
/// the host its held last-known information names (`exec::each`), and leaves
/// the register dead when that host is gone or phased out, so the `TAP` then
/// does nothing (CR 608.2b). Only this tap reads it: every other use of the
/// reference keeps its refusal by name (`engine:attached to source lki not built`).
pub(crate) fn tap_host_lki(t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:attached to source lki in a batch".into());
    }
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, ctx.self, #{}", prop::ATTACHED));
    t.lines.push(format!("TAP r{r}"));
    Ok(())
}

/// The register holding the object the source is attached to or, once the
/// source left the battlefield, the object it was last attached to (CR
/// 608.2h, 303.4): the `GET .., #ATTACHED` [`tap_host_lki`] reads, dead when
/// that host is gone, so an op on it does nothing (CR 608.2b). Refused in a
/// batch, as the tap is. Test-only wrong compile: the source itself, not its
/// host.
pub(crate) fn host_lki(t: &mut Text<'_>) -> Result<String, Refusal> {
    if t.batched {
        return Err("engine:attached to source lki in a batch".into());
    }
    if crate::toggle::on("attached-lki-names-source") {
        return Ok("ctx.self".into());
    }
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, ctx.self, #{}", prop::ATTACHED));
    Ok(format!("r{r}"))
}

/// The register holding the object that gave this ability (CR 113.10, 201.5a), which may be gone
/// by now: an op on it then does nothing, and a read of it is as it last was (CR 608.2h).
pub(crate) fn giver(t: &mut Text<'_>) -> Result<String, Refusal> {
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, ctx.self, #{}", prop::GIVEN_BY));
    Ok(format!("r{r}"))
}

/// The register holding the other object of the trigger's event (CR 603.2), which may be gone by
/// now, as a [`giver`]. Only a triggered ability has an event.
pub(crate) fn event_other(t: &mut Text<'_>) -> Result<String, Refusal> {
    if !t.trigger {
        return Err("engine:event's other object outside a trigger".into());
    }
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, ctx.self, #{}", prop::EVENT_OTHER));
    Ok(format!("r{r}"))
}

/// The host of target `i`, or of the source's host (CR 301.5, 303.4, 608.2h):
/// the `ATTACHED` read of a register a departed target left holds its
/// last-known host. `None` for any other reference.
pub(crate) fn host_of(o: ObjRef, t: &mut Text<'_>) -> Option<Result<String, Refusal>> {
    let from = match o {
        // Wrong, on purpose, for the scenario mutant: the target itself.
        ObjRef::HostOfTarget(i)
            if crate::filter::host::reads_the_object_itself("host-of-target-is-target") =>
        {
            return Some(Ok(format!("r{}", t.copy(i))));
        }
        ObjRef::HostOfTarget(i) => Ok(format!("r{}", t.copy(i))),
        // Wrong, on purpose, for the scenario mutant: the source's host itself.
        ObjRef::HostOfSourceHost
            if crate::filter::host::reads_the_object_itself("host-of-host-is-host") =>
        {
            return Some(host_lki(t));
        }
        ObjRef::HostOfSourceHost => host_lki(t),
        ObjRef::HostOfBound(k) => t.bound_object(k),
        _ => return None,
    };
    Some(from.and_then(|obj| {
        let r = t.reg()?;
        t.lines
            .push(format!("GET r{r}, {obj}, #{}", prop::ATTACHED));
        Ok(format!("r{r}"))
    }))
}

/// The register with the source of the ability that is target `i` (CR 113.7a), read as the body
/// began; an op on a source that is gone does nothing (CR 608.2h).
pub(crate) fn source_of(i: u8, t: &Text<'_>) -> Result<String, Refusal> {
    // Wrong, on purpose, for the scenario mutant: the ability itself.
    if crate::toggle::on("source-of-ability-is-ability") {
        return Ok(format!("r{i}"));
    }
    match t.copies.get(usize::from(i) + 16) {
        Some(&k) if k != super::NO_COPY => Ok(format!("r{k}")),
        _ => Err("engine:source of an ability".into()),
    }
}

/// The register with the controller's Ring-bearer as the instruction runs, dead when there is none
/// (CR 701.54e, 608.2h).
pub(crate) fn ring_bearer(t: &mut Text<'_>) -> Result<String, Refusal> {
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, ctx.controller, #{}", prop::RING_BEARER));
    Ok(format!("r{r}"))
}

pub(crate) fn resolve_obj(o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    match o {
        ObjRef::Source => Ok("ctx.self".into()),
        ObjRef::Target(i) => Ok(format!("r{i}")),
        ObjRef::AttachedToSource => {
            let r = t.reg()?;
            t.lines
                .push(format!("GET r{r}, ctx.self, #{}", prop::ATTACHED));
            Ok(format!("r{r}"))
        }
        // The source's card is a filter atom, never an operand: it names the
        // card the source became, which a routine holds no reference to.
        ObjRef::SourceCard => Err("compile:source card as an object".into()),
        // CR 400.7j: what the payment made of the object it moved (`targets::held_paid`).
        ObjRef::Paid(_) if !t.trigger => super::m1p::copytok::copied_operand(o, t),
        ObjRef::Paid(_) => Err("compile:paid object as an object (guard)".into()),
        // CR 608.2h, 303.4: the same read, outside a batch (`host_lki`).
        ObjRef::AttachedToSourceLki => host_lki(t),
        ObjRef::GrantingObject => giver(t),
        ObjRef::SourceOf(i) => source_of(i, t),
        ObjRef::EventOther => event_other(t),
        // CR 400.7: the register the move of target `i` left holds the object
        // it made (`exec::moved`), so the read takes it as it is.
        ObjRef::TargetBecame(i) => Ok(format!("r{i}")),
        // The source's card after it left is found by a loop (`routine::follow`),
        // never held as an operand; the event subject's new object is read by `FOLLOW`.
        ObjRef::SourceBecame => Err("engine:object after a move not built: operand source".into()),
        ObjRef::EventDestination => super::event_destination(t),
        // SK-E1 (seam 12-04): built by that lane.
        ObjRef::EventSubject => Err("engine:event subject".into()),
        // #5518: read only as a set's excluded object (`emit_skips`).
        ObjRef::EventSpellSoleTarget => Err("engine:event spell sole target".into()),
        // CR 701.40a, 608.2c: the register the body's manifest wrote.
        ObjRef::Manifested(k) => t.made_operand(k),
        // CR 406.1, 608.2c: the register the body's single-card top exile wrote.
        ObjRef::Exiled(k) => t.exiled_operand(k),
        ObjRef::Returned(k) => t.returned_operand(k),
        ObjRef::Picked(k) => t.picked_operand(k),
        ObjRef::Moved(k) => t.moved_operand(k),
        ObjRef::Bound(k) => t.bound_object(k),
        ObjRef::RingBearer => ring_bearer(t),
        ObjRef::HostOfTarget(_) | ObjRef::HostOfSourceHost | ObjRef::HostOfBound(_) => {
            host_of(o, t).unwrap_or_else(|| Err("compile:host".into()))
        }
    }
}

/// Whether an object reference is one a loop can skip as an identity
/// (`Not(SameObject(o))`, CR 109.2). The source's card is not one: no routine
/// holds it, so it stays in the filter as an atom (CR 400.7); the same goes for
/// the card the source became (`SourceBecame`, CR 400.7e). The event's new
/// object is one: the skip reads it by `FOLLOW` (CR 603.6c).
fn skippable(o: &ObjRef) -> bool {
    matches!(
        o,
        ObjRef::Source
            | ObjRef::Target(_)
            | ObjRef::HostOfTarget(_)
            | ObjRef::HostOfSourceHost
            | ObjRef::GrantingObject
            | ObjRef::EventOther
            | ObjRef::EventDestination
            | ObjRef::EventSpellSoleTarget
            | ObjRef::Picked(_)
            | ObjRef::Moved(_)
    )
}

pub(crate) fn owner_needs_live_guard(p: &PlayerRef) -> bool {
    matches!(
        p,
        PlayerRef::ControllerOf(ObjRef::AttachedToSource)
            | PlayerRef::OwnerOf(ObjRef::AttachedToSource)
    )
}

/// The register `SOLE_TARGET` reads the copied spell's only target into, for
/// the loop that leaves it out (CR 115.1, 707.10d); `None` under the wrong
/// compile `copy-keeps-sole-target`, which leaves nothing out.
fn sole_target(t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    if crate::toggle::on("copy-keeps-sole-target") {
        return Ok(None);
    }
    let spell = super::copy_spell::spell_operand()
        .ok_or_else(|| "engine:event spell sole target".to_owned())?;
    let tmp = t.reg()?;
    t.lines.push(format!("SOLE_TARGET r{tmp}, {spell}"));
    Ok(Some(format!("r{tmp}")))
}

/// The operand of an excluded object, `None` for one the wrong compile leaves in.
fn excluded_operand(ex: ObjRef, t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    match ex {
        ObjRef::EventSpellSoleTarget => sole_target(t),
        _ => resolve_obj(ex, t).map(Some),
    }
}

/// Emits `EQ` + the pass jump over the skip for each object in `excluded`,
/// allocating one shared scratch register from `next` when non-empty.
/// Returns the holes for [`patch_skips`].
pub(crate) fn emit_skips(
    t: &mut Text<'_>,
    loop_reg: u8,
    excluded: &[ObjRef],
) -> Result<Vec<usize>, Refusal> {
    if excluded.is_empty() {
        return Ok(Vec::new());
    }
    let k = t.reg()?;
    let mut skips = Vec::with_capacity(excluded.len());
    for &ex in excluded {
        let ex_op = match ex {
            ObjRef::Source => "ctx.self".to_owned(),
            ObjRef::Target(i) | ObjRef::TargetBecame(i) => format!("r{i}"),
            ObjRef::AttachedToSource => {
                let tmp = t.reg()?;
                t.lines
                    .push(format!("GET r{tmp}, ctx.self, #{}", prop::ATTACHED));
                t.lines.push(format!("LOAD r{k}, #0"));
                format!("r{tmp}")
            }
            ObjRef::SourceCard => return Err("compile:source card as an object".into()),
            ObjRef::Paid(_) => return Err("compile:paid object as an object (guard skip)".into()),
            ObjRef::AttachedToSourceLki => {
                return Err("engine:attached to source lki not built".into());
            }
            // CR 400.7e: found by the source-card atom, never skipped by identity.
            ObjRef::SourceBecame => {
                return Err("engine:object after a move not built: skip source".into());
            }
            // CR 400.7, 603.6c: the object the event's move made.
            ObjRef::EventDestination
            | ObjRef::GrantingObject
            | ObjRef::SourceOf(_)
            | ObjRef::RingBearer
            | ObjRef::Moved(_)
            | ObjRef::EventOther => resolve_obj(ex, t)?,
            ObjRef::EventSubject => return Err("engine:event subject".into()),
            ObjRef::Manifested(k) => t.made_operand(k)?,
            ObjRef::Exiled(k) => t.exiled_operand(k)?,
            ObjRef::Returned(k) => t.returned_operand(k)?,
            ObjRef::Picked(k) => t.picked_operand(k)?,
            ObjRef::Bound(k) => t.bound_object(k)?,
            ObjRef::HostOfTarget(_) | ObjRef::HostOfSourceHost | ObjRef::HostOfBound(_) => {
                host_of(ex, t).unwrap_or_else(|| Err("compile:host".into()))?
            }
            // CR 115.1, 707.10d: the only target of the spell being copied, read
            // by `SOLE_TARGET`; a spell with none leaves the register dead.
            ObjRef::EventSpellSoleTarget => match sole_target(t)? {
                Some(op) => op,
                None => continue,
            },
        };
        t.lines.push(format!("EQ r{k}, r{loop_reg}, {ex_op}"));
        skips.push(left_out_hole(t, k, ex));
    }
    Ok(skips)
}

/// Patches the holes [`emit_skips`] left: the `JUMP` past the body for an
/// object a guard did not let through.
pub(crate) fn patch_skips(lines: &mut [String], skips: &[usize], next: usize) {
    for &at in skips {
        if let Some(l) = lines.get_mut(at) {
            fill_hole(l, next);
        }
    }
}

/// The hole of an object `ex` a set leaves out by identity (CR 109.2), taken when register `k` is 1.
/// Unlike [`skip_hole`] an "up to" target that was not chosen lets every object through: its register
/// is dead, and it leaves nobody out (CR 601.2c, 608.2c). Every other loop keeps the one shape that the
/// forecast of mana reads ahead.
fn left_out_hole(t: &mut Text<'_>, k: u8, ex: ObjRef) -> usize {
    // Scoped wrong compile (CR 608.2c): with no target chosen every object is left out.
    let all_out = crate::toggle::on("unchosen-target-leaves-all-out");
    if !matches!(ex, ObjRef::Target(i) if super::flow::up_to(i, t)) || all_out {
        return skip_hole(&mut t.lines, k, true);
    }
    t.lines.push(format!("JUMP_IF r{k},"));
    t.lines.len() - 1
}

/// Writes the jump to `next` into the hole `l` of [`skip_hole`] or [`left_out_hole`].
fn fill_hole(l: &mut String, next: usize) {
    *l = format!("{} #{next}", if l.is_empty() { "JUMP" } else { l.as_str() });
}

/// The two ops a skip needs: a jump over it when the object passes
/// (`on_true` for a register that is 1 when the object is skipped), then a
/// hole for the `JUMP` past the body that [`patch_skips`] and
/// [`patch_guards`] fill. Returns the hole's index.
///
/// A dead register (CR 608.2b) takes neither jump, so the body is skipped:
/// the guard cannot decide and the object is not acted on.
pub(crate) fn skip_hole(lines: &mut Vec<String>, k: u8, on_true: bool) -> usize {
    let at = lines.len();
    let op = if on_true { "JUMP_IF_NOT" } else { "JUMP_IF" };
    lines.push(format!("{op} r{k}, #{}", at + 2));
    lines.push(String::new());
    at + 1
}

/// The hole of an arm of a union batch that is left out when register `k` is 1: the arm names
/// what an earlier arm already took (CR 608.2f). [`patch_arm`] fills it. Unlike [`skip_hole`]
/// a dead register lets the arm run: the earlier arm's target is illegal and took nothing, and
/// that does not stop a later one (CR 608.2b).
pub(crate) fn arm_hole(lines: &mut Vec<String>, k: u8) -> usize {
    // Scoped wrong compile (CR 608.2b): an illegal earlier target leaves the later arm out too.
    if crate::toggle::on("union-batch-dead-prev-skips") {
        return skip_hole(lines, k, true);
    }
    lines.push(String::new());
    lines.len() - 1
}

/// Fills the holes `skips` of [`arm_hole`], tests of register `k`, with the jump to `after`.
pub(crate) fn patch_arm(lines: &mut [String], skips: &[usize], k: Option<u8>, after: usize) {
    if crate::toggle::on("union-batch-dead-prev-skips") {
        return patch_skips(lines, skips, after);
    }
    for &at in skips {
        if let (Some(l), Some(k)) = (lines.get_mut(at), k) {
            *l = format!("JUMP_IF r{k}, #{after}");
        }
    }
}

/// A dynamic clause split out of a routine set filter: a `Filter::Compare`
/// whose right-hand side is not a fixed constant (CR 107.1, 107.3), or "a
/// target player controls", whose seat a register holds (CR 115.1, 109.5).
pub(crate) enum DynCompare {
    /// The object's `prop` compared with `rhs`.
    Compare { prop: Prop, cmp: Cmp, rhs: Value },
    /// The object's controller is the player the relation names: a chosen
    /// target slot (`TargetPlayer`) or the triggering event's player
    /// (`EventSubject`, CR 603.2).
    Controller(Relation),
    /// The object, a creature that attacks a player, attacks the player the relation names (CR
    /// 508.1b).
    Attacks(Relation),
}

/// A [`DynCompare`] whose right-hand side has already been evaluated into an
/// operand before entering a `FOR_EACH_OBJ` loop: the `GET` code it reads.
pub(crate) struct EvalCompare {
    code: u8,
    cmp: Cmp,
    rhs: String,
}

/// A zone object set split into its static filter, negated object-identity
/// skips (CR 109.2), an optional runtime owner guard `(player, want_equal)`,
/// and any dynamic `Filter::Compare` guards.
pub(crate) struct ZoneSet {
    pub(crate) filter: Filter,
    pub(crate) excluded: Vec<ObjRef>,
    pub(crate) owner: Option<(PlayerRef, bool)>,
    pub(crate) guards: Vec<DynCompare>,
    pub(crate) event_group: bool,
}

fn invert_cmp(c: Cmp) -> Cmp {
    match c {
        Cmp::Eq => Cmp::Ne,
        Cmp::Ne => Cmp::Eq,
        Cmp::Lt => Cmp::Ge,
        Cmp::Le => Cmp::Gt,
        Cmp::Gt => Cmp::Le,
        Cmp::Ge => Cmp::Lt,
    }
}

/// Splits top-level conjunction clauses of `f` into static filter atoms,
/// negated object-identity skips (`Not(SameObject(_))`, including De Morgan
/// `Not(AnyOf([...]))`), and dynamic `Compare` guards.
fn split_clauses(
    f: &Filter,
    keep: &mut Vec<Filter>,
    excluded: &mut Vec<ObjRef>,
    guards: &mut Vec<DynCompare>,
) {
    match f {
        Filter::Any => {}
        Filter::AllOf(parts) => {
            for p in parts {
                split_clauses(p, keep, excluded, guards);
            }
        }
        Filter::Not(inner) => match inner.as_ref() {
            Filter::SameObject(o) if skippable(o) => {
                if !excluded.contains(o) {
                    excluded.push(*o);
                }
            }
            Filter::AnyOf(v)
                if v.iter()
                    .any(|x| matches!(x, Filter::SameObject(o) if skippable(o))) =>
            {
                for x in v {
                    if let Filter::SameObject(o) = x
                        && skippable(o)
                    {
                        if !excluded.contains(o) {
                            excluded.push(*o);
                        }
                    } else {
                        split_clauses(&Filter::Not(Box::new(x.clone())), keep, excluded, guards);
                    }
                }
            }
            Filter::Compare(p, c, v) if !matches!(v, Value::Fixed(_)) => {
                guards.push(DynCompare::Compare {
                    prop: *p,
                    cmp: invert_cmp(*c),
                    rhs: v.clone(),
                });
            }
            _ => keep.push(f.clone()),
        },
        Filter::Compare(p, c, v) if !matches!(v, Value::Fixed(_)) => {
            guards.push(DynCompare::Compare {
                prop: *p,
                cmp: *c,
                rhs: v.clone(),
            });
        }
        Filter::Controller(
            r @ (Relation::TargetPlayer(_)
            | Relation::EventSubject
            | Relation::ControllerOf(_)
            | Relation::DefendingPlayerOf(_)
            | Relation::DefendingPlayerOfSource),
        ) => guards.extend(seat_guard(*r)),
        Filter::AttackingPlayer(r @ Relation::TargetPlayer(_)) => attacked(*r, keep, guards),
        _ => keep.push(f.clone()),
    }
}

/// "Attacking that player", whose seat a register holds (CR 508.1b). The defending player is also the
/// controller of an attacked planeswalker (CR 508.5), so the filter asks that the creature attacks a
/// player at all, and the guard asks which.
fn attacked(r: Relation, keep: &mut Vec<Filter>, guards: &mut Vec<DynCompare>) {
    let player = [Relation::You, Relation::Opponent].map(Filter::AttackingPlayer);
    keep.push(
        if crate::toggle::on("attacked-player-counts-their-permanents") {
            Filter::Attacking
        } else {
            Filter::AnyOf(player.into())
        },
    );
    if !crate::toggle::on("attacked-player-is-every-player") {
        guards.push(DynCompare::Attacks(r));
    }
}

/// The loop guard for "[objects] a player controls" whose player is a seat the
/// routine holds: a chosen target (CR 115.1, 109.5), the triggering event's
/// player (CR 603.2) or the source's defending player (CR 506.2). Test-only
/// wrong compiles drop the relation, so every controller's objects pass.
fn seat_guard(r: Relation) -> Option<DynCompare> {
    let dropped = match r {
        Relation::TargetPlayer(_) | Relation::ControllerOf(_) => "target-player-relation-dropped",
        Relation::EventSubject => "event-player-relation-dropped",
        _ => "defending-player-relation-dropped",
    };
    (!crate::toggle::on(dropped)).then_some(DynCompare::Controller(r))
}

/// Whether a set of permanents is asked its power or toughness and not said to be of creatures: a
/// noncreature permanent has neither (CR 208.3), and the engine keeps a 0 for it.
fn sized(keep: &[Filter], guards: &[DynCompare]) -> bool {
    let size = |p: &Prop| matches!(p, Prop::Power | Prop::Toughness);
    let asked = |f: &Filter| matches!(f, Filter::Compare(p, ..) | Filter::Parity(p, _) if size(p));
    (keep.iter().any(asked)
        || (guards.iter()).any(|g| matches!(g, DynCompare::Compare { prop, .. } if size(prop))))
        && !keep.contains(&Filter::Type(CardType::Creature))
        && !crate::toggle::on("noncreature-permanent-has-power-zero")
}

/// The owner guard of "that defending player owns", taken out of the static tests `keep`: a card in a zone
/// that all players share has no controller to ask for (CR 108.3, 108.4a, 506.2).
fn defenders(keep: &mut Vec<Filter>) -> Option<(PlayerRef, bool)> {
    let theirs = Filter::Owner(Relation::DefendingPlayerOfSource);
    let at = keep.iter().position(|f| *f == theirs)?;
    keep.remove(at);
    // Wrong compile (CR 108.3): whoever owns it.
    let any = crate::toggle::on("defending-player-relation-dropped");
    (!any).then_some((PlayerRef::DefendingPlayerOf(ObjRef::Source), true))
}

/// Splits an `ObjSet::Zone` into its static filter, excluded-object skips,
/// dynamic owner guard, and dynamic `Filter::Compare` guards.
pub(crate) fn set_filter_owner(s: &ObjSet) -> Result<ZoneSet, Refusal> {
    if matches!(s, ObjSet::EventGroup) {
        return Ok(ZoneSet {
            filter: Filter::Any,
            excluded: Vec::new(),
            owner: None,
            guards: Vec::new(),
            event_group: true,
        });
    }
    if matches!(s, ObjSet::Held) {
        return Err("engine:held set".into());
    }
    // CR 603.4: only a trigger's own "if" asks how the group entered (`flow::row`).
    if matches!(s, ObjSet::EventGroupWhere(_)) {
        return Err("engine:event group test outside a trigger's if".into());
    }
    // CR 608.2c: a moved set is counted (`routine::this_way`), never an effect's
    // set or a filter's.
    if super::results::any(s).is_some() {
        return Err(super::results::THIS_WAY.into());
    }
    if matches!(s, ObjSet::Affected(_)) {
        return Err("engine:affected set".into());
    }
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return Err("compile:one object as a set".into());
    };
    let mut keep = vec![Filter::Zone(*zone)];
    let mut excluded = Vec::new();
    let mut guards = Vec::new();
    split_clauses(filter, &mut keep, &mut excluded, &mut guards);
    if *zone == Zone::Battlefield && sized(&keep, &guards) {
        keep.push(Filter::Type(CardType::Creature));
    }
    let owner = match players {
        None | Some(PlayerSet::All) => defenders(&mut keep),
        Some(PlayerSet::One(PlayerRef::You)) => {
            keep.push(Filter::Owner(Relation::You));
            None
        }
        Some(PlayerSet::Opponents(PlayerRef::You)) => {
            keep.push(Filter::Owner(Relation::Opponent));
            None
        }
        Some(PlayerSet::One(p)) => Some((*p, true)),
        Some(PlayerSet::Opponents(p)) => Some((*p, false)),
        Some(PlayerSet::OpponentsExcept(_)) => {
            return Err("engine:opponents of another player".into());
        }
    };
    Ok(ZoneSet {
        filter: Filter::AllOf(keep),
        excluded,
        owner,
        guards,
        event_group: false,
    })
}

/// A set's object filter: its zone, whose, and what, with negated object
/// identity (`Not(SameObject(_))`) split off as skips (CR 109.2). Its dynamic
/// numeric compares stay in the filter, for the routine to compute into
/// registers first (`routine::operand`, CR 608.2h); a site that carries no
/// registers refuses them (`engine:filter number`). Refuses dynamic owner or
/// an event group.
pub(crate) fn set_filter(s: &ObjSet) -> Result<(Filter, Vec<ObjRef>), Refusal> {
    let (f, ex, seats) = set_filter_seats(s)?;
    let mut keep = vec![f];
    keep.extend(seats.into_iter().filter_map(|g| match g {
        DynCompare::Controller(r) => Some(Filter::Controller(r)),
        DynCompare::Attacks(r) => Some(Filter::AttackingPlayer(r)),
        DynCompare::Compare { .. } => None,
    }));
    Ok((Filter::AllOf(keep), ex))
}

/// [`set_filter`] with the relations to a target player's seat taken out of
/// the filter, as guards for the loop to test per object ([`eval_guards`],
/// [`emit_guards`]; CR 115.1, 109.5): a routine op's filter holds no target
/// slot, so a site with no guard loop uses [`set_filter`] and refuses it.
pub(crate) fn set_filter_seats(
    s: &ObjSet,
) -> Result<(Filter, Vec<ObjRef>, Vec<DynCompare>), Refusal> {
    if matches!(s, ObjSet::Entering(_)) {
        return Err("compile:entering objects without their put".into());
    }
    let zs = set_filter_owner(s)?;
    if zs.event_group {
        return Err("engine:event group".into());
    }
    if zs.owner.is_some() {
        return Err("engine:set of another player's zone".into());
    }
    let mut keep = vec![zs.filter];
    let mut seats = Vec::new();
    for g in zs.guards {
        match g {
            DynCompare::Compare { prop, cmp, rhs } => keep.push(Filter::Compare(prop, cmp, rhs)),
            seat => seats.push(seat),
        }
    }
    Ok((Filter::AllOf(keep), zs.excluded, seats))
}

/// Evaluates every dynamic comparison's right-hand side before the loop.
pub(crate) fn eval_guards(
    guards: &[DynCompare],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Vec<EvalCompare>, Refusal> {
    let mut out = Vec::with_capacity(guards.len());
    for g in guards {
        out.push(match g {
            DynCompare::Compare { prop: p, cmp, rhs } => EvalCompare {
                code: match p {
                    Prop::Power => prop::POWER,
                    Prop::Toughness => prop::TOUGHNESS,
                    Prop::ManaValue => prop::MANA_VALUE,
                    Prop::ColorCount => prop::COLOR_COUNT,
                    Prop::StationPower => prop::STATION_POWER,
                },
                cmp: *cmp,
                rhs: super::arith::compared(*p, rhs, c, t)?,
            },
            DynCompare::Controller(Relation::DefendingPlayerOfSource) => {
                let r = t.reg()?;
                t.lines
                    .push(format!("GET r{r}, ctx.self, #{}", prop::DEFENDING));
                EvalCompare {
                    code: prop::CONTROLLER,
                    cmp: Cmp::Eq,
                    rhs: format!("r{r}"),
                }
            }
            DynCompare::Controller(r) | DynCompare::Attacks(r) => EvalCompare {
                code: match g {
                    DynCompare::Attacks(_) => prop::DEFENDING,
                    _ => prop::CONTROLLER,
                },
                cmp: Cmp::Eq,
                rhs: super::player(
                    &match r {
                        Relation::EventSubject => PlayerRef::EventSubject,
                        Relation::TargetPlayer(k) => PlayerRef::Target(*k),
                        Relation::ControllerOf(o) => PlayerRef::ControllerOf(*o),
                        Relation::DefendingPlayerOf(o) => PlayerRef::DefendingPlayerOf(*o),
                        _ => return Err("engine:player relation guard".into()),
                    },
                    t,
                )?,
            },
        });
    }
    Ok(out)
}

/// Emits excluded-object, dynamic owner, and dynamic comparison skip guards
/// for loop register `r{o}`, returning the holes for [`patch_guards`]. The
/// `bool` of a resolved guard is 1 when the object is skipped: excluded
/// (CR 109.2), owned by another player, or failing the comparison.
pub(crate) fn emit_guards(
    o: u8,
    excluded: &[ObjRef],
    owner: Option<(String, bool)>,
    guards: &[EvalCompare],
    t: &mut Text<'_>,
) -> Result<Vec<usize>, Refusal> {
    let mut skips = Vec::new();
    let mut k_reg = None;
    if !excluded.is_empty() {
        let k = t.reg()?;
        k_reg = Some(k);
        for &ex in excluded {
            let Some(ex_op) = excluded_operand(ex, t)? else {
                continue;
            };
            if ex == ObjRef::AttachedToSource {
                t.lines.push(format!("LOAD r{k}, #0"));
            }
            t.lines.push(format!("EQ r{k}, r{o}, {ex_op}"));
            skips.push(left_out_hole(t, k, ex));
        }
    }
    if let Some((who, want_eq)) = owner {
        let k = match k_reg {
            Some(k) => k,
            None => {
                let k = t.reg()?;
                k_reg = Some(k);
                k
            }
        };
        let cmp_op = if want_eq { "NE" } else { "EQ" };
        t.lines.push(format!("GET r{k}, r{o}, #{}", prop::OWNER));
        t.lines.push(format!("{cmp_op} r{k}, r{k}, {who}"));
        skips.push(skip_hole(&mut t.lines, k, true));
    }
    if !guards.is_empty() {
        let v = t.reg()?;
        let k = match k_reg {
            Some(k) => k,
            None => t.reg()?,
        };
        for g in guards {
            t.lines.push(format!("GET r{v}, r{o}, #{}", g.code));
            let cmp_line = match g.cmp {
                Cmp::Eq => format!("EQ r{k}, r{v}, {}", g.rhs),
                Cmp::Ne => format!("NE r{k}, r{v}, {}", g.rhs),
                Cmp::Lt => format!("LT r{k}, r{v}, {}", g.rhs),
                Cmp::Le => format!("LE r{k}, r{v}, {}", g.rhs),
                Cmp::Gt => format!("LT r{k}, {}, r{v}", g.rhs),
                Cmp::Ge => format!("LE r{k}, {}, r{v}", g.rhs),
            };
            t.lines.push(cmp_line);
            // The comparison is 1 when the object matches, 0 when it does
            // not, and dead when the right-hand side is (CR 608.2b).
            skips.push(skip_hole(&mut t.lines, k, false));
        }
    }
    Ok(skips)
}

/// Patches the holes [`emit_guards`] left: the `JUMP` past the body for an
/// object a guard did not let through.
pub(crate) fn patch_guards(skips: &[usize], next: usize, t: &mut Text<'_>) {
    for &at in skips {
        if let Some(l) = t.lines.get_mut(at) {
            fill_hole(l, next);
        }
    }
}
