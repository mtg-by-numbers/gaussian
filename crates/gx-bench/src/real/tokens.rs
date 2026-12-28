//! `gx-bench::real::tokens`: the token faces of the real-card program (CR
//! 111.3, 111.4; `gx_compile::tokens`).
//!
//! [`link`] gives every distinct token face the cards' routines create one
//! card id of its own past the cards (deduplicated per program by its
//! recipe and whether it enters tapped), appends its row, and writes that id over each `CREATE_TOKEN`
//! placeholder (`#J`, the routine's J-th token-making effect). Names: a
//! card's name id is its card id; a token's is the card id of the first
//! token face with the same name (CR 111.4: two recipes with the same
//! subtypes share a name). Build time only: the armed engine reads rows by
//! reference.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_compile::tokens::Face;
use gx_front::ir::tokens::TokenFace;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use std::collections::BTreeMap;

/// Writes `ids[J]` over every `CREATE_TOKEN` placeholder `#J` (argument 1)
/// and every `CREATE_EMBLEM` placeholder `#J` (argument 0) of `ops`.
fn patch(ops: &mut [Op], ids: &[u16]) -> Result<(), String> {
    for op in ops.iter_mut() {
        let Ok(mut ins) = Instr::decode(*op) else {
            continue;
        };
        // A token's card is argument 1, an emblem's argument 0 (CR 114.1).
        let at = match ins.op {
            Opcode::CreateToken | Opcode::CreateTokenSized => 1,
            Opcode::CreateEmblem => 0,
            // The Ring's emblem (CR 701.54c) is the third operand of the
            // `DESIGNATE seat, RING_TEMPT_STEP` of a tempt, and only there.
            Opcode::Designate
                if ins.args.get(1)
                    == Some(&Arg::Imm(u16::from(
                        gx_compile::routine::keyword_act::RING_TEMPT_STEP,
                    ))) =>
            {
                2
            }
            _ => continue,
        };
        let Some(Arg::Imm(j)) = ins.args.get(at).copied() else {
            return Err("token placeholder is not an immediate".into());
        };
        let id = *ids
            .get(usize::from(j))
            .ok_or_else(|| format!("token placeholder #{j} has no face"))?;
        if let Some(b) = ins.args.get_mut(at) {
            *b = Arg::Imm(id);
        }
        *op = ins.encode().map_err(|e| format!("{e:?}"))?;
    }
    Ok(())
}

/// The program's token faces under construction.
#[derive(Default)]
struct Table {
    ids: BTreeMap<(TokenFace, bool, bool), u16>,
    names: BTreeMap<String, u32>,
    rows: Vec<Row>,
    row_names: Vec<u32>,
    /// The back rows of the transforming token faces, in token order (CR
    /// 111.10i): the caller appends them after the cards' back faces.
    backs: Vec<Row>,
    /// Per token row, whether it has a back row in `backs`.
    has_back: Vec<bool>,
    /// The face linked now is one of the table's own: a token's, not a card's.
    nested: bool,
    /// Per token row, the names its faces print ([`Linked::printed`]).
    printed: Vec<Vec<String>>,
    /// The token rows that are a card's, tapped (CR 111.11): each row's place
    /// and the card, filled once the card's row is linked.
    of_cards: Vec<(usize, u16)>,
}

impl Table {
    fn id(&mut self, f: &Face, first: usize, st: &Subtypes) -> Result<u16, String> {
        // Wrong link (scenario mutant, CR 111.3): what a token's ability makes is the first face.
        if self.nested && gx_compile::toggle::on("nested-token-is-the-first-face") {
            return u16::try_from(first + 1).map_err(|e| e.to_string());
        }
        // CR 111.11: a token named by a card's name is that card. One that
        // enters tapped needs a row of its own to say so (CR 614.1d).
        // Scoped wrong link (CR 111.11): the name is all the token has.
        let of_card = f
            .key
            .card_named()
            .filter(|_| !gx_compile::toggle::on("named-token-is-a-name-alone"))
            .and_then(|n| gx_compile::tokens::named_card(n, st));
        if let Some(card) = of_card.filter(|_| !f.tapped) {
            return Ok(card);
        }
        // A tapped and an untapped token of one recipe are two faces (CR 614.1d).
        let key = (f.key.clone(), f.tapped, f.emblem);
        if let Some(&id) = self.ids.get(&key) {
            return Ok(id);
        }
        let id = u16::try_from(first + self.rows.len() + 1).map_err(|e| e.to_string())?;
        self.ids.insert(key, id);
        // An emblem has no name (CR 114.3): name id 0, shared with no token.
        // A token whose name matches a card or a `Filter::Named` already
        // resolved in `st` takes that name id (CR 201.2a, 111.4).
        let name = if f.emblem {
            0
        } else if let Some(card) = of_card {
            u32::from(card)
        } else if let Some(known) = st.card_name(&f.name) {
            u32::from(known)
        } else {
            *self.names.entry(f.name.clone()).or_insert(u32::from(id))
        };
        if let Some(card) = of_card {
            self.of_cards.push((self.rows.len(), card));
        }
        self.rows.push((*f.row).clone());
        self.row_names.push(name);
        self.has_back.push(f.back.is_some());
        let faces = std::iter::once(&f.name).chain(f.back.iter().map(|b| &b.name));
        self.printed.push(if f.emblem {
            Vec::new()
        } else {
            faces.cloned().collect()
        });
        if let Some(b) = &f.back {
            self.backs.push((*b.row).clone());
        }
        Ok(id)
    }

