//! `gx-bench::real::tokens`: the token faces of the real-card program (CR
//! 111.3, 111.4; `gx_compile::tokens`).
//!
//! [`link`] gives every distinct token face the cards' routines create one
//! card id of its own past the cards (deduplicated per program by its
//! recipe), appends its row, and writes that id over each `CREATE_TOKEN`
//! placeholder (`#J`, the routine's J-th token-making effect). Names: a
//! card's name id is its card id; a token's is the card id of the first
//! token face with the same name (CR 111.4: two recipes with the same
//! subtypes share a name). Build time only: the armed engine reads rows by
//! reference.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_compile::tokens::Face;
use gx_front::ir::tokens::TokenFace;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use std::collections::BTreeMap;

/// Writes `ids[J]` over every `CREATE_TOKEN` placeholder `#J` of `ops`.
fn patch(ops: &mut [Op], ids: &[u16]) -> Result<(), String> {
    for op in ops.iter_mut() {
        let Ok(mut ins) = Instr::decode(*op) else {
            continue;
        };
        if ins.op != Opcode::CreateToken {
            continue;
        }
        let Some(Arg::Imm(j)) = ins.args.get(1).copied() else {
            return Err("token placeholder is not an immediate".into());
        };
        let id = *ids
            .get(usize::from(j))
            .ok_or_else(|| format!("token placeholder #{j} has no face"))?;
        if let Some(b) = ins.args.get_mut(1) {
            *b = Arg::Imm(id);
        }
        *op = ins.encode().map_err(|e| format!("{e:?}"))?;
    }
    Ok(())
}

/// The program's token faces under construction.
#[derive(Default)]
struct Table {
    ids: BTreeMap<TokenFace, u16>,
    names: BTreeMap<String, u32>,
    rows: Vec<Row>,
    row_names: Vec<u32>,
}

impl Table {
    fn id(&mut self, f: &Face, first: usize) -> Result<u16, String> {
        if let Some(&id) = self.ids.get(&f.key) {
            return Ok(id);
        }
        let id = u16::try_from(first + self.rows.len() + 1).map_err(|e| e.to_string())?;
        self.ids.insert(f.key.clone(), id);
        let name = *self.names.entry(f.name.clone()).or_insert(u32::from(id));
        self.rows.push((*f.row).clone());
        self.row_names.push(name);
        Ok(id)
    }

    fn ids(&mut self, faces: &[Face], first: usize) -> Result<Vec<u16>, String> {
        faces.iter().map(|f| self.id(f, first)).collect()
    }
}

/// Appends the token faces of `rows` and links their placeholders; the name
/// id of each appended row.
pub fn link(rows: &mut Vec<Row>) -> Result<Vec<u32>, String> {
    let first = rows.len();
    let mut t = Table::default();
    for r in rows.iter_mut() {
        if r.tokens.is_empty() {
            continue;
        }
        let tokens = core::mem::take(&mut r.tokens);
        let ids = t.ids(&tokens.spell, first)?;
        patch(&mut r.ops, &ids)?;
        for (a, faces) in r.abilities.iter_mut().zip(&tokens.abilities) {
            let ids = t.ids(faces, first)?;
            patch(&mut a.ops, &ids)?;
        }
        for (tr, faces) in r.triggers.iter_mut().zip(&tokens.triggers) {
            let ids = t.ids(faces, first)?;
            patch(&mut tr.ops, &ids)?;
        }
        r.tokens = tokens;
    }
    rows.extend(t.rows);
    Ok(t.row_names)
}
