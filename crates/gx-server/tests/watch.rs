//! Viewer lines for spectators (#650, #781): a session writes a viewer that
//! is no seat its own `update` and `view` lines, under the seat rule for
//! `PUBLIC` (CR 400.2: an object's identity only when every seat still in the
//! game may know it) and every live object for `ALL`; the seats' own lines
//! do not change. Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_server::bot::Policy;
use gx_server::session::{N, Session};
use gx_server::view;
use gx_server::wire;

type Sess = Session<&'static RealBook>;

fn game(seed: u64) -> Option<(Sess, &'static RealBook, Vec<String>)> {
    let r = gx_server::real::program().unwrap_or_else(|e| panic!("{e}"))?;
    let setup = gx_server::real::setup(r, seed, false);
    let s = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
    Some((s, &r.book, r.names.clone()))
}

fn random4(seed: u64) -> [Policy; N] {
    core::array::from_fn(|i| Policy::random(seed, i as u8))
}

/// Every seat's waiting lines, in seat order.
fn take_seats(s: &mut Sess) -> Vec<(u8, String)> {
    (0..N as u8)
        .flat_map(|seat| s.take_out(seat).into_iter().map(move |l| (seat, l)))
        .collect()
}

/// The decision among `lines`: the seat it is posed to, and its ask.
fn ask(lines: &[(u8, String)]) -> Option<(u8, wire::Ask)> {
    let mut found = None;
    for (seat, line) in lines {
        let v = wire::read(line).unwrap_or_else(|e| panic!("{e}"));
        if wire::kind(&v) == "decision" {
            found = Some((*seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
        }
    }
    found
}

/// Every `(slot, card)` a line names: an object member that carries both.
fn cards(v: &wire::Value) -> Vec<(u16, i64)> {
    fn walk(v: &wire::Value, out: &mut Vec<(u16, i64)>) {
        match v {
            wire::Value::Obj(m) => {
                let slot = v.get("o").and_then(wire::Value::int);
                if let (Some(o), Some(c)) = (slot, v.get("card").and_then(wire::Value::int)) {
                    out.push((u16::try_from(o).unwrap_or(u16::MAX), c));
                }
                for (_, x) in m {
                    walk(x, out);
                }
            }
            wire::Value::Arr(a) => {
                for x in a {
                    walk(x, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(v, &mut out);
    out
}

/// CR 400.2: a public spectator is sent no object the identity of which a
/// seat still in the game may not see: the slot of every `card` it is sent is
/// hidden from no live seat.
#[test]
fn a_public_watcher_never_names_a_card_some_live_seat_cannot_see() {
    let Some((mut s, _, _)) = game(7) else {
        println!("watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    s.watch(view::PUBLIC).unwrap_or_else(|e| panic!("{e}"));
    let mut bots = random4(7);
    let mut updates = 0u64;
    while s.decisions() < 400 {
        let lines = take_seats(&mut s);
        let Some((seat, a)) = ask(&lines) else { break };
        let answer = bots[usize::from(seat)].choose(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        for line in s.take_watch() {
            let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
            if wire::kind(&v) == "over" {
                continue;
            }
            assert_eq!(wire::kind(&v), "update", "{line:.200}");
            updates += 1;
            let left = s.left();
            let hidden: Vec<u16> = (0..N as u8)
                .filter(|k| left & (1 << k) == 0)
                .flat_map(|k| s.hidden_from(k))
                .collect();
            for (slot, card) in cards(&v) {
                assert!(
                    !hidden.contains(&slot),
                    "the public viewer was sent slot {slot} (card {card}), hidden from a live seat: {line:.400}"
                );
            }
        }
    }
    println!(
        "watch: {} updates over {} decisions",
        updates,
        s.decisions()
    );
    assert!(updates > 0, "the public viewer was sent no update");
}

/// A viewer that is no seat has no hand, so `PUBLIC` lists none and `ALL`
/// lists every seat's: after the opening deal all four hands are named.
#[test]
fn an_all_watcher_sees_every_hand() {
    let Some((mut s, _, _)) = game(7) else {
        println!("watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    s.watch(view::ALL).unwrap_or_else(|e| panic!("{e}"));
    let lines = s.resync_watch();
    assert_eq!(lines.len(), 1, "a view while the game runs");
    let v = wire::read(&lines[0]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(wire::kind(&v), "view");
    let view = v.get("view").unwrap_or_else(|| panic!("no view"));
    assert_eq!(
        view.get("viewer").and_then(wire::Value::str),
        Some("all"),
        "a viewer is named by its kind"
    );
    assert!(view.get("seat").is_none(), "a viewer is no seat");
    let zones = view
        .get("zones")
        .and_then(wire::Value::arr)
        .unwrap_or_else(|| panic!("no zones"));
    let hands: Vec<&wire::Value> = zones
        .iter()
        .filter(|z| z.get("z").and_then(wire::Value::str) == Some("hand"))
        .collect();
    assert_eq!(hands.len(), N, "every seat's hand is listed");
    for h in hands {
        let objs = h.get("objs").and_then(wire::Value::arr).unwrap_or_default();
        assert!(!objs.is_empty(), "a dealt hand is listed with its cards");
        assert!(
            objs.iter().all(|o| o.get("card").is_some()),
            "every hand card is named"
        );
    }
}

/// A watcher changes nothing a seat reads: two sessions of seed 7 driven
/// alike, one with a public viewer attached, send every seat the same lines.
#[test]
fn a_seat_view_is_unchanged_by_a_watcher() {
    let Some((mut plain, _, _)) = game(7) else {
        println!("watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let Some((mut watched, _, _)) = game(7) else {
        return;
    };
    watched
        .watch(view::PUBLIC)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut bots = random4(7);
    let mut updates = 0u64;
    while plain.decisions() < 200 {
        let a = take_seats(&mut plain);
        let b = take_seats(&mut watched);
        assert_eq!(a, b, "a viewer changed a seat's lines");
        let Some((seat, ask)) = ask(&a) else { break };
        let answer = bots[usize::from(seat)].choose(&ask);
        plain
            .answer(seat, &answer)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        watched
            .answer(seat, &answer)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        updates += watched.take_watch().len() as u64;
    }
    assert!(updates > 0, "the viewer was sent nothing");
}

/// A viewer is never a seat, and one session carries one viewer.
#[test]
fn watch_refuses_a_seat_and_a_second_viewer() {
    let Some((mut s, _, _)) = game(7) else {
        println!("watch: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    assert_eq!(s.watching(), 0, "no viewer at first");
    assert!(s.watch(0).is_err(), "a seat is not a viewer");
    assert!(s.watch(view::PUBLIC).is_ok());
    assert_eq!(s.watching(), view::PUBLIC);
    assert!(s.watch(view::ALL).is_err(), "a second viewer is refused");
    assert_eq!(s.watching(), view::PUBLIC);
    assert!(s.watch(view::PUBLIC).is_ok(), "the same viewer again");
}
