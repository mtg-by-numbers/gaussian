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
use gx_search::sim::leaf::{CMD_W, HAND_W, Leaf, PLAYED_W, Weights, shares, signals, value_with};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;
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

/// The score the leaf computed before it was written as signals (LEAF-1),
/// kept here word for word as the oracle: `max(life, 0) + HAND_W x hand +
/// material - CMD_W x commander damage`, a permanent counting `object_w`.
fn score_before(g: &St, d: &Dv, program: &dyn Program, object_w: i64) -> [i64; SEATS] {
    let (g, mut d) = (Box::new(*g), Box::new(*d));
    let mut x = Box::new(Scratch::ZERO);
    let pulled = gx_view::chars::pull(&*g, &mut *d, &program, &mut *x).is_ok();
    let view = gx_view::derive::Buffer::view(&*d);
    let mut material = [0i64; SEATS];
    if pulled {
        for &slot in g.zone_slots(gx_state::zone::battlefield(SEATS)) {
            let Some(e) = gx_view::chars::get(&view, usize::from(slot)) else {
                continue;
            };
            let s = usize::from(e.controller());
            if s < SEATS {
                material[s] += object_w + i64::from(e.power).max(0) + i64::from(e.toughness).max(0);
            }
        }
    }
    core::array::from_fn(|s| {
        let hand = g.zone_slots(gx_state::zone::hand(s)).len() as i64;
        let hurt = g.cmd_damage[s].iter().copied().max().map_or(0, i64::from);
        i64::from(g.seats[s].life).max(0) + HAND_W * hand + material[s] - CMD_W * hurt
    })
}

/// (t) LEAF-1: on every fixture root and on every position the base policy
/// plays through from the first one, the leaf written as signals and a weight
/// row gives the shares the earlier formula gave, bit for bit, for the plain
/// and the played leaf, named or as a weight row; the played leaf with its
/// mana weight 0, as the earlier formula had none (C38a), and named as its
/// weight row.
#[test]
fn the_leaf_as_signals_is_the_leaf_before() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let live = |g: &St| {
        let left = g.header.seat_fields[offset_of!(SeatHeader, left)];
        ((1u16 << SEATS) - 1) as u8 & !left
    };
    let mut seen = 0u32;
    let mut on_board = 0i64;
    let mut check = |g: &St, d: &Dv, at: &str| {
        let material = Weights {
            mana: 0,
            ..Weights::PLAYED
        };
        for (row, object_w) in [(Weights::PLAIN, 1), (material, PLAYED_W)] {
            let before = shares(score_before(g, d, fx.program(), object_w), live(g));
            let weighted = leaf_at(g, d, fx.program(), Leaf::Weighted(row));
            assert_eq!(weighted, before, "{at}: {row:?}");
        }
        for (named, row) in [
            (Leaf::Plain, Weights::PLAIN),
            (Leaf::Played, Weights::PLAYED),
        ] {
            assert_eq!(
                leaf_at(g, d, fx.program(), named),
                leaf_at(g, d, fx.program(), Leaf::Weighted(row)),
                "{at}: {named:?}"
            );
        }
        let (g2, mut d2) = (Box::new(*g), Box::new(*d));
        let mut x = Box::new(Scratch::ZERO);
        on_board += signals(&g2, &mut d2, fx.program(), &mut x)
            .permanents
            .iter()
            .sum::<i64>();
        seen += 1;
    };
    for r in fx.all() {
        check(&r.g, &r.d, &r.label);
    }
    let Some(start) = fx.roots.first() else {
        return;
    };
    let (mut g, mut d) = (Box::new(*start.g), Box::new(*start.d));
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut pols = [Heuristic::new(); roots::N];
    let mut ords = [0u32; roots::N];
    let mut dec = start.dec;
    for n_dec in 0..600u32 {
        let n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
        let s = usize::from(dec.answerer);
        let pcx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn: EmitStore::regions(&mut *g).turn_plan.turn_no,
        };
        ords[s] = ords[s].saturating_add(1);
        let chars = gx_view::chars::pull(&*g, &mut *d, &fx.cmdr.book, &mut *x)
            .ok()
            .map(|_| gx_view::derive::Buffer::view(&*d));
        let names = fx.cmdr.book.choosable_names();
        let ans = answer_with_names(&mut pols[s], &mut *g, chars, &dec, &buf[..n], &pcx, names);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, fx.program(), &mut *x);
        match apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, ans)
        {
            Ok(Step::Decision(nd)) => dec = nd,
            _ => break,
        }
        check(&g, &d, &format!("played@{n_dec}"));
    }
    assert!(seen > 100, "only {seen} positions were compared");
    assert!(
        on_board > 0,
        "no position had a permanent: the test compared nothing"
    );
    println!("LEAF-1: {seen} positions compared, equal under both leaves");
}

