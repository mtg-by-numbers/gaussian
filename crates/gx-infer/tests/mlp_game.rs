//! `mlp/1` on real four-seat Commander games: at sampled decisions the
//! answering seat's `rows/2` rows (state and options) go through the model
//! kit with the seeded test net at every level the host has (no allocation,
//! nothing read past a count, the seat rows turned, batches in order and
//! reversed equal to their rows alone), every level gives the same outputs,
//! and the outputs are not flat. The live-view path gives the same outputs
//! as the rows for `mlp/1` and `mlp/2`, from every seat. Counts only; skips, saying so, when the
//! release is absent.

gx_alloc::install!();

use gx_bench::transition::n4::{Dv, RealWorld, St};
use gx_core::control::Outcome;
use gx_core::control::game::Options;
use gx_encode::facts::CardFacts;
use gx_encode::rows::{ROWS_2, Rows2, Rows4};
use gx_encode::view::{Board, Pending, SeatView};
use gx_encode::{Out as Enc, Registry, SeatEncoder};
use gx_infer::file::{Archs, load};
use gx_infer::kit::{Owned, check};
use gx_infer::mlp::{Dims, MlpArch, test_net, test_net_dims};
use gx_infer::model::{Heads, Model, Out, POT, Scratch};
use gx_simd::Level;

/// The options a decision may name rows of in the wanted-rows check.
const OPTIONS_SEEN: usize = 64;
use gx_state::scratch::n4::Scratch as Work;

/// The answering seat's rows at one decision, or `None` when it does not
/// encode (a choice the rows do not carry).
fn encode(w: &mut RealWorld, d: &gx_core::control::Decision) -> Option<Owned> {
    let mut codes = [0u32; 512];
    let (st, _, prog, n) = w.posed(d, &mut codes);
    let mut g: Box<St> = Box::new(*st);
    let (mut dv, mut x) = (Box::new(Dv::ZERO), Box::new(Work::ZERO));
    let ok = gx_view::chars::pull(&*g, &mut *dv, &prog, &mut *x).is_ok();
    let p = Pending::of(d, &codes[..n])
        .with_names(prog.choosable_names())
        .with_name_count(prog.name_count());
    let ch = ok.then(|| gx_view::derive::Buffer::view(&*dv));
    let v = SeatView::new(Board::new(&mut *g, ch), d.answerer);
    let s = &ROWS_2;
    let (mut cells, mut rows) = (vec![0; s.cells()], vec![0; s.blocks.len()]);
    let mut out = Enc {
        cells: &mut cells,
        rows: &mut rows,
    };
    Rows2.encode(&v, &mut out).ok()?;
    let mut options = vec![0; s.option_cells(n + 1)];
    let k = Rows2.encode_options(&v, &p, &mut options).ok()?;
    options.truncate(s.option_cells(k));
    Some(Owned {
        cells,
        rows,
        options,
        n: k as u16,
    })
}

