//! `gx-compile::mech::annihilator`: annihilator N (CR 702.86a, 702.86b, 508.5).
//!
//! Each instance compiles to its own `On::Attacks` (`this::SOURCE`) trigger row.
//! The defending player is read via `GET #DEFENDING` (CR 508.5, 508.7a, 113.7a).

use crate::filter::Refusal;
use crate::layout::{Row, TriggerRow};
use crate::routine;
use gx_prog::filter::prop;
use gx_prog::spell::{MAX_TRIGGERS, On, seat, this};

/// Compiles one annihilator N instance into an `On::Attacks` trigger row.
pub(crate) fn trigger_row(n: u8) -> Result<TriggerRow, Refusal> {
    if !(1..=127).contains(&n) {
        return Err("engine:annihilator amount".into());
    }
    let count = if crate::toggle::on("annihilator-count-one") {
        1
    } else {
        n
    };
    let pf = gx_prog::filter::Filter::ANY;
    let mut words = vec![0u32; pf.words()];
    pf.encode(&mut words);
    let mut lines = vec![format!("GET r0, ctx.self, #{}", prop::DEFENDING)];
    if count > 1 {
        lines.push(format!("ADD r0, r0, #{}", u32::from(count) << 8));
    }
    lines.extend([
        "CHOOSE_OBJ r0, #0, r0".into(),
        "MOVE_SET s0, #3, #2".into(),
        "RET".into(),
    ]);
    Ok(TriggerRow {
        on: On::Attacks,
        seat: seat::ANY,
        this: this::SOURCE,
        filter: gx_prog::filter::Filter::ANY,
        ops: routine::assemble_text(&lines.join("\n"))?,
        words,
        // 1 set register (`s0`, high nibble) and 1 scalar register (`r0`).
        regs: (1 << 4) | 1,
        ..TriggerRow::default()
    })
}

/// Pushes one annihilator N trigger onto `row` (CR 702.86a, 702.86b).
pub(crate) fn keyword(n: u8, row: &mut Row) -> Result<(), Refusal> {
    if crate::toggle::on("annihilator-not-compiled") {
        return Ok(());
    }
    if row.triggers.len() == usize::from(MAX_TRIGGERS) {
        return Err("engine:triggers per face".into());
    }
    row.triggers.push(trigger_row(n)?);
    Ok(())
}
