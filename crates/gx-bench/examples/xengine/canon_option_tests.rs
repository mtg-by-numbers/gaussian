//! A resolving instruction's numbered options (CR 608.2d, 700.2) encode as
//! MODE ordinals, as the follower's modal ask does. Split out of
//! `canon_encoding_tests.rs`, whose book it uses.

use super::*;

#[test]
fn resolution_option_choose_is_a_mode_list() {
    let book = EncBook::new();
    let s0_main = vec![CARD_OPTION; 20];
    let other_main = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&s0_main, &empty_cmd, &s0_main, &other_main, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 400, true);
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    assert!(
        !out.trace_lines.contains("unsupported plain choose"),
        "{}",
        out.trace_lines
    );
    let decs = parsed_decisions_with_opts(&out.trace_lines);
    let (_, opts) = decs
        .iter()
        .find(|(r, opts)| {
            r.kind == kind::CHOOSE
                && !opts.is_empty()
                && opts.iter().all(|&o| unpack(o).act == act::MODE)
        })
        .expect("expected an option CHOOSE decision of MODE options");
    let vals: Vec<u16> = opts.iter().map(|&o| unpack(o).x).collect();
    assert_eq!(vals, [0, 1, 2]);
}
