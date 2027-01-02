//! `gx-compile::effects::block`: what a continuous effect makes of a [`Rule`]
//! (CR 611.2a, 508.1d, 509.1a-c, 510.1a): an [`Op::Rule`] part, a marked rules
//! part carrying a [`crate::combat`] check, or a refusal.

use super::{EffectPart, Rows, SLOT, Table};
use crate::filter::{Refusal, Subtypes};
use crate::routine::{Compiled, Text};
use crate::rule::{ATTACK_PLAYER, ATTACK_PLAYER_REG};
use crate::statics::Op;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::rule::Rule;
use gx_prog::combat::{Check, Scope as CheckScope};

/// The bound player binding inside a `Rule::BlockedBy` filter's `Controller(Bound(k))`, if any.
fn blocked_bound(r: &Rule) -> Option<u8> {
    fn find(f: &gx_ir::filter::Filter) -> Option<u8> {
        use gx_ir::filter::{Filter, Relation};
        match f {
            Filter::Controller(Relation::Bound(k)) => Some(*k),
            Filter::AllOf(xs) | Filter::AnyOf(xs) => xs.iter().find_map(find),
            Filter::Not(x) => find(x),
            _ => None,
        }
    }
    match r {
        Rule::BlockedBy(f) => find(f),
        _ => None,
    }
}

/// Replaces `Controller(Bound(k))` with `Controller(You)` so `c.by` evaluates relative to `row.ctl`.
fn bound_as_you(f: &gx_ir::filter::Filter, k: u8) -> gx_ir::filter::Filter {
    use gx_ir::filter::{Filter, Relation};
    match f {
        Filter::Controller(Relation::Bound(b)) if *b == k => Filter::Controller(Relation::You),
        Filter::AllOf(xs) => Filter::AllOf(xs.iter().map(|x| bound_as_you(x, k)).collect()),
        Filter::AnyOf(xs) => Filter::AnyOf(xs.iter().map(|x| bound_as_you(x, k)).collect()),
        Filter::Not(x) => Filter::Not(Box::new(bound_as_you(x, k))),
        _ => f.clone(),
    }
}

/// Compiles a `Rule::BlockedBy` check on `on`, loading a bound seat from `rec.regs[0]` when present.
fn blocked_by_check(
    r: &Rule,
    by: &gx_ir::filter::Filter,
    on: &Recipient,
    st: &Subtypes,
    from_regs: &mut bool,
) -> Result<gx_prog::combat::Check, Refusal> {
    if let Recipient::Live(s) = on {
        return crate::combat::blocked_by_live(by, s, st);
    }
    if let Some(k) = blocked_bound(r) {
        *from_regs = true;
        let mut check = crate::combat::blocked_by_effect(&bound_as_you(by, k), st)?;
        check.pips[0] = 2;
        return Ok(check);
    }
    crate::combat::blocked_by_effect(by, st)
}

/// Whether `r` loads its runtime seat or attacker `ObjRef` into
/// [`ATTACK_PLAYER_REG`] before `ADD_EFFECT` (CR 508.1d, 509.1c).
fn uses_reg(x: &Continuous, r: &Rule) -> bool {
    match r {
        Rule::MustAttackPlayer(_)
        | Rule::MustBlockObject(ObjRef::Target(_) | ObjRef::EventSubject) => true,
        // The record of a creature that is named needs no word of whose it is.
        Rule::CantAttackYou { .. } => !x.each_has_a_record(),
        r => blocked_bound(r).is_some(),
    }
}

/// Number of combat-requirement rules in `x` that load [`ATTACK_PLAYER_REG`].
pub(super) fn reg_count(x: &Continuous) -> usize {
    x.changes
        .iter()
        .filter(|c| matches!(c, Change::Rule(r) if uses_reg(x, r)))
        .count()
}

/// Whether `x` loads [`ATTACK_PLAYER_REG`] before its `ADD_EFFECT`.
pub(super) fn needs_reg(x: &Continuous) -> bool {
    reg_count(x) > 0
}

