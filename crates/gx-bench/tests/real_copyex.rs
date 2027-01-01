//! The program's copy-exception table (CR 707.9b): two routines that both name
//! local template 1 with different exceptions keep their own after linking
//! (`gx_bench::real::copyex`); the packed register and tapped bit survive;
//! an id the routine's list lacks is an error. Hand-built rows, no card data.

gx_alloc::install!();

use gx_bench::real::copyex::{Names, link};
use gx_compile::layout::{AbilityRow, Row, TriggerRow};
use gx_compile::routine::assemble_text;
use gx_prog::copy::{self, CopyExcept, flag};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};

fn names() -> Names {
    Names::new(["First Card", "Second Card"], 10)
}

fn ex(colours: u8, pt: Option<i16>) -> CopyExcept {
    let mut e = CopyExcept::NONE;
    e.flags = flag::SET_COLOURS;
    e.colours = colours;
    if let Some(p) = pt {
        e.flags |= flag::SET_PT;
        (e.power, e.toughness) = (p, p);
    }
    e
}

fn ops(reg: u8, tapped: bool, local: u16) -> Vec<Op> {
    let packed = copy::pack_op(reg, tapped, local);
    assemble_text(&format!(
        "CREATE_TOKEN_COPY_EXCEPT #{packed}, ctx.self, ctx.controller\nRET"
    ))
    .expect("assembles")
}

/// A copy of a stack object with exceptions (CR 707.9, 707.10) under template 1 of its routine.
fn stack_copy(reg: u8, retarget: bool, e: CopyExcept) -> Row {
    let packed = copy::pack_op(reg, retarget, 1);
    Row {
        ops: assemble_text(&format!(
            "COPY_STACK_OBJECT_EXCEPT #{packed}, r0, ctx.controller\nRET"
        ))
        .expect("assembles"),
        copy_excepts: vec![e],
        ..Row::default()
    }
}

/// The `(reg, tapped, template)` of the one copy op of `ops`.
fn read(ops: &[Op]) -> (u8, bool, u16) {
    let ins = ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .find(|i| {
            matches!(
                i.op,
                Opcode::CreateTokenCopyExcept | Opcode::CopyStackObjectExcept
            )
        })
        .expect("a copy op");
    let Some(Arg::Imm(a)) = ins.args.first().copied() else {
        panic!("immediate operand")
    };
    (copy::op_reg(a), copy::op_tapped(a), copy::op_template(a))
}

fn spell(reg: u8, tapped: bool, e: CopyExcept) -> Row {
    Row {
        ops: ops(reg, tapped, 1),
        copy_excepts: vec![e],
        ..Row::default()
    }
}

#[test]
fn two_routines_with_local_id_one_keep_their_own_exception() {
    let (small, black) = (ex(0, Some(1)), ex(0b00100, None));
    let mut rows = vec![spell(1, false, small), spell(3, true, black)];
    let mut backs = vec![spell(2, false, small)];
    let t = link(&mut rows, &mut backs, &mut names()).expect("links");
    assert_eq!(t.len(), 2, "the repeated exception is one row");
    let (r0, r1, r2) = (read(&rows[0].ops), read(&rows[1].ops), read(&backs[0].ops));
    assert_eq!(t.get(r0.2), small);
    assert_eq!(t.get(r1.2), black);
    assert_ne!(r0.2, r1.2);
    assert_eq!(r0.2, r2.2, "equal exceptions share an id across rows and back faces");
    assert_eq!((r0.0, r0.1), (1, false));
    assert_eq!((r1.0, r1.1), (3, true), "register and tapped bit survive");
    assert!(rows[0].copy_excepts.is_empty());
}

