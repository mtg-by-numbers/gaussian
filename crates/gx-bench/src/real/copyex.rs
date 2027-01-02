//! `gx-bench::real::copyex`: the copy-exception templates of the real-card
//! program (CR 707.9b; design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md)).
//!
//! A compiled routine lists the templates its `CREATE_TOKEN_COPY_EXCEPT` ops
//! use, and the ops name them by an id local to that routine (1-based).
//! [`link`] builds one deduplicated table for the program and rewrites the
//! template id of every such op in every row's spell, abilities and
//! triggers, keeping the packed register and tapped bit; `Program::copy_except`
//! serves the table. An op whose local id is not in its routine's list, or
//! more templates than [`copy::MAX_TEMPLATES`], is an error at build time.
//! Pass-through of card data (D-M2). Same shape as [`super::tokens::link`].

use super::layer_op::Grants;
use gx_compile::effects::Table;
use gx_compile::layout::Row;
use gx_compile::statics::Op as COp;
use gx_prog::copy::{self, CopyExcept, Given};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use std::collections::BTreeMap;

/// The program's copy-exception templates, 1-based by id.
#[derive(Default)]
pub struct CopyExcepts(Vec<CopyExcept>);

impl CopyExcepts {
    /// Template `id`; [`CopyExcept::NONE`] for an id the table lacks (0 included).
    pub fn get(&self, id: u16) -> CopyExcept {
        usize::from(id)
            .checked_sub(1)
            .and_then(|i| self.0.get(i).copied())
            .unwrap_or(CopyExcept::NONE)
    }

    /// How many templates the program has.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no template is used.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether some template gives an ability (CR 707.9a).
    pub fn any_given(&self) -> bool {
        self.0.iter().any(|t| t.given[0] != Given::None)
    }

    /// The ids of `t`, whose keywords the copy has under a condition, with them and, the next one, without
    /// (`gx_prog::enter::copy::TESTED`, CR 707.9f). Never shared: the two stay side by side.
    fn tested(&mut self, mut t: CopyExcept) -> Result<u16, String> {
        t.flags &= !copy::flag::IF_CREATURE;
        let bare = CopyExcept {
            add_keywords: 0,
            ..t
        };
        let id = self.id(&mut BTreeMap::new(), t)?;
        self.id(&mut BTreeMap::new(), bare)?;
        Ok(id)
    }

    fn id(&mut self, seen: &mut BTreeMap<CopyExcept, u16>, t: CopyExcept) -> Result<u16, String> {
        if let Some(&id) = seen.get(&t) {
            return Ok(id);
        }
        let id = u16::try_from(self.0.len() + 1)
            .ok()
            .filter(|&n| n <= copy::MAX_TEMPLATES)
            .ok_or("more copy-exception templates than the op's 12-bit id holds")?;
        seen.insert(t, id);
        self.0.push(t);
        Ok(id)
    }
}

/// The name ids a copy exception hands out (CR 201.2, 707.9b): a card's
/// name is its first card id, so a copy named like a card equals that card's
/// name; any other name gets one fresh id past every row, equal names equal.
pub struct Names {
    ids: BTreeMap<String, u32>,
    next: u32,
}

impl Names {
    /// The card names (card id = index + 1) and the first id past every row.
    pub fn new<'a>(cards: impl IntoIterator<Item = &'a str>, rows: usize) -> Self {
        let mut ids = BTreeMap::new();
        for (i, n) in cards.into_iter().enumerate() {
            ids.entry(n.to_owned()).or_insert(i as u32 + 1);
        }
        Self {
            ids,
            next: rows as u32 + 1,
        }
    }

    /// Seeds additional known name ids (such as token/filter names resolved in
    /// `Subtypes`) without overwriting card ids.
    pub fn seed(&mut self, known: impl IntoIterator<Item = (String, u16)>) {
        for (n, id) in known {
            self.ids.entry(n).or_insert(u32::from(id));
        }
    }

    fn id(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.next;
        self.next += 1;
        self.ids.insert(name.to_owned(), id);
        id
    }
}

