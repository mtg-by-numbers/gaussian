//! Compiling `Effect::CreateTokenCopies` (M1P-6; CR 707.2, 701.7a, 111.2):
//! `CREATE_TOKEN_COPY dst, of, who` once per token, a fixed count up to four
//! unrolled in one batch, a larger or computed count a countdown loop in one
//! batch, and a count of zero nothing.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Colour, ObjRef, PlayerRef};
use gx_ir::tokens::{CopyExcept, CopyTokens};
use gx_ir::value::Value;
use gx_prog::copy::{self, CopyExcept as ProgCopyExcept};

fn copies_with(count: i32, except: CopyExcept) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::CreateTokenCopies(Box::new(CopyTokens {
            count: Value::Fixed(count),
            who: PlayerRef::You,
            of: ObjRef::Source,
            except,
            tapped: false,
        }))],
        ..Default::default()
    }
}

fn copies(count: i32) -> Body {
    copies_with(count, CopyExcept::default())
}

fn ops(b: &Body) -> String {
    let got = routine::compile(b, &Subtypes::default()).expect("compiles");
    format!("{:?}", got.ops)
}

fn text(t: &str) -> String {
    format!("{:?}", assemble_text(t).expect("expected text assembles"))
}

/// CR 707.2, 701.7a: one token that copies the object, its creator's.
#[test]
fn one_copy_is_one_create_token_copy() {
    let want = text("CREATE_TOKEN_COPY r0, ctx.self, ctx.controller\nRET");
    assert_eq!(ops(&copies(1)), want);
}

/// CR 701.7a, 608.2c: three copies are made in one batch.
#[test]
fn three_copies_are_unrolled_in_one_batch() {
    let op = "CREATE_TOKEN_COPY r0, ctx.self, ctx.controller";
    let want = text(&format!("BATCH_OPEN\n{op}\n{op}\n{op}\nBATCH_CLOSE\nRET"));
    assert_eq!(ops(&copies(3)), want);
}

/// CR 701.7a: five copies (a kicked "five of those tokens instead") run a
/// countdown loop that creates five.
#[test]
fn five_copies_loop_five_times() {
    let want = text(
        "BATCH_OPEN\nLOAD r1, #5\nLE r2, r1, #0\nJUMP_IF r2, #7\n\
         CREATE_TOKEN_COPY r0, ctx.self, ctx.controller\nSUB r1, r1, #1\nJUMP #2\n\
         BATCH_CLOSE\nRET",
    );
    assert_eq!(ops(&copies(5)), want);
}

/// A count of zero creates nothing (CR 107.1b).
#[test]
fn zero_copies_compile_to_nothing() {
    assert_eq!(ops(&copies(0)), text("RET"));
}

/// CR 707.9b, 702.129a, 702.128a: copy exceptions compile to templates and
/// `CREATE_TOKEN_COPY_EXCEPT`; more than four added subtypes refuses.
#[test]
fn copy_exceptions_compile_to_templates_and_op() {
    let st = Subtypes::default();
    let zombie = st.id("Zombie").unwrap();
    let mk = |c, pt| CopyExcept {
        set_colours: Some(vec![c]),
        add_subtypes: vec!["Zombie".into()],
        set_pt: pt,
        no_mana_cost: true,
        ..CopyExcept::default()
    };
    let (sc, sp, nc) = (copy::flag::SET_COLOURS, copy::flag::SET_PT, copy::flag::NO_COST);
    let want = |flags, c, (power, toughness)| {
        vec![ProgCopyExcept { flags, colours: 1 << (c as u8), power, toughness, add_subtypes: [zombie, 0, 0, 0, 0, 0], ..ProgCopyExcept::NONE }]
    };
    let et = routine::compile(&copies_with(1, mk(Colour::B, Some((4, 4)))), &st).unwrap();
    assert_eq!(et.copy_excepts, want(sc | sp | nc, Colour::B, (4, 4)));
    let packed = copy::pack_op(0, false, 1);
    assert_eq!(format!("{:?}", et.ops), text(&format!("CREATE_TOKEN_COPY_EXCEPT #{packed}, ctx.self, ctx.controller\nRET")));
    let emb = routine::compile(&copies_with(1, mk(Colour::W, None)), &st).unwrap();
    assert_eq!(emb.copy_excepts, want(sc | nc, Colour::W, (0, 0)));
    let bad = CopyExcept {
        add_subtypes: ["Zombie", "Goblin", "Elf", "Wizard", "Warrior", "Cat", "Dog"].map(Into::into).to_vec(),
        ..CopyExcept::default()
    };
    assert_eq!(routine::compile(&copies_with(1, bad), &st).unwrap_err(), "engine:copy exception subtypes");
}

