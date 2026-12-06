//! `rows/2` (22 "The reference encoder"): its schema and hash are pinned,
//! it is `rows/1`'s columns then its own, its row references are named, and
//! it passes the kit after a seat has left a real four-seat Commander game.
//! Counts only, no card names; the game test skips, saying so, when the
//! release is absent.

gx_alloc::install!();

#[path = "relations/game.rs"]
mod game;

use game::{Dv, Game, St};
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::Outcome;
use gx_encode::kit;
use gx_encode::rows::{OBJECT2_W, OPTION_W, OPTION2_W, ROWS_1, ROWS_2, Rows2, SEAT2_W, TARGET_W};
use gx_encode::schema::RowRef;
use gx_encode::view::{Board, Pending, SeatView};
use gx_encode::{Registry, SeatEncoder};
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars::kw;

/// `rows/2` version 1 under `gxenc/3`.
const ROWS_2_HASH: u64 = 0x583e_e65c_f6c6_9437;

/// FNV-1a 64 over the 02-signature keyword names in bit order, each followed
/// by a 0 byte: what `keywords` and `keywords_hi` mean. A changed keyword
/// list is a new `rows/2` version.
const KEYWORD_NAMES: u64 = 0xf0ec_8333_cb3e_8302;

fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[test]
fn rows_2_is_rows_1_then_its_own_columns_and_its_hash_is_pinned() {
    assert_eq!(ROWS_2.check(), Ok(()));
    assert_eq!(ROWS_2.hash(), ROWS_2_HASH, "{:#018x}", ROWS_2.hash());
    assert_eq!(Rows2.schema(), &ROWS_2);
    let names: Vec<&str> = ROWS_2.blocks.iter().map(|b| b.name).collect();
    assert_eq!(names, ["game", "seats", "objects", "targets"]);
    for (one, two) in ROWS_1.blocks.iter().zip(ROWS_2.blocks) {
        assert_eq!(&two.cols[..one.cols.len()], one.cols, "{}", one.name);
        assert_eq!(one.rows, two.rows);
    }
    assert_eq!(
        &ROWS_2.options.cols[..usize::from(OPTION_W)],
        ROWS_1.options.cols
    );
    let widths: Vec<u16> = [SEAT2_W, OBJECT2_W, TARGET_W, OPTION2_W].into();
    assert_eq!(widths, [21, 30, 4, 12]);
    let reg = Registry::builtin();
    let listed: Vec<&str> = reg.list().iter().map(|e| e.schema().name).collect();
    assert_eq!(listed, ["rows/1", "rows/2"]);
    assert!(reg.resolve_seat("rows/2", ROWS_2_HASH).is_ok());
    assert_eq!(kw::COUNT, 48, "two Bits columns hold 48 keyword bits");
    let mut b = Vec::new();
    for n in kw::NAMES {
        b.extend_from_slice(n.as_bytes());
        b.push(0);
    }
    assert_eq!(fnv1a(&b), KEYWORD_NAMES, "{:#018x}", fnv1a(&b));
}

#[test]
fn rows_2_names_each_row_reference() {
    let mut refs = Vec::new();
    for b in ROWS_2.blocks.iter().chain([&ROWS_2.options]) {
        for c in b.cols.iter().filter(|c| c.to != RowRef::None) {
            let to = match c.to {
                RowRef::To(t) => t.to_string(),
                RowRef::By { by, arms } => format!("{by}: {arms:?}"),
                RowRef::None => unreachable!(),
            };
            refs.push(format!("{}.{} -> {to}", b.name, c.name));
        }
    }
    let arms = r#"[(1, "seats"), (2, "objects")]"#;
    let want = [
        "game.active -> seats".to_string(),
        "game.priority -> seats".into(),
        "seats.seat -> seats".into(),
        "objects.zone_seat -> seats".into(),
        "objects.owner -> seats".into(),
        "objects.controller -> seats".into(),
        "objects.attached -> objects".into(),
        format!("objects.attacks -> attack_kind: {arms}"),
        "objects.blocking -> objects".into(),
        "targets.source -> objects".into(),
        format!("targets.target -> kind: {arms}"),
        format!("options.subject -> subject_kind: {arms}"),
        format!("options.target -> target_kind: {arms}"),
        "options.attacker -> objects".into(),
    ];
    assert_eq!(refs, want);
}

fn load() -> Option<RealCmdr> {
    match real_cmdr::load() {
        Ok(c) => Some(c),
        Err(gx_bench::real::Missing::Absent) => {
            println!("rows2: SKIP: {}", gx_front::ogram::ABSENT);
            None
        }
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    }
}

/// Seed 54 loses a seat on turn 45; `rows/2` passes the kit at eight
/// positions after, its `chars` rebuilt for every permutation.
#[test]
fn rows_2_passes_the_kit_after_a_seat_has_left() {
    let Some(c) = load() else { return };
    let ((mut w, d), mut n, mut samples) = (Game::start(&c, 54), 0u64, 0);
    let (mut kd, mut kx) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let mut o = Outcome::Decision(d);
    while let (Outcome::Decision(d), true) = (o, samples < 8 && w.turn() <= 80) {
        let v = SeatView::new(Board::new(&mut *w.g, None), 0);
        let left = (0..v.seats() as u8).any(|r| v.seat_facts(r).left);
        let codes = w.codes(&d);
        if left && n.is_multiple_of(7) {
            let p = Pending::of(&d, &codes)
                .with_names(c.book.choosable_names())
                .with_name_count(c.book.name_count());
            let book = &c.book;
            let mut pull = |g: &St, d: &mut Dv| {
                *d = Dv::ZERO;
                gx_view::chars::pull(g, d, book, &mut *kx).is_ok()
            };
            let mut ch = kit::Chars {
                d: &mut *kd,
                pull: &mut pull,
            };
            let r = kit::check_seat(&Rows2, &mut *w.g, Some(&mut ch), Some(&p), n);
            assert!(r.is_ok(), "decision {n}: {r:?}");
            samples += 1;
        }
        let i = w.choose(&d, &codes);
        (o, n) = (w.apply(&d, i), n + 1);
    }
    assert_eq!(samples, 8, "positions after a departure by turn 80");
}