/// The routines of the abilities that `ops` name, of the card whose routines are at `at` (CR 707.9a).
fn given(at: Grants, ops: impl Iterator<Item = COp>) -> Result<[Given; copy::GIVEN], String> {
    let card = at.card;
    let mut out = [Given::None; copy::GIVEN];
    for (i, op) in ops.enumerate() {
        let g = match op {
            COp::GrantTrigger(k) => super::trigger_routine(card, k).map(Given::Trigger),
            COp::GrantActivated(k) => super::ability_routine(card, k).map(Given::Activated),
            COp::GrantStatic(k) => Some(Given::Static(at.statics + u16::from(k))),
            _ => None,
        };
        *out.get_mut(i)
            .ok_or("a copy exception gives too many abilities")? =
            g.ok_or("a copy exception gives an ability without a routine")?;
    }
    Ok(out)
}

/// For each trigger row of `r`, the ability that "this ability" names in it (CR 707.9a): the row's own, or for
/// a "when you do" part of an ability (CR 603.12) the one ability whose `REFLEX` puts it. `None` when two do.
fn this_of_triggers(r: &gx_compile::layout::Row, card: u16) -> Vec<Option<Given>> {
    let trigger = |i: usize| super::trigger_routine(card, i as u8).map(Given::Trigger);
    let activated = |i: usize| super::ability_routine(card, i as u8).map(Given::Activated);
    let mut out: Vec<_> = (0..r.triggers.len()).map(trigger).collect();
    let mut put = vec![0usize; out.len()];
    let e = &r.effects;
    let abilities = r.abilities.iter().enumerate();
    let abilities = abilities.map(|(i, a)| (&a.ops, e.abilities.get(i), activated(i)));
    let triggers = r.triggers.iter().enumerate();
    let triggers = triggers.map(|(i, t)| (&t.ops, e.triggers.get(i), trigger(i)));
    let spell = core::iter::once((&r.ops, Some(&e.spell), None));
    for (ops, table, by) in abilities.chain(triggers).chain(spell) {
        for part in ops.iter().filter_map(reflexive_part) {
            let Some(p) = table.and_then(|t| t.get(part / 8)?.get(part % 8)) else {
                continue;
            };
            let COp::GrantTrigger(k) = p.op else { continue };
            let k = usize::from(k);
            if let (Some(o), Some(n)) = (out.get_mut(k), put.get_mut(k)) {
                *n += 1;
                *o = by.filter(|_| *n == 1);
            }
        }
    }
    out
}

/// The part that `op` puts as a trigger of its own when it is a `REFLEX` of a part.
fn reflexive_part(op: &Op) -> Option<usize> {
    let ins = Instr::decode(*op).ok()?;
    match ins.args.first() {
        Some(Arg::Imm(a)) if ins.op == Opcode::Reflex && a & gx_prog::delayed::PART != 0 => {
            Some(usize::from(a & 0xFF))
        }
        _ => None,
    }
}

/// The routines of the abilities that the exceptions `t` give, for the marks the compiler left (CR 707.9a): those
/// of the effect table, and "this ability", which is `own`.
fn given_of(
    t: &CopyExcept,
    (at, table, own): (Grants, Option<&Table>, Option<Given>),
) -> Result<[Given; copy::GIVEN], String> {
    let mut out = [Given::None; copy::GIVEN];
    if let Given::Table(k) = t.given[0] {
        let parts = table.and_then(|x| x.get(usize::from(k)));
        let parts = parts.ok_or("a copy exception's abilities are not in the effect table")?;
        out = given(at, parts.iter().map(|p| p.op))?;
    }
    if t.given.contains(&Given::This) {
        let free = out.iter_mut().find(|g| **g == Given::None);
        *free.ok_or("a copy exception gives too many abilities")? =
            own.ok_or("a copy exception gives an ability that is none of the card's")?;
    }
    Ok(out)
}