    fn ids(&mut self, faces: &[Face], first: usize, st: &Subtypes) -> Result<Vec<u16>, String> {
        faces.iter().map(|f| self.id(f, first, st)).collect()
    }
}

/// The linked token faces: the name id of each appended row, and for each
/// card (by row index) the card id of the token each of its replacement
/// riders creates (`Program::repl_token`; CR 614.1a, 111.1).
pub struct Linked {
    /// The name id of each appended token row.
    pub names: Vec<u32>,
    /// Per input row, its riders' token card ids, in rider order.
    pub riders: Vec<Vec<u16>>,
    /// Per appended token row, whether it is a transforming token (CR 111.10i):
    /// its back row is among the rows `link` appended to the back faces, in
    /// token order after the cards' own.
    pub has_back: Vec<bool>,
    /// Per appended token row, the names of its faces, front first (CR 111.4); an emblem, which
    /// has no name (CR 114.3), has none.
    pub printed: Vec<Vec<String>>,
}

/// Links one row's token placeholders, `first` rows being before the tokens;
/// the token card id of each of its replacement riders.
fn link_row(r: &mut Row, t: &mut Table, first: usize, st: &Subtypes) -> Result<Vec<u16>, String> {
    if r.tokens.is_empty() {
        return Ok(Vec::new());
    }
    let tokens = core::mem::take(&mut r.tokens);
    let ids = t.ids(&tokens.spell, first, st)?;
    patch(&mut r.ops, &ids)?;
    for (a, faces) in r.abilities.iter_mut().zip(&tokens.abilities) {
        let ids = t.ids(faces, first, st)?;
        patch(&mut a.ops, &ids)?;
    }
    for (tr, faces) in r.triggers.iter_mut().zip(&tokens.triggers) {
        let ids = t.ids(faces, first, st)?;
        patch(&mut tr.ops, &ids)?;
    }
    let riders = t.ids(&tokens.repl, first, st)?;
    r.tokens = tokens;
    Ok(riders)
}

/// Appends the token faces of `rows` and of `backs` (the back faces, which
/// the caller appends after the tokens) and links their placeholders, then
/// those of the appended faces themselves, in the order they were appended: a
/// token's own ability may make tokens (CR 111.3). The back rows of
/// transforming tokens (CR 111.10i) are pushed to the end of `backs`, after
/// the cards' own. The riders come back in final row order: the cards, the
/// tokens, the back faces.
pub fn link(rows: &mut Vec<Row>, backs: &mut Vec<Row>) -> Result<Linked, String> {
    link_named(rows, backs, &Subtypes::default())
}

/// [`link`] with `st`'s recorded card and filter-resolved names so a token
/// whose name matches a card or a `Filter::Named` takes the same name id
/// (CR 201.2a, 111.4).
pub fn link_named(
    rows: &mut Vec<Row>,
    backs: &mut Vec<Row>,
    st: &Subtypes,
) -> Result<Linked, String> {
    let first = rows.len();
    let mut t = Table::default();
    let mut riders = Vec::with_capacity(first + backs.len());
    for r in rows.iter_mut() {
        riders.push(link_row(r, &mut t, first, st)?);
    }
    let mut back_riders = Vec::with_capacity(backs.len());
    for r in backs.iter_mut() {
        back_riders.push(link_row(r, &mut t, first, st)?);
    }
    // Each step links one face the table holds; a face it adds is linked by a
    // later step. Faces are finite trees, so the table stops growing.
    t.nested = true;
    let (mut token_riders, mut done_backs) = (Vec::new(), 0);
    while token_riders.len() < t.rows.len() || done_backs < t.backs.len() {
        if let Some(mut r) = t.rows.get_mut(token_riders.len()).map(core::mem::take) {
            let own = link_row(&mut r, &mut t, first, st)?;
            t.rows[token_riders.len()] = r;
            token_riders.push(own);
        } else {
            let mut r = core::mem::take(&mut t.backs[done_backs]);
            back_riders.push(link_row(&mut r, &mut t, first, st)?);
            t.backs[done_backs] = r;
            done_backs += 1;
        }
    }
    // Every placeholder of the card's row is written by now.
    for &(at, card) in &t.of_cards {
        let from = usize::from(card) - 1;
        let mut row = rows
            .get(from)
            .cloned()
            .ok_or_else(|| format!("token of card {card}: no such row"))?;
        // Scoped wrong link (CR 614.1d): it enters as the card itself would.
        row.enter.made_tapped = !gx_compile::toggle::on("named-token-untapped");
        t.rows[at] = row;
        token_riders[at] = riders[from].clone();
    }
    if token_riders
        .iter()
        .chain(&back_riders)
        .any(|v| !v.is_empty())
    {
        riders.extend(token_riders);
        riders.extend(back_riders);
    }
    rows.extend(t.rows);
    backs.extend(t.backs);
    Ok(Linked {
        names: t.row_names,
        riders,
        has_back: t.has_back,
        printed: t.printed,
    })
}
