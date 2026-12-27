//! `gx-compile::layout::granted`: the triggered and activated abilities a
//! static or an effect grants (CR 113.10, 113.10a, 613.1f).
//!
//! A static "objects have '<ability>'" compiles its granted ability as an
//! ordinary trigger or ability row, kept in a list beside the card's printed
//! ones ([`compile`]); the static's layer-6
//! [`Op::GrantTrigger`](crate::statics::Op::GrantTrigger) or
//! [`Op::GrantActivated`](crate::statics::Op::GrantActivated) names it. At
//! the end of the card's compile [`finish`] appends the rows after the
//! printed ones (and their words, modes, token and effect tables with them,
//! so every per-row table lines up) and rebases each part onto its list. The
//! program serves a granted row by its routine only (`Row::own_triggers`,
//! `Row::granted_abilities`): its source is the object it was granted to,
//! and its controller that object's controller (CR 113.7, 602.2, 603.3a).

use super::trigger::trigger_row_with;
use super::{AbilityRow, Row, TriggerRow, ability_row, paid, trigger_row};
use crate::effects::Table;
use crate::filter::{Refusal, Subtypes};
use crate::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::effect::Body;
use gx_prog::spell::MAX_TRIGGERS;

/// Maximum granted static abilities compiled onto one face.
pub const MAX_GRANTED_STATICS: usize = 8;

/// A granted ability's row.
#[derive(Clone, Debug)]
enum Kind {
    /// A triggered ability (CR 603.1).
    Trigger(Box<TriggerRow>),
    /// An activated ability (CR 602.1), a mana ability among them (605.1a).
    Activated(Box<AbilityRow>),
    /// A static ability (CR 113.10, 613.1f).
    Static(Box<crate::statics::StaticRow>),
}

/// One granted ability, compiled: its row and its per-row tables.
#[derive(Clone, Debug)]
pub struct Granted {
    /// Its row.
    row: Kind,
    /// Its continuous-effect table.
    effects: Table,
    /// The token faces its routine creates.
    tokens: Vec<crate::tokens::Face>,
}

/// Compiles the ability a static or an effect grants onto `list` and returns
/// the layer-6 ops that name it: each its index among the list's rows of its
/// kind. A triggered ability and an activated ability compile. A mana ability
/// with a choice of mana types is one ability per type, as a printed one is
/// ([`super::mana_split`], CR 605.1a, 106.1), so it returns one op per type;
/// any other ability returns one. Any other kind refuses by name. A
/// leaves-the-battlefield trigger compiles too: it looks back (CR 603.10a)
/// through the pre-batch index, which the engine proves for a granted row in
/// `gx-core/tests/granted_leaves_trigger.rs`.
/// Compiles a granted `Keyword::Annihilator(n)` into `list`, reusing an
/// identical granted trigger row already in `list` so multi-target per-player
/// effects share one routine id while still attaching a separate CE per target.
fn grant_annihilator(n: u8, list: &mut Vec<Granted>) -> Result<Vec<Op>, Refusal> {
    let tr = if crate::toggle::on("annihilator-grant-dropped") {
        TriggerRow {
            ops: crate::routine::assemble_text("RET")?,
            regs: 1,
            ..TriggerRow::default()
        }
    } else {
        crate::mech::annihilator::trigger_row(n)?
    };
    grant_keyword_trigger(tr, list)
}

/// Grants the myriad trigger (CR 702.116a, 113.10): the same row a printed
/// one has, whose source is the grantee (CR 113.10b).
fn grant_myriad(list: &mut Vec<Granted>) -> Result<Vec<Op>, Refusal> {
    let tr = if crate::toggle::on("myriad-grant-dropped") {
        TriggerRow {
            ops: crate::routine::assemble_text("RET")?,
            regs: 1,
            ..TriggerRow::default()
        }
    } else {
        crate::mech::myriad::trigger_row()?
    };
    grant_keyword_trigger(tr, list)
}