#[test]
fn abilities_and_triggers_are_rewritten_too() {
    let (a, b) = (ex(1, None), ex(2, None));
    let ab = AbilityRow {
        ops: ops(1, false, 1),
        copy_excepts: vec![b],
        ..AbilityRow::default()
    };
    let tr = TriggerRow {
        ops: ops(2, true, 1),
        copy_excepts: vec![a],
        ..TriggerRow::default()
    };
    let mut rows = vec![spell(1, false, a)];
    rows[0].abilities.push(ab);
    rows[0].triggers.push(tr);
    let t = link(&mut rows, &mut [], &mut names()).expect("links");
    assert_eq!(t.get(read(&rows[0].ops).2), a);
    assert_eq!(t.get(read(&rows[0].abilities[0].ops).2), b);
    let trig = read(&rows[0].triggers[0].ops);
    assert_eq!(t.get(trig.2), a);
    assert_eq!((trig.0, trig.1), (2, true));
}

#[test]
fn an_id_missing_from_its_list_fails_the_build() {
    let mut row = spell(1, false, ex(1, None));
    row.ops = ops(1, false, 2);
    assert!(link(&mut [row], &mut [], &mut names()).is_err());
    let mut row = spell(1, false, ex(1, None));
    row.copy_excepts.clear();
    assert!(link(&mut [row], &mut [], &mut names()).is_err());
}

#[test]
fn more_templates_than_the_op_holds_fail_the_build() {
    let rows: Vec<Row> = (0..=i16::try_from(copy::MAX_TEMPLATES).unwrap())
        .map(|p| spell(1, false, ex(0, Some(p))))
        .collect();
    assert!(link(&mut rows.clone(), &mut [], &mut names()).is_err());
    let ok = &rows[..usize::from(copy::MAX_TEMPLATES)];
    assert!(link(&mut ok.to_vec(), &mut [], &mut names()).is_ok());
}

/// The copy of a stack object names its template as a token copy does, up to the last one: the
/// register and the flag beside it stay (CR 707.10c).
#[test]
fn a_stack_copy_keeps_its_register_and_flag_beside_the_last_template() {
    let last = i16::try_from(copy::MAX_TEMPLATES).unwrap();
    let mut rows: Vec<Row> = (1..last).map(|p| spell(1, false, ex(0, Some(p)))).collect();
    rows.push(stack_copy(7, true, ex(0b00100, None)));
    rows.push(stack_copy(6, false, ex(0, Some(1))));
    let t = link(&mut rows, &mut [], &mut names()).expect("links");
    let [.., high, low] = rows.as_slice() else {
        panic!("two stack copies")
    };
    assert_eq!(read(&high.ops), (7, true, copy::MAX_TEMPLATES));
    assert_eq!(t.get(copy::MAX_TEMPLATES), ex(0b00100, None));
    let (reg, retarget, template) = read(&low.ops);
    assert_eq!((reg, retarget), (6, false));
    assert_eq!(t.get(template), ex(0, Some(1)), "shared with the token copy's");
}

fn named(reg: u8, name: &str) -> Row {
    let mut r = spell(reg, false, CopyExcept::NONE);
    r.copy_names = vec![name.to_owned()];
    r
}

/// A copy's name is an id the program hands out (CR 707.9b, 201.2): a card's
/// name is that card's id, equal names share an id, others get fresh ones
/// past every row, and the name makes the template its own.
#[test]
fn a_name_is_an_id_and_equal_names_share_one() {
    let mut rows = vec![
        named(1, "Made Up"),
        named(2, "Second Card"),
        named(3, "Made Up"),
        named(4, "Other Made Up"),
        spell(5, false, CopyExcept::NONE),
    ];
    let t = link(&mut rows, &mut [], &mut names()).expect("links");
    let id = |i: usize| t.get(read(&rows[i].ops).2).name;
    assert_eq!(id(0), id(2), "equal names, equal id");
    assert_eq!(id(1), 2, "a card's name is the card's id");
    assert!(id(0) > 10 && id(3) > 10 && id(0) != id(3), "fresh ids past the rows");
    assert_eq!(id(4), 0, "no name keeps the copied one");
    assert_eq!(t.len(), 4, "the repeated name is one template");
    assert!(rows[0].copy_names.is_empty());
}