/// Rewrites the local template ids of one routine's ops to program ids.
fn patch(
    (ops, at, table, own): (&mut [Op], Grants, Option<&Table>, Option<Given>),
    local: &mut Vec<CopyExcept>,
    local_names: &mut Vec<String>,
    names: &mut Names,
    t: &mut CopyExcepts,
    seen: &mut BTreeMap<CopyExcept, u16>,
) -> Result<(), String> {
    let mut list = core::mem::take(local);
    let named = core::mem::take(local_names);
    for (t, n) in list.iter_mut().zip(&named) {
        if !n.is_empty() {
            t.name = names.id(n);
        }
    }
    for t in &mut list {
        t.given = given_of(t, (at, table, own))?;
    }
    for op in ops.iter_mut() {
        let Ok(mut ins) = Instr::decode(*op) else {
            continue;
        };
        // `COPY_VALUE` names its template in the third operand, 0 for none.
        let becomes = ins.op == Opcode::CopyValue;
        let made = matches!(
            ins.op,
            Opcode::CreateTokenCopyExcept | Opcode::CopyStackObjectExcept
        );
        if !made && !becomes {
            continue;
        }
        let at = if becomes { 2 } else { 0 };
        let Some(Arg::Imm(packed)) = ins.args.get(at).copied() else {
            return Err("copy-exception operand is not an immediate".into());
        };
        if becomes && packed == 0 {
            continue;
        }
        let l = if becomes {
            packed
        } else {
            copy::op_template(packed)
        };
        let tmpl = usize::from(l)
            .checked_sub(1)
            .and_then(|i| list.get(i))
            .ok_or_else(|| format!("copy-exception template #{l} is not in its routine's list"))?;
        let g = t.id(seen, *tmpl)?;
        if let Some(a) = ins.args.get_mut(at) {
            *a = Arg::Imm(if becomes {
                g
            } else {
                copy::pack_op(copy::op_reg(packed), copy::op_tapped(packed), g)
            });
        }
        *op = ins.encode().map_err(|e| format!("{e:?}"))?;
    }
    Ok(())
}

/// Links the copy exceptions of `rows` and `backs` (every row, token and back
/// face, so after [`super::tokens::link`]): one table, each routine's ops
/// rewritten to it, the local lists emptied.
pub fn link(rows: &mut [Row], backs: &mut [Row], names: &mut Names) -> Result<CopyExcepts, String> {
    let mut t = CopyExcepts::default();
    let mut seen = BTreeMap::new();
    let mut statics = super::statics::BASE;
    for (r, card) in rows.iter_mut().chain(backs.iter_mut()).zip(1u16..) {
        // `super::statics::Statics::of` gives the statics of every row their routines in this order, and refuses a
        // program with too many.
        let at = Grants { card, statics };
        statics = statics.saturating_add(r.statics.len() as u16);
        // CR 614.1c, 707.9b: the exceptions of a card that may enter as a copy.
        if let Some((mut ex, name)) = r.enter.copy_except.take() {
            if !name.is_empty() {
                ex.name = names.id(&name);
            }
            ex.given = given(at, r.enter.copy_given.drain(..))?;
            if let Some(COp::GrantTrigger(k)) = r.enter.copy_then.take() {
                ex.then = super::trigger_routine(card, k)
                    .ok_or("a copy's \"when you do\" has no routine")?;
            }
            let id = match ex.flags & copy::flag::IF_CREATURE {
                0 => t.id(&mut seen, ex)?,
                _ => t.tested(ex)?,
            };
            if let Some(c) = &mut r.enter.copy {
                c.value |= (id << gx_prog::enter::copy::TEMPLATE) as i16;
            }
        }
        link_becomes(&mut r.enter, &mut t, &mut seen)?;
        let this = this_of_triggers(r, card);
        let e = &r.effects;
        patch(
            (&mut r.ops, at, Some(&e.spell), None),
            &mut r.copy_excepts,
            &mut r.copy_names,
            names,
            &mut t,
            &mut seen,
        )?;
        for (i, a) in r.abilities.iter_mut().enumerate() {
            patch(
                (
                    &mut a.ops,
                    at,
                    e.abilities.get(i),
                    super::ability_routine(card, i as u8).map(Given::Activated),
                ),
                &mut a.copy_excepts,
                &mut a.copy_names,
                names,
                &mut t,
                &mut seen,
            )?;
        }
        for (i, tr) in r.triggers.iter_mut().enumerate() {
            patch(
                (
                    &mut tr.ops,
                    at,
                    e.triggers.get(i),
                    this.get(i).copied().flatten(),
                ),
                &mut tr.copy_excepts,
                &mut tr.copy_names,
                names,
                &mut t,
                &mut seen,
            )?;
        }
    }
    Ok(t)
}

/// Links copiable entry-choice templates (`Rows::becomes` and those of `turned`; CR 614.1c, 708.11).
fn link_becomes(
    enter: &mut gx_compile::enter::Rows,
    t: &mut CopyExcepts,
    seen: &mut BTreeMap<CopyExcept, u16>,
) -> Result<(), String> {
    for (i, ex) in enter.becomes.drain(..).enumerate() {
        if let Some(slot) = enter.becomes_ids.get_mut(i) {
            *slot = t.id(seen, ex)?;
        }
    }
    if let Some(up) = enter.turned.as_deref_mut() {
        link_becomes(up, t, seen)?;
    }
    Ok(())
}
