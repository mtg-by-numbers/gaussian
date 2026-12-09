//! Compiling `Effect::CreateTokenCopies` (M1P-6; CR 707.2, 701.7a, 111.2):
//! `CREATE_TOKEN_COPY dst, of, who` once per token, a fixed count up to four
//! unrolled in one batch, a larger or computed count a countdown loop in one
//! batch, and a count of zero nothing.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{ObjRef, PlayerRef};
use gx_ir::tokens::CopyTokens;
use gx_ir::value::Value;

fn copies(count: i32) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::CreateTokenCopies(Box::new(CopyTokens {
            count: Value::Fixed(count),
            who: PlayerRef::You,
            of: ObjRef::Source,
        }))],
        ..Default::default()
    }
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

/// CR 707.9b, 702.129a, 702.128a: `CreateTokenCopiesExcept` emits deduplicated
/// `CREATE_TOKEN_COPY_EXCEPT`, falls back when empty, and refuses bad shapes.
#[test]
fn copy_exceptions_compile_dedup_fallback_and_refuse() {
    use gx_ir::filter::Colour;
    use gx_prog::copy_except::{CopyExcept as E, flag as f};

    let st = Subtypes::default();
    let z = st.id("Zombie").unwrap();
    let mk = |n, who, colours, sub: &[&str], pt, no_mana_cost| {
        let copy = Box::new(CopyTokens {
            count: Value::Fixed(n),
            who,
            of: ObjRef::Source,
        });
        let subtypes = sub.iter().map(|s| (*s).to_owned()).collect();
        Effect::CreateTokenCopiesExcept {
            copy,
            colours,
            subtypes,
            pt,
            no_mana_cost,
        }
    };
    let run = |effects| {
        routine::compile(
            &Body {
                effects,
                ..Default::default()
            },
            &st,
        )
    };
    let u = PlayerRef::You;
    let e1 = mk(1, u, Some(vec![Colour::B]), &["Zombie"], Some((4, 4)), true);
    let e2 = mk(2, u, Some(vec![Colour::W]), &["Zombie"], None, true);
    let got = run(vec![e1.clone(), e1, e2]).unwrap();
    let s1 = "CREATE_TOKEN_COPY_EXCEPT r0, ctx.self, #1";
    let s2 = "CREATE_TOKEN_COPY_EXCEPT r0, ctx.self, #2";
    let want = format!("{s1}\n{s1}\nBATCH_OPEN\n{s2}\n{s2}\nBATCH_CLOSE\nRET");
    assert_eq!(format!("{:?}", got.ops), text(&want));
    let f1 = f::SET_COLOURS | f::SET_PT | f::NO_MANA_COST;
    let t1 = E::new(f1, 4, (4, 4), [z, 0, 0, 0]);
    let t2 = E::new(f::SET_COLOURS | f::NO_MANA_COST, 1, (0, 0), [z, 0, 0, 0]);
    assert_eq!(got.copy_excepts, vec![t1, t2]);
    let plain = run(vec![mk(1, u, None, &[], None, false)]).unwrap();
    let plain_want = text("CREATE_TOKEN_COPY r0, ctx.self, ctx.controller\nRET");
    assert!(plain.copy_excepts.is_empty() && format!("{:?}", plain.ops) == plain_want);
    let e_who = run(vec![mk(1, PlayerRef::Target(0), None, &[], None, true)]);
    assert_eq!(e_who.unwrap_err(), "engine:copy exception controller");
    let five = &["A", "B", "C", "D", "E"];
    assert_eq!(
        run(vec![mk(1, u, None, five, None, false)]).unwrap_err(),
        "engine:copy exception subtypes"
    );
}
