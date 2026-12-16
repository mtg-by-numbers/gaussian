//! `rows/2` (22 "The reference encoder"): its schema and hash are pinned,
//! it is `rows/1`'s columns then its own, and on real four-seat Commander
//! games every cell it adds says what the seat view says: colours and
//! keywords, attacks, blocks, stack order and targets, the counts of each,
//! and a block option's attacker. It passes the kit after a seat has left.
//! Counts only, no card names; the game tests skip, saying so, when the
//! release is absent.

gx_alloc::install!();

#[path = "relations/game.rs"]
mod game;

use game::{Dv, Game, N, St};
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::Outcome;
use gx_core::legal::class;
use gx_encode::kit;
use gx_encode::rows::{
    OBJECT2_W, OPTION_W, OPTION2_W, ROWS_1, ROWS_2, Rows1, Rows2, SEAT2_W, TARGET_W,
};
use gx_encode::schema::RowRef;
use gx_encode::view::{Board, Named, Pending, SeatView};
use gx_encode::{Out, Registry, SeatEncoder};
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
    assert_eq!(listed, ["rows/1", "rows/2", "rows/4"]);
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

/// One seat's encodes: rows/1's and rows/2's state, and both option lists
/// when the seat answers.
struct Both {
    one: (Vec<u16>, Vec<i32>, Vec<i32>),
    two: (Vec<u16>, Vec<i32>, Vec<i32>),
}

fn encode(
    e: &dyn SeatEncoder,
    v: &SeatView<'_>,
    p: Option<&Pending<'_>>,
) -> (Vec<u16>, Vec<i32>, Vec<i32>) {
    let s = e.schema();
    let (mut cells, mut rows) = (vec![0; s.cells()], vec![0; s.blocks.len()]);
    e.encode(
        v,
        &mut Out {
            cells: &mut cells,
            rows: &mut rows,
        },
    )
    .expect("encodes");
    let mut opts = Vec::new();
    if let Some(p) = p {
        opts = vec![0; s.option_cells(p.codes.len() + 1)];
        let n = e.encode_options(v, p, &mut opts).expect("options");
        opts.truncate(s.option_cells(n));
    }
    (rows, cells, opts)
}

#[derive(Default, Debug)]
struct Seen {
    views: u32,
    attacks_on_seats: u32,
    blocks: u32,
    on_stack: u32,
    edges: u32,
    seat_edges: u32,
    keyworded: u32,
    block_options: u32,
}