/// Appends the granted trigger row `tr` of a keyword to `list`, or names an
/// identical row already there.
fn grant_keyword_trigger(tr: TriggerRow, list: &mut Vec<Granted>) -> Result<Vec<Op>, Refusal> {
    let mut trig_idx = 0u8;
    for g in list.iter() {
        if let Kind::Trigger(existing) = &g.row {
            if existing.on == tr.on
                && existing.seat == tr.seat
                && existing.this == tr.this
                && existing.ops == tr.ops
                && existing.words == tr.words
                && g.effects.is_empty()
                && g.tokens.is_empty()
            {
                return Ok(vec![Op::GrantTrigger(trig_idx)]);
            }
            trig_idx = trig_idx.checked_add(1).ok_or("engine:granted triggers")?;
        }
    }
    list.push(Granted {
        row: Kind::Trigger(Box::new(tr)),
        effects: Table::new(),
        tokens: Vec::new(),
    });
    Ok(vec![Op::GrantTrigger(trig_idx)])
}

/// Grants encore at the grantee's own mana cost (CR 702.141a, 118.6, 613.1f):
/// one activated row marked granted, with encore's effect table
/// ([`crate::mech::encore::granted`]).
fn grant_encore(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    let row = crate::mech::encore::granted(c)?;
    let k = list
        .iter()
        .filter(|g| matches!(g.row, Kind::Activated(_)))
        .count();
    let k = u8::try_from(k).map_err(|_| "engine:granted triggers")?;
    list.push(Granted {
        row: Kind::Activated(Box::new(row)),
        effects: crate::mech::encore::table(st)?,
        tokens: Vec::new(),
    });
    Ok(vec![Op::GrantActivated(k)])
}

/// Grants `Keyword::Equip` or `Keyword::EquipWhere` as an activated ability
/// of the grantee (CR 702.6a, 702.6c, 113.10a, 613.1f).
fn grant_equip(
    cost: &gx_ir::cost::Cost,
    target: Option<&gx_ir::filter::Filter>,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    let row = crate::mech::equip_row(cost, target, st)?;
    let k = list
        .iter()
        .filter(|g| matches!(g.row, Kind::Activated(_)))
        .count();
    let k = u8::try_from(k).map_err(|_| "engine:granted triggers")?;
    list.push(Granted {
        row: Kind::Activated(Box::new(row)),
        effects: Table::new(),
        tokens: Vec::new(),
    });
    Ok(vec![Op::GrantActivated(k)])
}

