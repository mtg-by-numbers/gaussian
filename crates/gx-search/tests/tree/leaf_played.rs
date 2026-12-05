//! (t) The played-card leaf, `Config::leaf = Leaf::Played` (SRCH-LEAF1): a
//! permanent is worth `PLAYED_W = HAND_W + 1` plus its power and toughness, so
//! playing a card never lowers its seat's score.
//!
//! - A land drop (a `SPECIAL` play-land action, CR 305.1) at a real priority
//!   point raises the answering seat's share under `Leaf::Played` and lowers it
//!   under `Leaf::Plain` (the bias the default keeps): the hand loses a card at
//!   `HAND_W` and the battlefield gains an object at `1` or `PLAYED_W`.
//! - The played leaf is a function of the seats' features, not of a seat index
//!   (audit F12), as `Plain` is.
//!
//! The positions are the fixture's roots and the ones the base policy plays on
//! to; no card is named.

use core::mem::offset_of;

use gx_core::control::{DecisionKind, Env, Outcome as Step, StoreRng, apply};
use gx_core::legal::operand::{Action, decode};
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_search::determinise::{Dv, St};
use gx_search::sim::SEATS;
use gx_search::sim::leaf::{HAND_W, Leaf, PLAYED_W, value_with};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_view::ce::part::{NoProgram, Program};

use super::roots;

/// The seed the play-on loop answers at.
const SEED: u64 = super::SEED;
/// The decisions the loop plays on for (a turn cap ends it anyway).
const MAX_DECISIONS: u64 = 4000;
/// Land drops compared at most.
const DROPS: usize = 6;

/// The leaf of `(g, d)` under `leaf`, read in fresh scratch.
fn leaf_at(g: &St, d: &Dv, program: &dyn Program, leaf: Leaf) -> [i64; SEATS] {
    let (g, mut d) = (Box::new(*g), Box::new(*d));
    let mut x = Box::new(Scratch::ZERO);
    value_with(&g, &mut d, program, &mut x, leaf)
}

/// One land drop: the shares before and after, per leaf, for the seat that
/// played it.
struct Drop {
    seat: usize,
    at: String,
    plain: ([i64; SEATS], [i64; SEATS]),
    played: ([i64; SEATS], [i64; SEATS]),
}

/// Compares the leaf before and after playing the land at index `idx` of `r`'s
/// list, on copies.
fn compare(
    g: &St,
    d: &Dv,
    r: &roots::Root,
    fx: &roots::Fixture,
    idx: u16,
    at: String,
) -> Option<Drop> {
    let (mut g2, mut d2) = (Box::new(*g), Box::new(*d));
    let mut x = Box::new(Scratch::ZERO);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, fx.program(), &mut *x);
    match apply::<NoJournal, (), St, StoreRng>(&mut g2, &mut d2, &mut (), &mut env, r.dec.tag, idx)
    {
        Ok(_) => {}
        Err(_) => return None,
    }
    let p = fx.program();
    Some(Drop {
        seat: usize::from(r.dec.answerer),
        at,
        plain: (
            leaf_at(g, d, p, Leaf::Plain),
            leaf_at(&g2, &d2, p, Leaf::Plain),
        ),
        played: (
            leaf_at(g, d, p, Leaf::Played),
            leaf_at(&g2, &d2, p, Leaf::Played),
        ),
    })
}