/// Every ninth decision from the fortieth of two games, 16 a game.
fn observations() -> Option<Vec<Owned>> {
    let mut obs = Vec::new();
    for seed in [3u64, 5] {
        let start = RealWorld::commander_game(seed, Options { autopay: true }).expect("starts");
        let Some((mut w, mut d, _)) = start else {
            println!("mlp_game: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        };
        let (mut k, mut taken) = (0u32, 0);
        while taken < 16 && k < 5_000 {
            if k >= 40
                && k % 9 == 0
                && let Some(o) = encode(&mut w, &d)
            {
                obs.push(o);
                taken += 1;
            }
            match w.play(&d).expect("plays") {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
            k += 1;
        }
    }
    Some(obs)
}

/// Every head's cells of `m` for each observation.
fn outputs(m: &dyn Model, obs: &[Owned]) -> Vec<Vec<i32>> {
    let mut s = Scratch::new(m.info());
    obs.iter()
        .map(|x| {
            let mut cells = vec![0; m.info().out_cells()];
            let mut o = Out { cells: &mut cells };
            m.eval(&x.obs(), m.info().all(), &mut s, &mut o)
                .expect("evaluates");
            cells.truncate(4 + usize::from(x.n));
            cells
        })
        .collect()
}

#[test]
fn the_test_net_passes_the_kit_on_real_games_at_every_level() {
    let Some(obs) = observations() else { return };
    assert_eq!(obs.len(), 32, "sampled decisions");
    let more: Vec<_> = obs.iter().map(Owned::obs).collect();
    let options: usize = obs.iter().map(|o| usize::from(o.n)).sum();
    let mut first: Option<Vec<Vec<i32>>> = None;
    for level in Level::detect().available() {
        let mut archs = Archs::builtin();
        assert!(archs.register(Box::new(MlpArch { level })).is_ok());
        let m = load(&test_net(7, 4, None), &Registry::builtin(), &archs).expect("loads");
        let r = check(m.as_ref(), &ROWS_2, &more).expect("passes the kit");
        assert_eq!(r.observations, 34);
        assert!(r.rotations >= 3 * 32, "{r:?}");
        let out = outputs(m.as_ref(), &obs);
        println!("{}: {r:?}, {options} options", level.name());
        match &first {
            None => first = Some(out),
            Some(f) => assert_eq!(f, &out, "{} against scalar", level.name()),
        }
    }
    let out = first.expect("scalar ran");
    let flat = POT / 4;
    assert!(
        out.iter()
            .any(|o| o[..4].iter().all(|&v| (v - flat).abs() > 100))
    );
    assert!(out.iter().all(|o| o[..4].iter().sum::<i32>() == POT));
    assert!(
        out.iter()
            .any(|o| o.len() > 5 && o[4..].iter().any(|&v| v != o[4]))
    );
}

/// The shapes the live-view path is held to: `mlp/1`, then `mlp/2` with
/// identity, with width, and with both.
const SHAPES: [Dims; 4] = {
    let wide = Dims {
        emb: 48,
        hid: 96,
        cards: 0,
        opts: 0,
    };
    [
        Dims::V1,
        Dims {
            cards: 1024,
            opts: 256,
            ..Dims::V1
        },
        wide,
        Dims {
            cards: 1024,
            opts: 256,
            ..wide
        },
    ]
};

/// `m`'s outputs for `v` (and the decision `p`) from the live view, and from
/// the rows `e` writes: equal, and the live path allocates nothing.
fn both_paths(m: &dyn Model, e: &dyn SeatEncoder, v: &SeatView<'_>, p: Option<&Pending<'_>>) {
    let (info, s) = (m.info(), e.schema());
    let (mut cells, mut rows) = (vec![0; s.cells()], vec![0; s.blocks.len()]);
    let mut enc = Enc {
        cells: &mut cells,
        rows: &mut rows,
    };
    e.encode(v, &mut enc).expect("encodes");
    let mut options = vec![0; s.option_cells(p.map_or(0, |p| p.codes.len()) + 1)];
    let n = p.map_or(0, |p| {
        e.encode_options(v, p, &mut options).expect("options")
    });
    let x = Owned {
        cells,
        rows,
        options,
        n: n as u16,
    };
    let want = if p.is_some() { info.all() } else { Heads::one(0) };
    let (mut a, mut b) = (vec![0; info.out_cells()], vec![0; info.out_cells()]);
    let mut work = Scratch::new(info);
    m.eval(&x.obs(), want, &mut work, &mut Out { cells: &mut a })
        .expect("rows");
    let armed = gx_alloc::check::arm();
    let k = m.eval_view(v, p, want, &mut work, &mut Out { cells: &mut b });
    assert_eq!(armed.disarm(), 0, "the live path allocated");
    assert_eq!(k.expect("a live path"), Ok(n));
    assert_eq!(a, b, "{}", info.name);
    if let Some(p) = p {
        wanted_rows(m, v, p, want, &b);
    }
}

/// A decision's evaluation naming the option rows to read (`Pending::wanted`):
/// over the full evaluation's cells, it writes the same logits at those rows
/// and touches no other, for subsets of every shape (none, one, the last, every
/// other, reversed, repeated, all; a row past the options writes nothing and
/// leaves the refusal to the reader).
fn wanted_rows(m: &dyn Model, v: &SeatView<'_>, p: &Pending<'_>, want: Heads, full: &[i32]) {
    let n = p.codes.len().min(OPTIONS_SEEN) as u16;
    let ends = [n.saturating_sub(1)];
    let evens: Vec<u16> = (0..n).step_by(2).collect();
    let rev: Vec<u16> = (0..n).rev().collect();
    let twice = [0u16, 0, n.saturating_sub(1)];
    let all: Vec<u16> = (0..n).collect();
    let mut work = Scratch::new(m.info());
    let sets: [&[u16]; 6] = [&[], &ends, &evens, &rev, &twice, &all];
    for rows in sets {
        let mut c = full.to_vec();
        let q = p.with_wanted(rows);
        let k = m.eval_view(v, Some(&q), want, &mut work, &mut Out { cells: &mut c });
        assert!(k.expect("a live path").is_ok(), "{rows:?}");
        assert_eq!(c, full, "{} rows {rows:?}", m.info().name);
    }
}

#[test]
fn the_live_view_path_equals_the_rows_on_real_games() {
    let start = RealWorld::commander_game(3, Options { autopay: true }).expect("starts");
    let Some((mut w, mut d, _)) = start else {
        println!("mlp_game: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let nets: Vec<_> = SHAPES
        .iter()
        .map(|&s| {
            let b = test_net_dims(11, 4, s, None);
            let m = load(&b, &Registry::builtin(), &Archs::for_level(Level::detect()));
            (s, m.expect("loads"))
        })
        .collect();
    let mut seen = 0;
    for k in 0..400u32 {
        if k >= 30 && k % 9 == 0 {
            let mut codes = [0u32; 512];
            let (st, _, prog, n) = w.posed(&d, &mut codes);
            let cards = 200u16;
            let keys: Vec<i32> = (1..=i32::from(cards)).map(|c| c * 7_919).collect();
            let facts = CardFacts::build(&prog, cards).with_keys(&keys).expect("keys");
            let mut g: Box<St> = Box::new(*st);
            let (mut dv, mut x) = (Box::new(Dv::ZERO), Box::new(Work::ZERO));
            assert!(gx_view::chars::pull(&*g, &mut *dv, &prog, &mut *x).is_ok());
            let p = Pending::of(&d, &codes[..n])
                .with_names(prog.choosable_names())
                .with_name_count(prog.name_count());
            for seat in 0..4u8 {
                let ch = Some(gx_view::derive::Buffer::view(&*dv));
                let v = SeatView::new(Board::new(&mut *g, ch), seat).with_facts(&facts);
                let p = (seat == d.answerer).then_some(&p);
                for (s, m) in &nets {
                    let e: &dyn SeatEncoder = if s.keyed() { &Rows4 } else { &Rows2 };
                    both_paths(m.as_ref(), e, &v, p);
                }
                seen += 1;
            }
        }
        match w.play(&d).expect("plays") {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
    }
    assert!(seen > 100, "{seen} views");
}