/// CR 707.9a, 707.9b: added types, removed supertypes and plain keywords
/// compile to template bits; a tapped plain copy is `CREATE_TOKEN_COPY_TAPPED`
/// and a tapped exception copy sets the op's tapped bit.
#[test]
fn type_supertype_keyword_exceptions_and_tapped_entry_compile() {
    use gx_ir::filter::{CardType, Supertype};
    use gx_ir::keyword::Keyword;
    let st = Subtypes::default();
    let ex = CopyExcept {
        add_types: vec![CardType::Artifact, CardType::Creature],
        remove_supertypes: vec![Supertype::Legendary],
        add_keywords: vec![Keyword::Haste],
        ..CopyExcept::default()
    };
    let mut body = copies_with(1, ex);
    let Some(Effect::CreateTokenCopies(k)) = body.effects.first_mut() else {
        panic!("one copy effect");
    };
    k.tapped = true;
    let et = routine::compile(&body, &st).unwrap();
    let want = ProgCopyExcept {
        add_types: (1 << CardType::Artifact as u16) | (1 << CardType::Creature as u16),
        remove_supertypes: 1 << Supertype::Legendary as u8,
        add_keywords: gx_compile::layout::keyword_bit(Keyword::Haste),
        ..ProgCopyExcept::NONE
    };
    assert_eq!(et.copy_excepts, vec![want]);
    let packed = copy::pack_op(0, true, 1);
    assert_eq!(
        format!("{:?}", et.ops),
        text(&format!("CREATE_TOKEN_COPY_EXCEPT #{packed}, ctx.self, ctx.controller\nRET"))
    );
    let mut plain = copies(1);
    let Some(Effect::CreateTokenCopies(k)) = plain.effects.first_mut() else {
        panic!("one copy effect");
    };
    k.tapped = true;
    assert_eq!(
        ops(&plain),
        text("CREATE_TOKEN_COPY_TAPPED r0, ctx.self, ctx.controller\nRET")
    );
}

/// CR 707.9b: a name rides beside its template as a string (the program's link
/// makes it an id); two names are two templates, no name is the empty string.
#[test]
fn a_name_is_carried_beside_its_template() {
    let named = |n: Option<&str>| CopyExcept {
        name: n.map(str::to_owned),
        set_pt: Some((4, 4)),
        ..CopyExcept::default()
    };
    let st = Subtypes::default();
    let a = routine::compile(&copies_with(1, named(Some("Stand In"))), &st).expect("compiles");
    assert_eq!((a.copy_excepts.len(), a.copy_names.as_slice()), (1, ["Stand In".to_owned()].as_slice()));
    let b = routine::compile(&copies_with(1, named(None)), &st).expect("compiles");
    assert_eq!(b.copy_names, vec![String::new()]);
    assert_eq!(a.copy_excepts, b.copy_excepts, "the name is not in the template until linked");
}

/// CR 122.6, 614.1c: what the tokens enter with is one event with them, behind each creation; the number is
/// read once, before it.
#[test]
fn copies_that_enter_with_counters_are_one_batch_with_them() {
    use gx_ir::{effect::Counter, filter::ObjSet};
    let with = |n: i32, count: Value| {
        let mut b = copies(n);
        b.effects.push(Effect::AddCounters {
            on: ObjSet::Entering(0),
            counter: Counter::PlusOne,
            count,
        });
        ops(&b)
    };
    let each = "CREATE_TOKEN_COPY r0, ctx.self, ctx.controller\nADD_COUNTERS r0, #257, ";
    let batch = |body: String| text(&format!("BATCH_OPEN\n{body}\nBATCH_CLOSE\nRET"));
    assert_eq!(with(1, Value::Fixed(2)), batch(format!("{each}#2")));
    assert_eq!(with(2, Value::Fixed(2)), batch(format!("{each}#2\n{each}#2")));
    let five = with(5, Value::Fixed(2));
    assert_eq!(five.matches("CREATE_TOKEN_COPY").count(), five.matches("ADD_COUNTERS").count(), "{five}");
}
