//! Which delayed triggers read their source, and which a routine makes (CR 603.7d;
//! docs/hld/08-triggers.md, "Delayed triggers").

gx_alloc::install!();

use gx_prog::delayed::{ONCE, PROGRAM, made_by, reads_source};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target};

fn ops(text: &str) -> [Op; 4] {
    let mut ops = [Op::ZERO; 4];
    assemble(&format!("{text}\nRET"), &mut ops).expect("the text");
    ops
}

/// The source is read when it deals the damage, not when it is dealt damage or is only tapped.
#[test]
fn a_body_that_deals_its_sources_damage_reads_it() {
    let reads = |text: &str| {
        reads_source(&Spell {
            ops: &ops(text),
            ..Spell::default()
        })
    };
    assert!(reads("DEAL_DAMAGE ctx.self, r1, #2"));
    assert!(!reads("DEAL_DAMAGE r1, ctx.self, #2"));
    assert!(!reads("TAP ctx.self"));
}

/// Protection from a quality of the source is asked of each target (CR 702.16b).
#[test]
fn a_body_with_a_target_reads_its_source() {
    let one = [Target::default()];
    assert!(reads_source(&Spell {
        targets: &one,
        ops: &ops("TAP r0"),
        ..Spell::default()
    }));
}

/// A `DELAY` of a card's own trigger names its row; one of an engine routine names none.
#[test]
fn a_routine_names_the_delayed_triggers_it_makes() {
    let text = format!("DELAY #3, #{PROGRAM}, #{ONCE}\nDELAY #1, #8, #{ONCE}");
    assert!(made_by(&ops(&text)).eq([3]));
}