/// Every land drop found at the fixture's roots and while the base policy
/// plays on from the first root, at most [`DROPS`].
fn land_drops(fx: &roots::Fixture) -> Vec<Drop> {
    let mut out = Vec::new();
    let is_land = |c: u32| matches!(decode(c), Action::PlayLand { .. });
    for r in fx.all() {
        if let Some(i) = r.codes.iter().position(|&c| is_land(c))
            && let Some(d) = compare(&r.g, &r.d, r, fx, i as u16, r.label.clone())
        {
            out.push(d);
        }
    }
    let Some(start) = fx.roots.first() else {
        return out;
    };
    let (mut g, mut d) = (Box::new(*start.g), Box::new(*start.d));
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut pols = [Heuristic::new(); roots::N];
    let mut ords = [0u32; roots::N];
    let mut dec = start.dec;
    for n_dec in 0..MAX_DECISIONS {
        if out.len() >= DROPS || EmitStore::regions(&mut *g).turn_plan.turn_no > 40 {
            break;
        }
        let n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
        let s = usize::from(dec.answerer);
        let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
        let pcx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        if dec.kind == DecisionKind::Priority
            && let Some(i) = buf[..n].iter().position(|&c| is_land(c))
        {
            let r = roots::Root {
                label: format!("played@{n_dec}"),
                g: Box::new(*g),
                d: Box::new(*d),
                dec,
                codes: buf[..n].to_vec(),
            };
            if let Some(f) = compare(&g, &d, &r, fx, i as u16, r.label.clone()) {
                out.push(f);
            }
        }
        let chars = gx_view::chars::pull(&*g, &mut *d, &fx.cmdr.book, &mut *x)
            .ok()
            .map(|_| gx_view::derive::Buffer::view(&*d));
        let ans = answer_with_names(
            &mut pols[s],
            &mut *g,
            chars,
            &dec,
            &buf[..n],
            &pcx,
            fx.cmdr.book.choosable_names(),
        );
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, fx.program(), &mut *x);
        match apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, ans)
        {
            Ok(Step::Decision(nd)) => dec = nd,
            _ => break,
        }
    }
    out
}

/// (t) A land drop raises the played leaf and lowers the plain one.
#[test]
fn a_land_drop_raises_the_played_leaf() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let drops = land_drops(&fx);
    assert!(!drops.is_empty(), "no land drop in the fixture's positions");
    for f in &drops {
        let (s, (pb, pa)) = (f.seat, f.played);
        assert!(
            pa[s] > pb[s],
            "{}: seat {s}'s played leaf did not rise: {} -> {}",
            f.at,
            pb[s],
            pa[s]
        );
        let (lb, la) = (f.plain.0[s], f.plain.1[s]);
        assert!(
            la < lb,
            "{}: seat {s}'s plain leaf did not fall: {lb} -> {la}",
            f.at
        );
        for o in (0..SEATS).filter(|&o| o != s) {
            assert!(
                pa[o] <= pb[o],
                "{}: opponent {o} gained from the drop: {} -> {}",
                f.at,
                pb[o],
                pa[o]
            );
        }
    }
    assert_eq!(PLAYED_W, HAND_W + 1, "the weight is derived from HAND_W");
}

/// An empty store with the given life totals and commander damage.
fn store(life: [i32; SEATS], dmg: [u8; SEATS]) -> Box<St> {
    let mut g = Box::new(St::EMPTY);
    for s in 0..SEATS {
        g.seats[s].life = life[s];
        g.cmd_damage[s][0] = dmg[s];
    }
    g
}

fn played(g: &St) -> [i64; SEATS] {
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    value_with(g, &mut d, &NoProgram, &mut x, Leaf::Played)
}

/// (t) The value moves with the seats' features, and the `left` mark with the
/// seat it names, under `Leaf::Played` as under `Plain`.
#[test]
fn played_leaf_rotates_with_the_seats() {
    let (life, dmg) = ([10, 20, 30, 40], [0, 1, 2, 3]);
    let straight = played(&store(life, dmg));
    for k in 1..SEATS {
        let (mut l, mut m) = (life, dmg);
        l.rotate_right(k);
        m.rotate_right(k);
        let want: [i64; SEATS] = core::array::from_fn(|s| straight[(s + SEATS - k) % SEATS]);
        assert_eq!(played(&store(l, m)), want, "rotated by {k}");
    }
    let left = offset_of!(SeatHeader, left);
    let mut g = store(life, dmg);
    g.header.seat_fields[left] = 0b0010;
    assert_eq!(played(&g)[1], 0, "a seat that left scores nothing");
}