/// A granted keyword ability with a row of its own: annihilator, myriad,
/// encore at the grantee's own mana cost, and equip; `None` for any other.
fn grant_keyword(
    a: &Ability,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Option<Result<Vec<Op>, Refusal>> {
    use gx_ir::keyword::Keyword;
    match a {
        Ability::Keyword(Keyword::Annihilator(n)) => Some(grant_annihilator(*n, list)),
        Ability::Keyword(Keyword::Myriad) => Some(grant_myriad(list)),
        Ability::Keyword(Keyword::EncoreCost(c)) => Some(grant_encore(c, st, list)),
        Ability::Keyword(Keyword::Equip(m)) => {
            let cost = gx_ir::cost::Cost {
                parts: vec![gx_ir::cost::CostPart::Mana(*m)],
            };
            Some(grant_equip(&cost, None, st, list))
        }
        Ability::Keyword(Keyword::EquipWhere { cost, target }) => {
            Some(grant_equip(cost, Some(target), st, list))
        }
        _ => None,
    }
}

/// A granted static that is only rules about its grantee ("this creature can't
/// be blocked", CR 113.10, 509.1b): one rules part for each rule. A rule bit of
/// the flags byte is marked [`crate::rule::GRANTED`], so the layer walk puts it
/// in layer 6, where a later "loses all abilities" removes it (CR 613.1f,
/// 613.7); any other rule is the plain rules part.
fn granted_rules(s: &gx_ir::statics::StaticAbility) -> Result<Vec<Op>, Refusal> {
    if s.cond.is_some() || s.scope != gx_ir::statics::Scope::This || s.changes.is_empty() {
        return Err("engine:granted ability kind".into());
    }
    s.changes
        .iter()
        .map(|c| match c {
            gx_ir::change::Change::Rule(x) => match crate::rule::op(x) {
                Some(Op::Rule(b)) if b & !crate::rule::FLAG_BITS == 0 => {
                    Ok(Op::Rule(b | crate::rule::GRANTED))
                }
                Some(op) => Ok(op),
                None => Err("engine:granted ability kind".into()),
            },
            _ => Err("engine:granted ability kind".into()),
        })
        .collect()
}

pub(crate) fn grant_all(
    a: &Ability,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    if let Some(r) = grant_keyword(a, st, list) {
        return r;
    }
    if let Ability::Static(s) = a {
        return grant_static(s, st, list);
    }
    let rows = match a {
        Ability::Activated { cost, limits, body } => {
            super::parts::act_mode::not_granted(limits)?;
            match super::mana_split(cost, limits, body, st)? {
                Some(split) => {
                    let base = list
                        .iter()
                        .filter(|g| matches!(g.row, Kind::Activated(_)))
                        .count();
                    let shared_once = 0x8100u16 | (base as u16 & 0x00FF);
                    split
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (c, b, id))| {
                            let mut r = ability_row(&c, limits, &b, st, id)?;
                            r.mana_with_prev = idx > 0;
                            for l in &mut r.legs {
                                if l.kind == gx_prog::spell::leg::ONCE_PER_TURN
                                    || l.kind == gx_prog::spell_legs::ONCE_EVER
                                {
                                    l.n = shared_once;
                                }
                            }
                            Ok((Kind::Activated(Box::new(r)), b))
                        })
                        .collect::<Result<Vec<_>, Refusal>>()?
                }
                None => vec![(
                    Kind::Activated(Box::new(ability_row(cost, limits, body, st, 0)?)),
                    body.clone(),
                )],
            }
        }
        Ability::Triggered { event, body } => {
            paid::none(body)?;
            let mut tr = trigger_row(event, body, st)?;
            // CR 603.2h: the next given event of one printed ability, with the
            // same effect, has the limit of the one before it.
            tr.once_with_prev = tr.this & gx_prog::spell::this::ONCE_EACH_TURN != 0
                && matches!(list.last(), Some(Granted { row: Kind::Trigger(p), .. })
                    if p.this & gx_prog::spell::this::ONCE_EACH_TURN != 0
                        && (p.ops.as_slice(), &p.words, &p.targets, p.cond)
                            == (tr.ops.as_slice(), &tr.words, &tr.targets, tr.cond));
            vec![(Kind::Trigger(Box::new(tr)), body.clone())]
        }
        _ => return Err("engine:granted ability kind".into()),
    };
    let mut ops = Vec::with_capacity(rows.len());
    let several = rows.len() > 1;
    for (row, body) in rows {
        let shared = several || matches!(&row, Kind::Trigger(t) if t.once_with_prev);
        ops.push(push(row, &body, shared, st, list)?);
    }
    Ok(ops)
}