/// (t) LEAF-3: a spell cast from hand is on the stack with its card gone from
/// hand. Under the played leaf that costs its seat `HAND_W` until the spell
/// resolves; under the counted row (`Weights::COUNTED`) the spell on the stack
/// counts as the card in hand it was, so the cast costs nothing.
#[test]
fn a_cast_spell_is_not_a_loss_while_on_the_stack() {
    use gx_core::legal::{class, class_of};
    use gx_search::sim::leaf::mix;
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let Some(start) = fx.roots.first() else {
        return;
    };
    let read = |g: &St, d: &Dv| {
        let (g, mut d) = (Box::new(*g), Box::new(*d));
        let mut x = Box::new(Scratch::ZERO);
        signals(&g, &mut d, fx.program(), &mut x)
    };
    let (mut g, mut d) = (Box::new(*start.g), Box::new(*start.d));
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut pols = [Heuristic::new(); roots::N];
    let mut ords = [0u32; roots::N];
    let mut dec = start.dec;
    let mut casts = 0u32;
    for n_dec in 0..MAX_DECISIONS {
        if casts >= 8 || EmitStore::regions(&mut *g).turn_plan.turn_no > 40 {
            break;
        }
        let n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
        let s = usize::from(dec.answerer);
        let pcx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn: EmitStore::regions(&mut *g).turn_plan.turn_no,
        };
        ords[s] = ords[s].saturating_add(1);
        let chars = gx_view::chars::pull(&*g, &mut *d, &fx.cmdr.book, &mut *x)
            .ok()
            .map(|_| gx_view::derive::Buffer::view(&*d));
        let names = fx.cmdr.book.choosable_names();
        let ans = answer_with_names(&mut pols[s], &mut *g, chars, &dec, &buf[..n], &pcx, names);
        let is_cast = dec.kind == DecisionKind::Priority
            && buf[..n]
                .get(usize::from(ans))
                .is_some_and(|&c| class_of(c) == class::CAST);
        let before = read(&g, &d);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, fx.program(), &mut *x);
        match apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, ans)
        {
            Ok(Step::Decision(nd)) => dec = nd,
            _ => break,
        }
        let after = read(&g, &d);
        // A cast from hand that is now a spell on the stack: one card fewer in
        // hand, one spell more on the stack (a cast from the command zone, or
        // one whose payment is still being chosen, is not this case).
        if !is_cast || after.hand[s] != before.hand[s] - 1 || after.stack[s] != before.stack[s] + 1
        {
            continue;
        }
        casts += 1;
        let at = format!("cast@{n_dec}, seat {s}");
        let (b, a) = (
            mix(&before, Weights::PLAYED)[s],
            mix(&after, Weights::PLAYED)[s],
        );
        assert_eq!(a, b - HAND_W, "{at}: the played leaf charges the card");
        let (b, a) = (
            mix(&before, Weights::COUNTED)[s],
            mix(&after, Weights::COUNTED)[s],
        );
        assert!(a >= b, "{at}: the counted row fell: {b} -> {a}");
    }
    assert!(
        casts > 0,
        "no spell was cast from hand in the fixture's game"
    );
    println!("LEAF-3: {casts} casts from hand compared");
}
