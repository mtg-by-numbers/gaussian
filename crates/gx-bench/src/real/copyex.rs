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

use gx_compile::layout::Row;
use gx_prog::copy::{self, CopyExcept};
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

/// Rewrites the local template ids of one routine's ops to program ids.
fn patch(
    ops: &mut [Op],
    local: &mut Vec<CopyExcept>,
    t: &mut CopyExcepts,
    seen: &mut BTreeMap<CopyExcept, u16>,
) -> Result<(), String> {
    let list = core::mem::take(local);
    for op in ops.iter_mut() {
        let Ok(mut ins) = Instr::decode(*op) else {
            continue;
        };
        if ins.op != Opcode::CreateTokenCopyExcept {
            continue;
        }
        let Some(Arg::Imm(packed)) = ins.args.first().copied() else {
            return Err("copy-exception operand is not an immediate".into());
        };
        let l = copy::op_template(packed);
        let tmpl = usize::from(l)
            .checked_sub(1)
            .and_then(|i| list.get(i))
            .ok_or_else(|| format!("copy-exception template #{l} is not in its routine's list"))?;
        let g = t.id(seen, *tmpl)?;
        if let Some(a) = ins.args.first_mut() {
            *a = Arg::Imm(copy::pack_op(
                copy::op_reg(packed),
                copy::op_tapped(packed),
                g,
            ));
        }
        *op = ins.encode().map_err(|e| format!("{e:?}"))?;
    }
    Ok(())
}

/// Links the copy exceptions of `rows` and `backs` (every row, token and back
/// face, so after [`super::tokens::link`]): one table, each routine's ops
/// rewritten to it, the local lists emptied.
pub fn link(rows: &mut [Row], backs: &mut [Row]) -> Result<CopyExcepts, String> {
    let mut t = CopyExcepts::default();
    let mut seen = BTreeMap::new();
    for r in rows.iter_mut().chain(backs.iter_mut()) {
        patch(&mut r.ops, &mut r.copy_excepts, &mut t, &mut seen)?;
        for a in &mut r.abilities {
            patch(&mut a.ops, &mut a.copy_excepts, &mut t, &mut seen)?;
        }
        for tr in &mut r.triggers {
            patch(&mut tr.ops, &mut tr.copy_excepts, &mut t, &mut seen)?;
        }
    }
    Ok(t)
}
