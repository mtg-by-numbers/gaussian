//! `gx-core::control::leave::grantees`: who a `ce` record gives control to (13 "Leave").
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md).

/// The seats a `ce` record's layer-2 parts give control to (CR 613.1b):
/// a part's seat operand, its `regs` seat, or the effect's controller. The
/// record's parts run from its first part to the routine's last (06).
pub(super) fn grantees(
    prog: &dyn gx_view::ce::part::Program,
    routine: u16,
    part: u8,
    ctl: u8,
    regs: [i16; 3],
) -> u8 {
    use gx_view::ce::part::Op;
    (0..8u8)
        .map_while(|i| gx_view::ce::part_of(prog, routine, part.wrapping_add(i)))
        .filter(|p| p.op == Op::Control)
        .fold(0u8, |m, p| {
            let seat = p.control_seat(ctl, Some(regs));
            m | seat.map_or(0, |s| 1u8.checked_shl(u32::from(s)).unwrap_or(0))
        })
}
