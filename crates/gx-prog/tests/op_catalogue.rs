//! The op table equals 02's "Op catalogue" (docs/hld/02-ir-program-filters.md),
//! the way tools/spike/spec_check.py holds docs/hld/spec/ to 03: every opcode in
//! the enum has a row and every row an opcode, with the same number, operand
//! slots, read facets, chars fields and emitted kinds, and the per-group bar
//! chart counts the table.

gx_alloc::install!();

use gx_prog::op::spec::{EventKind, chars_field, facet};
use gx_prog::op::{OpGroup, Opcode, Slot, TABLE};

const DOC: &str = include_str!("../../../docs/hld/02-ir-program-filters.md");

fn section() -> &'static str {
    let start = DOC
        .find("### Op catalogue")
        .expect("02 has an Op catalogue section");
    let rest = &DOC[start..];
    let end = rest
        .find("**Semantics the table cannot show.**")
        .expect("catalogue ends at Semantics");
    &rest[..end]
}

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn ticks(cell: &str) -> Vec<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}

fn slot(cell: &str) -> Slot {
    if cell == "-" {
        return Slot::None;
    }
    let name = ticks(cell)
        .first()
        .copied()
        .unwrap_or_else(|| panic!("slot cell {cell:?}"));
    *Slot::ALL
        .iter()
        .find(|s| s.name() == name)
        .unwrap_or_else(|| panic!("unknown slot {name:?}"))
}

fn kind(name: &str) -> EventKind {
    (0..128u8)
        .filter_map(EventKind::from_u8)
        .find(|k| k.name() == name)
        .unwrap_or_else(|| panic!("{name:?} is not an event kind of 03"))
}

struct Row {
    name: String,
    code: u8,
    slots: [Slot; 3],
    reads: u64,
    chars: u16,
    emits: u128,
}

fn rows() -> Vec<Row> {
    let mut out = Vec::new();
    for line in section().lines() {
        let c = cells(line);
        if c.len() != 9 || !c[1].starts_with("0x") {
            continue;
        }
        let name = ticks(c[0])[0].to_string();
        let code = u8::from_str_radix(&c[1][2..], 16).expect("hex opcode");
        let (mut reads, mut chars) = (0u64, 0u16);
        for t in ticks(c[5]) {
            if let Some(b) = facet::NAMES.iter().position(|n| *n == t) {
                reads |= 1 << b;
            } else if let Some(b) = chars_field::NAMES.iter().position(|n| *n == t) {
                chars |= 1 << b;
            } else {
                panic!("{name}: {t:?} is neither a store facet nor a chars field");
            }
        }
        let emits = ticks(c[6])
            .into_iter()
            .fold(0u128, |m, k| m | kind(k).mask());
        let slots = [slot(c[2]), slot(c[3]), slot(c[4])];
        out.push(Row {
            name,
            code,
            slots,
            reads,
            chars,
            emits,
        });
    }
    out
}

#[test]
fn every_opcode_has_a_row_and_every_row_an_opcode() {
    let rows = rows();
    assert_eq!(rows.len(), TABLE.len(), "catalogue rows vs op table");
    for info in TABLE.iter() {
        assert!(
            rows.iter().any(|r| r.name == info.name),
            "{} is not in 02's catalogue",
            info.name
        );
    }
    for r in &rows {
        let op =
            Opcode::from_name(&r.name).unwrap_or_else(|| panic!("{} is not an opcode", r.name));
        assert_eq!(op as u8, r.code, "{}: opcode", r.name);
    }
}

#[test]
fn rows_match_the_op_table() {
    for r in rows() {
        let info = Opcode::from_u8(r.code).expect("opcode").info();
        assert_eq!(info.name, r.name);
        assert_eq!(info.slots, r.slots, "{}: operand slots", r.name);
        // The catalogue's two rules: obj reads INCARNATION, dst emits FrameSet.
        let mut reads = r.reads;
        if r.slots.contains(&Slot::Obj) {
            reads |= facet::INCARNATION;
        }
        let mut emits = r.emits;
        if r.slots.contains(&Slot::Dst) {
            emits |= EventKind::FrameSet.mask();
        }
        assert_eq!(info.reads, reads, "{}: read facets", r.name);
        assert_eq!(info.chars_reads, r.chars, "{}: chars fields", r.name);
        assert_eq!(info.emits, emits, "{}: emitted kinds", r.name);
    }
}

/// CR 400.7, 608.2b, 608.2h: `OpInfo::idle` names object operands alone. The source of damage is none of them (its last
/// looks are asked, CR 608.2h), and neither is what an exile moves (CR 400.7e: it is found where it went).
#[test]
fn an_idle_operand_is_an_object() {
    for info in TABLE.iter() {
        for (i, s) in info.slots.iter().enumerate() {
            let idle = info.idle >> i & 1 != 0;
            assert!(!idle || *s == Slot::Obj, "{}: operand {i}", info.name);
        }
        assert_eq!(info.idle >> 3, 0, "{}: three operands", info.name);
    }
    assert_eq!(Opcode::DealDamage.info().idle, 2);
    assert_eq!(Opcode::Exile.info().idle, 0);
}

#[test]
fn group_chart_counts_the_table() {
    let s = section();
    let chart = &s[s.find("title \"Ops per op group\"").expect("group chart")..];
    let bar = chart
        .lines()
        .find(|l| l.trim().starts_with("bar ["))
        .expect("bar line");
    let inner = bar.trim().trim_start_matches("bar [").trim_end_matches(']');
    let counts: Vec<usize> = inner
        .split(',')
        .map(|n| n.trim().parse().expect("count"))
        .collect();
    assert_eq!(counts.len(), OpGroup::ALL.len());
    for (g, n) in OpGroup::ALL.iter().zip(counts) {
        assert_eq!(
            TABLE.iter().filter(|i| i.group == *g).count(),
            n,
            "{} ops",
            g.name()
        );
    }
    let total = format!("{} ops, against", TABLE.len());
    assert!(s.contains(&total), "the catalogue's op total is stale");
}

/// CR 609.7a: a body row names one of the last three registers for its chosen source, and keeps the rest of its form.
#[test]
fn a_body_row_names_the_register_of_its_chosen_source() {
    use gx_prog::op::{SHIELD_BODY_ONCE, SHIELD_PLAIN, body_chosen_reg, body_ends, with_body_chosen_reg, with_body_ends};
    let form = with_body_ends(5 | SHIELD_BODY_ONCE, 3).expect("a body row");
    assert_eq!(body_chosen_reg(form), None);
    for reg in 5..8 {
        let with = with_body_chosen_reg(form, reg).expect("one of the last three");
        assert_eq!((body_chosen_reg(with), body_ends(with), with & !(3 << 8)), (Some(reg), Some(3), form));
    }
    assert_eq!((with_body_chosen_reg(form, 4), with_body_chosen_reg(form, 8)), (None, None));
    assert_eq!((with_body_chosen_reg(SHIELD_PLAIN, 5), body_chosen_reg(SHIELD_PLAIN | 3 << 8)), (None, None));
}