/// Loads [`ATTACK_PLAYER_REG`] when `x` carries a player-directed attack or
/// target-attacker block requirement. Returns `Ok(true)` when the attacker is
/// `ObjRef::EventSubject` and [`emit_event_subject_add`] must wrap `ADD_EFFECT`.
pub(super) fn emit_reg(
    x: &Continuous,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<bool, Refusal> {
    let reg = ATTACK_PLAYER_REG as u8;
    for ch in &x.changes {
        let Change::Rule(r) = ch else { continue };
        match &**r {
            // Everyone's creatures: the check names them.
            Rule::CantAttackYou { .. } if everyones(x).is_some() || x.each_has_a_record() => {}
            // CR 508.1c: whose creatures can't attack its controller.
            // CR 508.1d: or whose creatures attack its controller, as attackers are declared.
            Rule::CantAttackYou { .. } | Rule::MustAttackPlayer(PlayerRef::You)
                if matches!(**r, Rule::CantAttackYou { .. })
                    || super::live::player_of(&x.on).is_some() =>
            {
                reg_free(c, t)?;
                let of = super::live::player_of(&x.on).ok_or("engine:attack where effect set")?;
                let op = crate::routine::player(&of, t)?;
                t.lines.push(format!("LOAD r{reg}, {op}"));
                c.regs = c.regs.max(reg + 1);
            }
            Rule::MustAttackPlayer(p) => {
                reg_free(c, t)?;
                let op = match *p {
                    PlayerRef::You => "ctx.controller".to_owned(),
                    PlayerRef::Target(j) => {
                        c.targets = c.targets.max(j + 1);
                        format!("r{}", t.copy(j))
                    }
                    // The player an earlier instruction chose (CR 608.2d), or the event's (CR 603.2).
                    PlayerRef::Bound(_) | PlayerRef::EventSubject => crate::routine::player(p, t)?,
                    _ => return Err("engine:attack player".into()),
                };
                t.lines.push(format!("LOAD r{reg}, {op}"));
                c.regs = c.regs.max(reg + 1);
            }
            Rule::MustBlockObject(ObjRef::Target(j)) => {
                reg_free(c, t)?;
                c.targets = c.targets.max(j + 1);
                t.lines.push(format!("LOAD r{reg}, r{}", t.copy(*j)));
                c.regs = c.regs.max(reg + 1);
            }
            Rule::MustBlockObject(ObjRef::EventSubject) => return Ok(true),
            r if let Some(k) = blocked_bound(r) => {
                reg_free(c, t)?;
                let op = crate::routine::player(&PlayerRef::Bound(k), t)?;
                t.lines.push(format!("LOAD r{reg}, {op}"));
                c.regs = c.regs.max(reg + 1);
            }
            _ => {}
        }
    }
    Ok(false)
}

/// Emits `ADD_EFFECT` inside a single-member event-group loop loading the
/// triggering attacker into [`ATTACK_PLAYER_REG`] (CR 509.1c, 603.2, 608.2h).
pub(super) fn emit_event_subject_add(
    o: &str,
    (part, dur): (usize, u16),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let reg = ATTACK_PLAYER_REG as u8;
    let mark = t.next;
    crate::routine::evmember::each(c, t, |c, t, m| {
        reg_free(c, t)?;
        t.lines.push(format!("LOAD r{reg}, {m}"));
        c.regs = c.regs.max(reg + 1);
        t.lines.push(format!("ADD_EFFECT #{part}, {o}, #{dur}"));
        Ok(())
    })?;
    t.release(mark, c);
    Ok(())
}

/// Whether nothing is in [`ATTACK_PLAYER_REG`] or above it yet.
fn reg_free(c: &Compiled, t: &Text<'_>) -> Result<(), Refusal> {
    let reg = ATTACK_PLAYER_REG as u8;
    if t.held(c) > reg || t.next > reg {
        return Err("engine:effect X registers".into());
    }
    Ok(())
}

/// Whose creatures effect `x` keeps from attacking its controller (CR 508.1c): of the player in its record, which
/// is `Some(None)`, or everyone's in a live set.
fn banned(x: &Continuous) -> Option<Option<&ObjSet>> {
    match super::live::player_of(&x.on) {
        Some(_) => Some(None),
        None => everyones(x).map(Some),
    }
}

/// The live set of effect `x` when it is about creatures whoever controls them (CR 611.2c).
fn everyones(x: &Continuous) -> Option<&ObjSet> {
    match &x.on {
        Recipient::Live(s @ ObjSet::Zone { players: None, .. }) => {
            super::live::player_of(&x.on).is_none().then_some(s)
        }
        _ => None,
    }
}

/// The one creature that effect `x` is on, or those a live set of it names, all of a side's (CR 611.2c), or
/// the refusal `err`.
fn creatures(x: &Continuous, one: bool, err: &str) -> Result<CheckScope, Refusal> {
    match &x.on {
        _ if one => Some(CheckScope::SelfOnly),
        Recipient::Live(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => crate::combat::plain_creatures_scope(filter),
        _ => None,
    }
    .ok_or_else(|| err.to_owned())
}

/// The check of what the effect `x` keeps from being the target of `by`: of the `one` object of its record, or
/// of the live set it describes (CR 115.1, 611.2c).
fn bars_target(
    by: &gx_ir::filter::Filter,
    x: &Continuous,
    one: bool,
    st: &Subtypes,
) -> Result<gx_prog::combat::Check, Refusal> {
    match &x.on {
        Recipient::Live(s) => crate::combat::untargetable(by, Some(s), st),
        _ if one => crate::combat::untargetable(by, None, st),
        _ => Err("engine:target ban set of an effect".to_owned()),
    }
}

/// The check that the objects of effect `x` alone can attack (CR 508.1c): objects that are named, not described.
fn these_alone(x: &Continuous) -> Result<Check, Refusal> {
    match x.on {
        Recipient::Live(_) | Recipient::Objects(ObjSet::Zone { .. }) => {
            Err("engine:only these attack set".to_owned())
        }
        _ => Ok(crate::combat::only_these_attack()),
    }
}

/// `check`, unless it asks what the source of a static keeps of a player: an effect has no such source.
fn of_an_effect(check: Check) -> Result<Check, Refusal> {
    match crate::layout::quality::asks_kept(&check.who) {
        true => Err("engine:attack where player by effect".to_owned()),
        false => Ok(check),
    }
}

/// The part of a rule that needs nothing but its own words: one of `crate::rule::effect_op`, or
/// "triggers an additional time" (CR 603.2d).
fn plain_part(r: &Rule) -> Option<EffectPart> {
    if matches!(r, Rule::TriggersAgain(_)) {
        let mut p = EffectPart::new(Op::Rule(0), false);
        p.trigger_again = true;
        return Some(p);
    }
    crate::rule::effect_op(r).map(|op| EffectPart::new(op, false))
}

/// The check of the creatures that effect `x` keeps from attacking its controller (CR 508.1c, 611.2c): each that it
/// names, whoever controls it then, or whose are in the record, or everyone's, read as attackers are declared;
/// every other word about them refuses.
fn attack_ban(
    x: &Continuous,
    r: &Rule,
    st: &Subtypes,
    from_regs: &mut bool,
) -> Result<Check, Refusal> {
    if x.each_has_a_record() {
        // Wrong compile (scenario mutant `NamedBanOnEveryone`, CR 611.2c): all creatures are barred.
        let scope = match crate::toggle::on("named-ban-on-everyone") {
            true => CheckScope::AllCreatures,
            false => CheckScope::SelfOnly,
        };
        let check = crate::combat::attack_where_effect(r, st)?;
        return Ok(Check { scope, ..check });
    }
    match banned(x) {
        Some(Some(s)) => crate::combat::attack_where_live(r, s, st),
        Some(None) => {
            *from_regs = true;
            crate::combat::attack_where_effect(r, st)
        }
        None => Err(unbuilt_part(r)),
    }
}

/// The part of effect `x` for its rule `r` (CR 611.2c).
pub(super) fn rule_part(
    x: &Continuous,
    r: &Rule,
    st: &Subtypes,
    given: &mut Vec<crate::layout::granted::Granted>,
) -> Result<EffectPart, Refusal> {
    // CR 614.17: untapping alone, which the same rows say of a printed static.
    if let Rule::CantHappen(h @ gx_ir::rule::Happening::Untap) = *r {
        return Ok(EffectPart::new(
            crate::layout::granted::ban(h, st, given)?,
            false,
        ));
    }
    if let Some(p) = plain_part(r) {
        return Ok(p);
    }
    let one = x.each_has_a_record();
    if *r == Rule::MustAttackPlayer(PlayerRef::You) && super::live::player_of(&x.on).is_some() {
        let mut p = EffectPart::new(Op::Rule(0), true);
        p.block = Some(Box::new(crate::combat::attack_me_effect()));
        return Ok(p);
    }
    if let Rule::MustAttackPlayer(_) = r {
        return if one {
            Ok(EffectPart::new(Op::Rule(ATTACK_PLAYER), true))
        } else {
            Err("engine:attack player effect set".to_owned())
        };
    }
    let mut from_regs = false;
    let check = match r {
        // A loop's objects share one record, and `effect_block` reads a check by the object of its
        // own record: the targets of a word have one each, a live set is read by its description.
        Rule::BlockedBy(_)
            if !one
                && !matches!(
                    x.on,
                    Recipient::Live(_) | Recipient::Objects(ObjSet::RunWord)
                ) =>
        {
            return Err("engine:blocked by effect set".to_owned());
        }
        Rule::BlockExtraEach(_) => return Err("engine:block extra by effect".to_owned()),
        Rule::BlockExtra(_) if !one => return Err("engine:block extra effect set".to_owned()),
        Rule::NoCombatDamage if !one && !matches!(x.on, Recipient::Objects(ObjSet::EventGroup)) => {
            return Err("engine:no combat damage set".to_owned());
        }
        // CR 611.2c: a change of the rules reads a live set as the blockers are declared.
        Rule::BlockedBy(by) => blocked_by_check(r, by, &x.on, st, &mut from_regs)?,
        Rule::BlockExtra(n) => crate::combat::block_extra_effect(*n),
        Rule::CantBeTargeted(by) => bars_target(by, x, one, st)?,
        Rule::CantAttackYou { owner: false, .. } => attack_ban(x, r, st, &mut from_regs)?,
        Rule::NoCombatDamage => crate::combat::no_combat_damage(),
        Rule::OnlyTheseAttack => these_alone(x)?,
        Rule::AssignAsUnblocked { may } => {
            let scope = creatures(x, one, "engine:as unblocked set")?;
            crate::combat::as_unblocked_effect(*may, scope)
        }
        Rule::MustBlock => {
            crate::combat::block_require(creatures(x, one, "engine:must block effect set")?)
        }
        // Only one creature's: a set's limit is an ability it is given (`layout::granted`).
        Rule::MaxBlockers(n) if one => crate::combat::max_blockers_effect(*n),
        Rule::MaxBlockers(_) => return Err("engine:max blockers effect set".to_owned()),
        Rule::MustBlockObject(_) if !one => {
            return Err("engine:must block object effect set".to_owned());
        }
        Rule::MustBlockObject(ObjRef::Source) => crate::combat::block_object_effect(false),
        Rule::MustBlockObject(ObjRef::Target(_) | ObjRef::EventSubject) => {
            from_regs = true;
            crate::combat::block_object_effect(true)
        }
        Rule::MustBlockObject(_) => return Err("engine:must block object".to_owned()),
        Rule::CantBlockMatching(gx_ir::filter::Filter::SameObject(ObjRef::Source)) if one => {
            crate::combat::cant_block_source_effect()
        }
        _ => return Err(unbuilt_part(r)),
    };
    let mut p = EffectPart::new(Op::Rule(0), from_regs);
    p.block = Some(Box::new(of_an_effect(check)?));
    Ok(p)
}

/// Refusal reason for a blocking or combat rule that has no effect-made form yet.
fn unbuilt_part(r: &Rule) -> String {
    match r {
        Rule::Company { .. } => "engine:company by effect".to_owned(),
        Rule::BlocksDespite(_) => "engine:blocks as though by effect".to_owned(),
        Rule::MinBlockers(_) | Rule::BlockedOnlyByAll => "engine:min blockers not built".to_owned(),
        Rule::CantBlockMatching(_) => "engine:cant block by effect".to_owned(),
        _ => crate::rule::refusal(r, "effect"),
    }
}

impl Rows {
    /// The combat checks of the effects that the card's routines make
    /// (`Program::has_combat_checks`, `Program::has_as_unblocked`).
    pub fn block_checks(&self) -> impl Iterator<Item = &gx_prog::combat::Check> {
        std::iter::once(&self.spell)
            .chain(&self.abilities)
            .chain(&self.triggers)
            .flat_map(|t| t.iter().flatten())
            .filter_map(|p| p.block.as_deref())
    }

    /// Part `part` of the table `t`, by reference.
    pub fn part_ref(t: &Table, part: u8) -> Option<&EffectPart> {
        let p = usize::from(part);
        t.get(p / SLOT)?.get(p % SLOT)
    }
}
