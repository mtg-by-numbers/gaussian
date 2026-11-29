//! The legal list: canonical order (strictly ascending action codes), `fill`
//! and `nth` agree entry by entry, and the `Scratch` list carries the tag
//! `apply` checks (docs/hld/04-control-stack.md "Legal list", "Invariants";
//! D2; CR 103.5, 117.3d).

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, FrameKind, Outcome, step};
use gx_core::legal::{self, class, code};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// `fill` and `nth` give the same list, in canonical order, and the tag
/// matches only this store at this decision.
#[test]
fn fill_and_nth_agree_in_canonical_order() {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(9));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    {
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St>::new(&mut g, &mut d, &mut log, &mut x.staging);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
            },
        )
        .unwrap();
    }
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(dec) =
        step::<NoJournal, (), St, Scratch>(&mut g, &mut d, &mut (), &mut *x).unwrap()
    else {
        panic!("no decision")
    };
    let posing = {
        let mut log = ();
        let mut st = [0u16; 1];
        let mut cx = Ctx::<NoJournal, (), St>::new(&mut g, &mut d, &mut log, &mut st);
        cx.frame(dec.frame).unwrap()
    };
    assert_eq!(posing.kind, FrameKind::Game);
    let (n, disorder) = legal::check(&mut *g, posing, dec.kind);
    assert_eq!((n, disorder), (dec.count as u32, 0));
    for i in 0..n {
        assert_eq!(
            legal::nth(&mut *g, posing, dec.kind, i),
            Some(x.legal[i as usize])
        );
    }
    assert_eq!(legal::nth(&mut *g, posing, dec.kind, n), None);
    assert_eq!(
        &x.legal[..2],
        &[code(class::KEEP, 0), code(class::MULLIGAN, 0)]
    );
    assert!(legal::hit(&x.legal_tag, legal::store_addr(&*g), dec.tag));
    assert!(!legal::hit(
        &x.legal_tag,
        legal::store_addr(&*g),
        dec.tag + 1
    ));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(dec.kind, DecisionKind::Mulligan);
}

/// A sink counts codes that break canonical order, and `nth` stops early.
#[test]
fn sink_counts_disorder_and_stops_at_nth() {
    let mut out = [0u32; 4];
    let mut s = legal::Sink::all(&mut out);
    for c in [
        code(class::PASS, 0),
        code(class::CAST, 2),
        code(class::CAST, 1),
    ] {
        assert!(s.push(c));
    }
    assert_eq!((s.count(), s.disorder()), (3, 1));
    let mut s = legal::Sink::nth(1);
    assert!(s.push(5));
    assert!(!s.push(6));
    assert_eq!(s.found(), Some(6));
}

/// A tag never matches once cleared, and a list longer than `Scratch` holds
/// keeps no tag (04 "Data": `apply` then uses `nth`).
#[test]
fn tag_set_clear_and_overflow() {
    let mut t = [0u8; 16];
    legal::set_tag(&mut t, 0x1000, 7, 3, legal::LIST);
    assert!(legal::hit(&t, 0x1000, 7));
    assert!(!legal::hit(&t, 0x2000, 7));
    legal::clear_tag(&mut t);
    assert!(!legal::hit(&t, 0x1000, 7));
    legal::set_tag(&mut t, 0x1000, 7, 2000, legal::LIST);
    assert!(!legal::hit(&t, 0x1000, 7));
}