/// Appends `row`, whose body is `body`, and returns the op that names it. What the body itself
/// gives or delays (CR 113.10, 603.7a, 603.12) comes onto the same list first, so an ability
/// inside a given ability is one more row of the card. A row that shares its use with its
/// neighbour (`shared`) must stand next to it, so its body may add none.
fn push(
    row: Kind,
    body: &Body,
    shared: bool,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Op, Refusal> {
    let was = list.len();
    let effects = crate::effects::table_with(body, st, list)?;
    if shared && list.len() != was {
        return Err("engine:granted trigger nested".into());
    }
    let tokens = crate::tokens::body(body, st)?;
    let same = |g: &&Granted| core::mem::discriminant(&g.row) == core::mem::discriminant(&row);
    let k =
        u8::try_from(list.iter().filter(same).count()).map_err(|_| "engine:granted triggers")?;
    let op = match row {
        Kind::Activated(_) => Op::GrantActivated(k),
        Kind::Trigger(_) => Op::GrantTrigger(k),
        Kind::Static(_) => Op::GrantStatic(k),
    };
    list.push(Granted {
        row,
        effects,
        tokens,
    });
    Ok(op)
}

/// [`grant_all`] of an ability that is one row: its one op.
pub(crate) fn grant(a: &Ability, st: &Subtypes, list: &mut Vec<Granted>) -> Result<Op, Refusal> {
    match grant_all(a, st, list)?.as_slice() {
        [op] => Ok(*op),
        _ => Err("engine:granted mana choice".into()),
    }
}

/// [`grant`] of a triggered ability: its index among the list's triggers.
pub(crate) fn compile(a: &Ability, st: &Subtypes, list: &mut Vec<Granted>) -> Result<u8, Refusal> {
    match a {
        Ability::Triggered { .. } => match grant(a, st, list)? {
            Op::GrantTrigger(k) => Ok(k),
            _ => Err("engine:granted ability kind".into()),
        },
        _ => Err("engine:granted ability kind".into()),
    }
}

/// [`compile`] for a delayed trigger holding an object set (`DelayedTrigger.hold`).
pub(crate) fn compile_held(
    a: &Ability,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<u8, Refusal> {
    let Ability::Triggered { event, body } = a else {
        return Err("engine:granted ability kind".into());
    };
    paid::none(body)?;
    let row = Kind::Trigger(Box::new(trigger_row_with(event, body, st, (true, None))?));
    match push(row, body, false, st, list)? {
        Op::GrantTrigger(k) => Ok(k),
        _ => Err("engine:granted ability kind".into()),
    }
}

/// Whether an effect table holds no part.
fn bare(t: &Table) -> bool {
    t.iter().all(Vec::is_empty)
}

/// Whether a granted activated row is the printed row `own`, field for field,
/// and keeps nothing between uses: a mana ability with no cost but its tap
/// symbol, no leg, no target, no identity, no zone, no shield, copy template
/// or watch. Such a row is the same ability whoever has it (CR 113.10a, 605.1a),
/// so a grant names the printed row. A row with "once each turn" or any other
/// leg is never shared: its mark is kept by routine id (CR 602.5b, 113.2c).
/// Every field is destructured, so a new field cannot be forgotten.
fn same_row(own: &AbilityRow, g: &AbilityRow) -> bool {
    let AbilityRow {
        cost,
        tap,
        mana,
        ops,
        adds,
        words,
        targets,
        regs,
        sorcery,
        legs,
        identity,
        zone,
        up_to,
        modes,
        mode_targets,
        counts,
        run_word,
        totals,
        count_read,
        divide,
        any_player,
        zero_mana,
        mana_with_prev,
        tally,
        created,
        created_filters: _, // only `created` names them
        copy_excepts,
        copy_names,
        watches,
    } = g;
    let clean = *mana
        && *tap
        && targets.is_empty()
        && legs.is_empty()
        && *identity == 0
        && *zone == 0
        && *up_to == 0
        && *modes == 0
        && mode_targets.is_empty()
        && *counts == 0
        && *run_word == 0
        && totals.is_empty()
        && count_read.is_none()
        && *divide == 0
        && created.is_empty()
        && copy_excepts.is_empty()
        && copy_names.is_empty()
        && watches.is_empty();
    clean
        && own.cost == *cost
        && own.tap == *tap
        && own.mana == *mana
        && own.ops == *ops
        && own.adds == *adds
        && own.words == *words
        && own.targets.is_empty()
        && own.regs == *regs
        && own.sorcery == *sorcery
        && own.legs.is_empty()
        && own.identity == *identity
        && own.zone == *zone
        && own.up_to == *up_to
        && own.modes == 0
        && own.mode_targets.is_empty()
        && own.counts == *counts
        && own.count_read.is_none()
        && own.divide == 0
        && own.any_player == *any_player
        && own.zero_mana == *zero_mana
        && own.mana_with_prev == *mana_with_prev
        && own.tally == *tally
        && own.created.is_empty()
        && own.copy_excepts.is_empty()
        && own.copy_names.is_empty()
        && own.watches.is_empty()
}

/// Splits the granted activated rows into those a printed row stands for and
/// those to append: the index each takes in the face's ability list (a printed
/// row's, or after the printed ones), by granted index, and the rows to append.
fn share(row: &Row, acts: Vec<Granted>) -> (Vec<u8>, Vec<Granted>) {
    let own_ab = row.abilities.len();
    let mut map: Vec<u8> = Vec::with_capacity(acts.len());
    let mut kept = Vec::with_capacity(acts.len());
    for g in acts {
        let shared = match &g.row {
            Kind::Activated(a) if bare(&g.effects) && g.tokens.is_empty() => {
                (0..own_ab).find(|&i| {
                    row.effects.abilities.get(i).is_none_or(bare)
                        && row.tokens.abilities.get(i).is_none_or(Vec::is_empty)
                        && same_row(&row.abilities[i], a)
                })
            }
            _ => None,
        };
        match shared {
            // Wrong engine: every shared grant names the first row.
            Some(i) => map.push(if crate::toggle::on("granted-row-shared-names-first") {
                0
            } else {
                i as u8
            }),
            None => {
                map.push((own_ab + kept.len()) as u8);
                kept.push(g);
            }
        }
    }
    (map, kept)
}

/// Whether `op` applies in layer 6 or later (`walk_made.rs` requires `>= L6`).
const fn allowed_granted_op(op: Op) -> bool {
    matches!(
        op,
        Op::ModPt { .. }
            | Op::AddKeywords(_)
            | Op::RemoveKeywords(_)
            | Op::RemoveAll
            | Op::Rule(_)
            | Op::SetPt { .. }
            | Op::SetPower(_)
            | Op::SetToughness(_)
            | Op::SetBasePtCount(_, _)
            | Op::ModPtCount(_)
            | Op::Double
            | Op::Switch
            | Op::GrantTrigger(_)
            | Op::GrantActivated(_)
            | Op::SetPtLinked(_)
    )
}

/// Compiles a granted static ability onto `list` (or inline rule ops for a
/// plain self-rule static) and returns its layer-6 ops.
fn grant_static(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    if s.cond.is_none()
        && s.scope == gx_ir::statics::Scope::This
        && !s.changes.is_empty()
        && s.changes.iter().all(|c| matches!(c, Change::Rule(_)))
    {
        return granted_rules(s);
    }
    compile_static(s, st, list)
}

/// Compiles a granted static ability onto `list` and returns `Op::GrantStatic(k)`.
fn compile_static(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    use gx_prog::player_rule::kind as pr_kind;
    let row = if matches!(s.scope, gx_ir::statics::Scope::Players(_)) {
        let mut pr = Vec::new();
        let ok = crate::player_rule::row(s, st, &mut pr)?
            && !pr.is_empty()
            && pr.iter().all(|r| {
                matches!(
                    r.kind,
                    pr_kind::NO_MAX_HAND | pr_kind::EXTRA_LANDS | pr_kind::PLAY_LANDS_FROM_GRAVE
                )
            });
        if !ok {
            return Err("engine:granted ability kind".into());
        }
        crate::statics::StaticRow {
            player_rules: pr,
            ..Default::default()
        }
    } else {
        let mut combat = Vec::new();
        let row = crate::statics::row_with(s, st, &mut combat, list)?;
        if !combat.is_empty() {
            return Err("engine:granted static combat".into());
        }
        if row.parts.is_empty() || row.parts.len() > 8 || row.ascend || row.yard {
            return Err("engine:granted ability kind".into());
        }
        if row.cond_tree.is_some() {
            return Err("engine:granted static condition".into());
        }
        for p in &row.parts {
            if matches!(p.op, Op::GrantStatic(_)) {
                return Err("engine:granted static nested".into());
            }
            if !allowed_granted_op(p.op) {
                return Err("engine:granted static early layer".into());
            }
        }
        row
    };
    let k = list
        .iter()
        .filter(|x| matches!(x.row, Kind::Static(_)))
        .count();
    if k >= MAX_GRANTED_STATICS {
        return Err("engine:granted statics".into());
    }
    list.push(Granted {
        row: Kind::Static(Box::new(row)),
        effects: Table::new(),
        tokens: Vec::new(),
    });
    Ok(vec![Op::GrantStatic(k as u8)])
}

/// Appends the granted triggers, activated abilities and statics after the
/// face's own, and rebases every [`Op::GrantTrigger`], [`Op::GrantActivated`]
/// and [`Op::GrantStatic`] onto its list. Rows at an index of
/// `row.own_triggers` or more are granted, and so are the last
/// `row.granted_abilities` abilities and `row.granted_statics` statics. A card
/// with none changes nothing.
pub(super) fn finish(row: &mut Row, granted: Vec<Granted>) -> Result<(), Refusal> {
    let (own, own_ab, own_st) = (row.triggers.len(), row.abilities.len(), row.statics.len());
    row.own_triggers = own as u8;
    let (mut acts, mut trigs, mut stats) = (Vec::new(), Vec::new(), Vec::new());
    for g in granted {
        match g.row {
            Kind::Activated(_) => acts.push(g),
            Kind::Trigger(_) => trigs.push(g),
            Kind::Static(st) => stats.push(*st),
        }
    }
    let (map, acts) = share(row, acts);
    if !row.chapters.is_empty() {
        row.chapters.resize(own + trigs.len(), 0);
    }
    if trigs.is_empty() && acts.is_empty() && map.is_empty() && stats.is_empty() {
        return Ok(());
    }
    if own + trigs.len() > usize::from(MAX_TRIGGERS)
        || row.effects.triggers.len() > own
        || row.tokens.triggers.len() > own
    {
        return Err("engine:granted triggers".into());
    }
    // CR 602.1: the card's ability window holds its own and granted rows.
    if own_ab + acts.len() > super::MAX_ABILITIES
        || row.effects.abilities.len() > own_ab
        || row.tokens.abilities.len() > own_ab
    {
        return Err("engine:granted abilities".into());
    }
    if stats.len() > MAX_GRANTED_STATICS || own_st + stats.len() > usize::from(u8::MAX) {
        return Err("engine:granted statics".into());
    }
    if !trigs.is_empty() {
        row.effects.triggers.resize(own, Table::new());
        row.tokens.triggers.resize(own, Vec::new());
    }
    if !acts.is_empty() {
        row.effects.abilities.resize(own_ab, Table::new());
        row.tokens.abilities.resize(own_ab, Vec::new());
        row.granted_abilities = acts.len() as u8;
    }
    if !stats.is_empty() {
        row.granted_statics = stats.len() as u8;
        row.statics.extend(stats);
    }
    for g in trigs.into_iter().chain(acts) {
        match g.row {
            Kind::Trigger(t) => {
                row.triggers.push(*t);
                row.effects.triggers.push(g.effects);
                row.tokens.triggers.push(g.tokens);
            }
            Kind::Activated(a) => {
                row.abilities.push(*a);
                row.effects.abilities.push(g.effects);
                row.tokens.abilities.push(g.tokens);
            }
            Kind::Static(_) => {}
        }
    }
    let rebase = |op: &mut Op| match op {
        Op::GrantTrigger(k) => *k += own as u8,
        Op::GrantActivated(k) => *k = map[usize::from(*k)],
        Op::GrantStatic(k) => *k += own_st as u8,
        _ => {}
    };
    row.statics
        .iter_mut()
        .flat_map(|s| s.parts.iter_mut())
        .for_each(|p| rebase(&mut p.op));
    let x = &mut row.effects;
    let tables = x.triggers.iter_mut().chain(&mut x.abilities);
    for p in tables
        .chain(core::iter::once(&mut x.spell))
        .flatten()
        .flatten()
    {
        rebase(&mut p.op);
    }
    Ok(())
}
