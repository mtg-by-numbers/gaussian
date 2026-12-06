//! `gxtrain/1` (`gx_log::train`): a record round-trips exactly, and a torn
//! tail is counted and not refused.

gx_alloc::install!();

use gx_log::game::{End, fnv64};
use gx_log::train::{Cand, Decision, Ending, Header, Shape, Writer, header, read, record_digest};

fn shape(name: &str, width: u16, max: u16) -> Shape {
    Shape {
        name: name.into(),
        width,
        max,
    }
}

fn head() -> Header {
    let game = gx_log::game::Header {
        commit: "c0ffee".into(),
        cards: "d06a".into(),
        source: "fixed".into(),
        decks: vec![1, 2],
        arms: vec!["search".into(), "hbot".into()],
        cap: 500,
    };
    Header {
        commit: "c0ffee".into(),
        cards: "d06a".into(),
        label: "search sims=64".into(),
        record: record_digest(&game),
        encoder: "rows/2".into(),
        hash: 0xfeed,
        seats: 2,
        one: 65_536,
        blocks: vec![shape("game", 3, 1), shape("objects", 4, 5)],
        options: shape("options", 2, 8),
    }
}

/// Decision `k` of a game: `k % 5` objects, `k % 3 + 2` options, extremes in
/// the cells, and padding past the counts that is never written.
struct Owned {
    at: u64,
    rows: Vec<u16>,
    cells: Vec<i32>,
    options: Vec<i32>,
    cands: Vec<Cand>,
    value: Vec<i64>,
}

fn owned(k: u64) -> Owned {
    let objects = (k % 5) as u16;
    let mut cells = vec![999; 3 + 4 * 5];
    cells[..3].copy_from_slice(&[k as i32, -1, i32::MIN]);
    for (i, c) in cells[3..3 + 4 * usize::from(objects)]
        .iter_mut()
        .enumerate()
    {
        *c = i as i32 * 37 - 60;
    }
    if objects > 0 {
        cells[3] = i32::MAX;
    }
    let n = (k % 3 + 2) as usize;
    Owned {
        at: 3 * k + 1,
        rows: vec![1, objects],
        cells,
        options: (0..2 * n as i32).map(|i| i - 2).collect(),
        cands: (0..n.min(3) as u16)
            .map(|o| Cand {
                option: o,
                visits: u32::from(o) * 20,
                prior: 65_536 / 3,
                q: if o == 0 {
                    i64::MIN
                } else {
                    i64::from(o) * -9_000
                },
            })
            .collect(),
        value: vec![40_000, i64::MAX],
    }
}

fn decision(o: &Owned) -> Decision<'_> {
    Decision {
        at: o.at,
        turn: (o.at / 4) as u32,
        seat: (o.at % 2) as u8,
        choice: 1,
        rows: &o.rows,
        cells: &o.cells,
        options: &o.options,
        cands: &o.cands,
        value: &o.value,
    }
}

fn ending(seed: u64, end: End) -> Ending {
    Ending {
        seed,
        rotation: (seed % 2) as u8,
        end,
        turn: 11,
        place2: vec![2, 4],
        shares: vec![65_536, 0],
        left: vec![0, 9],
    }
}

/// Three games of 4, 0 and 6 samples, and where each frame starts.
fn record() -> (Vec<u8>, Vec<usize>) {
    let h = head();
    let mut b = Vec::new();
    header(&h, &mut b);
    let mut at = vec![b.len()];
    let mut w = Writer::default();
    for (seed, end, n) in [(1u64, End::Over, 4), (2, End::Capped, 0), (3, End::Over, 6)] {
        for k in 0..n {
            w.sample(&h, &decision(&owned(k))).expect("fits");
        }
        assert_eq!(w.samples(), n);
        w.finish(&h, &ending(seed, end), &mut b).expect("fits");
        at.push(b.len());
    }
    (b, at)
}

#[test]
fn a_record_round_trips() {
    let (b, _) = record();
    let r = read(&b).expect("reads");
    assert_eq!(r.header, head());
    assert_eq!((r.torn, r.digest), (0, fnv64(&b)));
    let counts: Vec<usize> = r.games.iter().map(|g| g.samples.len()).collect();
    assert_eq!(counts, [4, 0, 6]);
    for (g, (seed, end)) in r
        .games
        .iter()
        .zip([(1, End::Over), (2, End::Capped), (3, End::Over)])
    {
        assert_eq!(g.result, ending(seed, end));
        for (k, s) in g.samples.iter().enumerate() {
            let o = owned(k as u64);
            let d = decision(&o);
            assert_eq!(
                (s.at, s.turn, s.seat, s.choice),
                (d.at, d.turn, d.seat, d.choice)
            );
            assert_eq!(s.rows, o.rows);
            assert_eq!(s.block(&r.header, 0), &o.cells[..3]);
            let objects = 4 * usize::from(o.rows[1]);
            assert_eq!(s.block(&r.header, 1), &o.cells[3..3 + objects]);
            assert_eq!(s.block(&r.header, 2), &[] as &[i32]);
            assert_eq!(usize::from(s.n) * 2, o.options.len());
            assert_eq!(
                (&s.options, &s.cands, &s.value),
                (&o.options, &o.cands, &o.value)
            );
        }
    }
}

#[test]
fn a_torn_tail_is_counted_not_refused() {
    let (b, at) = record();
    let cut = &b[..b.len() - 5];
    let r = read(cut).expect("reads");
    assert_eq!(r.games.len(), 2);
    assert_eq!(r.torn, cut.len() - at[2]);
    assert_eq!(r.digest, fnv64(&b[..at[2]]));
    assert_eq!(read(&b[..at[0] + 1]).expect("reads").torn, 1);
}
