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