/// rows/2 against rows/1 and the view, for one seat.
fn check(v: &SeatView<'_>, p: Option<&Pending<'_>>, b: &Both, seen: &mut Seen) {
    let ((r1, c1, o1), (r2, c2, o2)) = (&b.one, &b.two);
    assert_eq!(&r1[..], &r2[..3], "row counts");
    for (i, (one, two)) in ROWS_1.blocks.iter().zip(ROWS_2.blocks).enumerate() {
        let (a, z) = (ROWS_1.offset(i), ROWS_2.offset(i));
        let rows1 = c1[a..a + one.cells()].chunks(one.width());
        for (x, y) in rows1.zip(c2[z..z + two.cells()].chunks(two.width())) {
            assert_eq!(x, &y[..one.width()], "{} prefix", one.name);
        }
    }
    let (sw, ow) = (usize::from(SEAT2_W), usize::from(OBJECT2_W));
    let seats = &c2[ROWS_2.offset(1)..ROWS_2.offset(2)];
    let objs = &c2[ROWS_2.offset(2)..ROWS_2.offset(3)];
    let edges = &c2[ROWS_2.offset(3)..];
    let mut want_attackers = [0; N];
    let (mut want_targeted, mut want_seat_targeted) = (vec![0; v.object_count()], [0; N]);
    for o in v.objects() {
        let row = &objs[usize::from(o.at) * ow..][..ow];
        assert_eq!(row[21], i32::from(o.colours));
        assert_eq!(
            i64::from(row[22] as u32) | i64::from(row[23]) << 32,
            o.keywords as i64
        );
        assert_eq!(row[28], v.stack_index(o.at).map_or(-1, i32::from));
        seen.keyworded += u32::from(o.keywords != 0);
        seen.on_stack += u32::from(row[28] >= 0);
    }
    for a in v.attacks() {
        let row = &objs[usize::from(a.attacker) * ow..][..ow];
        let want = match a.target {
            Named::Seat(s) => [1, i32::from(s)],
            Named::Object(i) => [2, i32::from(i)],
            _ => [3, -1],
        };
        assert_eq!(row[24..26], want);
        if let Named::Seat(s) = a.target {
            want_attackers[usize::from(s)] += 1;
            seen.attacks_on_seats += 1;
        }
    }
    let attacking = v.attacks().count();
    let kinds = objs
        .chunks(ow)
        .take(v.object_count())
        .filter(|r| r[24] != 0)
        .count();
    assert_eq!(kinds, attacking, "attack_kind on attackers only");
    let mut blockers = vec![0; v.object_count()];
    for bl in v.blocks() {
        blockers[usize::from(bl.attacker)] += 1;
        let first = v
            .blocks()
            .find(|x| x.blocker == bl.blocker)
            .map(|x| x.attacker);
        assert_eq!(
            objs[usize::from(bl.blocker) * ow + 26],
            first.map_or(-1, i32::from)
        );
        seen.blocks += 1;
    }
    for (k, t) in v.stack_targets().enumerate() {
        let (kind, at) = match t.target {
            Named::None => (0, -1),
            Named::Seat(s) => (1, i32::from(s)),
            Named::Object(i) => (2, i32::from(i)),
            _ => (3, -1),
        };
        assert_eq!(
            edges[k * 4..k * 4 + 4],
            [i32::from(t.source), i32::from(t.index), kind, at]
        );
        match t.target {
            Named::Seat(s) => want_seat_targeted[usize::from(s)] += 1,
            Named::Object(i) => want_targeted[usize::from(i)] += 1,
            _ => {}
        }
        seen.edges += 1;
        seen.seat_edges += u32::from(kind == 1);
    }
    assert_eq!(usize::from(r2[3]), v.stack_targets().count());
    for (i, row) in objs.chunks(ow).take(v.object_count()).enumerate() {
        assert_eq!(
            (row[27], row[29]),
            (blockers[i], want_targeted[i]),
            "object {i}"
        );
    }
    for (s, row) in seats.chunks(sw).take(usize::from(r2[1])).enumerate() {
        assert_eq!(
            row[19..21],
            [want_attackers[s], want_seat_targeted[s]],
            "seat {s}"
        );
    }
    if let Some(p) = p {
        let acts: Vec<_> = v.options(p).expect("answers").iter().collect();
        let w = usize::from(OPTION_W);
        for (k, a) in acts.iter().enumerate() {
            let row = &o2[k * (w + 1)..][..w + 1];
            assert_eq!(&row[..w], &o1[k * w..][..w]);
            let want = match a.attacker {
                Named::Object(i) => i32::from(i),
                _ => -1,
            };
            assert_eq!(row[w], want);
            assert!(
                a.class != class::BLOCK || row[w] >= 0,
                "a block names its attacker"
            );
            seen.block_options += u32::from(a.class == class::BLOCK);
        }
    }
    seen.views += 1;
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

/// Every seat of sampled decisions of real games: rows/2's `rows/1` part is
/// rows/1's output, and each added cell is what the view says.
#[test]
fn rows_2_writes_what_the_view_says_on_real_games() {
    let Some(c) = load() else { return };
    let mut seen = Seen::default();
    for seed in 11..17u64 {
        let (mut w, mut d) = Game::start(&c, seed);
        let mut n = 0u64;
        while w.turn() <= 40 {
            let codes = w.codes(&d);
            if w.turn() >= 2
                && (n.is_multiple_of(3) || d.kind != gx_core::control::DecisionKind::Priority)
            {
                let p = Pending::of(&d, &codes)
                    .with_names(c.book.choosable_names())
                    .with_name_count(c.book.name_count());
                let mut dv = Box::new(Dv::ZERO);
                let mut x = Box::new(Scratch::ZERO);
                let ok = gx_view::chars::pull(&*w.g, &mut *dv, &c.book, &mut *x).is_ok();
                for seat in 0..N as u8 {
                    let ch = ok.then(|| gx_view::derive::Buffer::view(&*dv));
                    let v = SeatView::new(Board::new(&mut *w.g, ch), seat);
                    let p = (seat == d.answerer).then_some(&p);
                    let b = Both {
                        one: encode(&Rows1, &v, p),
                        two: encode(&Rows2, &v, p),
                    };
                    check(&v, p, &b, &mut seen);
                }
            }
            let i = w.choose(&d, &codes);
            match w.apply(&d, i) {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
            n += 1;
        }
    }
    println!("rows2: {seen:?}");
    for (what, k) in [
        ("an attack on a seat", seen.attacks_on_seats),
        ("a block", seen.blocks),
        ("an object on the stack", seen.on_stack),
        ("a stack target", seen.edges),
        ("a seat as a stack target", seen.seat_edges),
        ("a keyword", seen.keyworded),
        ("a block option", seen.block_options),
    ] {
        assert!(k > 0, "never saw {what}: {seen:?}");
    }
}

/// The first seed in `SEEDS` whose game, under this file's driver, loses a seat
/// by turn 80, with `rows/2` passing the kit at eight positions after, its
/// `chars` rebuilt for every permutation. Which seed that is depends on the
/// four decks (a card that newly compiles joins them and plays a different
/// game), so the test looks for one instead of naming it; a seed whose game
/// loses nobody samples nothing and the search goes on.
const SEEDS: core::ops::Range<u64> = 1..33;

/// Plays `seed` and checks `rows/2` at up to eight positions after a seat has
/// left; the number of positions checked.
fn after_departure(c: &RealCmdr, seed: u64) -> u32 {
    let ((mut w, d), mut n, mut samples) = (Game::start(c, seed), 0u64, 0);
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
            assert!(r.is_ok(), "seed {seed}, decision {n}: {r:?}");
            samples += 1;
        }
        let i = w.choose(&d, &codes);
        (o, n) = (w.apply(&d, i), n + 1);
    }
    samples
}

#[test]
fn rows_2_passes_the_kit_after_a_seat_has_left() {
    let Some(c) = load() else { return };
    let found = SEEDS.map(|seed| (seed, after_departure(&c, seed))).find(|&(_, k)| k == 8);
    assert!(
        found.is_some(),
        "no seed of {SEEDS:?} has a seat leave by turn 80 with eight positions after it"
    );
}
