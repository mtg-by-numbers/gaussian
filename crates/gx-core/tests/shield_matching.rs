//! `replace::matching` against every way to share out the shields (CR 615.7, 615.8).

gx_alloc::install!();

use gx_core::replace::matching::{Flow, GROUPS, SHIELDS};

/// Shields as (groups they apply to, amount left, for the next time) and the
/// damage of each group.
struct Board {
    shields: Vec<(u32, u32, bool)>,
    rooms: Vec<u32>,
}

/// Whether all shields can be used up, by trying every share.
fn tried(b: &Board) -> bool {
    fn from(b: &Board, k: usize, q: usize, need: u32, rooms: &mut [u32], held: u32) -> bool {
        let Some(&(on, _, once)) = b.shields.get(k) else {
            return true;
        };
        if need == 0 {
            let next = b.shields.get(k + 1).map_or(0, |s| s.1);
            return from(b, k + 1, 0, next, rooms, held);
        }
        if q == rooms.len() {
            return false;
        }
        let shut = on & (1 << q) == 0 || once && held & (1 << q) != 0;
        let most = if shut { 0 } else { need.min(rooms[q]) };
        (0..=most).any(|a| {
            rooms[q] -= a;
            let held = held | u32::from(once && a != 0) << q;
            let ok = from(b, k, q + 1, need - a, rooms, held);
            rooms[q] += a;
            ok
        })
    }
    let first = b.shields.first().map_or(0, |s| s.1);
    from(b, 0, 0, first, &mut b.rooms.clone(), 0)
}

fn matched(b: &Board) -> bool {
    let bits = b.shields.iter().enumerate();
    let mut flow = Flow::new(bits.fold(0, |m, (k, s)| m | u32::from(s.2) << k));
    for (q, &room) in b.rooms.iter().enumerate() {
        let on = b.shields.iter().enumerate();
        flow.group(on.fold(0, |m, (k, s)| m | (s.0 >> q & 1) << k), room);
    }
    let mut each = b.shields.iter().enumerate();
    each.all(|(k, s)| flow.fill(k, s.1))
}

#[test]
fn a_matching_is_found_wherever_there_is_one() {
    let (mut x, mut found) = (0x9E37_79B9_7F4A_7C15u64, 0);
    let mut next = |below: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) % below
    };
    for _ in 0..40_000 {
        let groups = 1 + next(4);
        let shields = (0..1 + next(4))
            .map(|_| {
                let once = next(3) == 0;
                let left = if once { 1 } else { 1 + next(3) as u32 };
                (next(1 << groups) as u32, left, once)
            })
            .collect();
        let rooms = (0..groups).map(|_| 1 + next(3) as u32).collect();
        let b = Board { shields, rooms };
        let ok = tried(&b);
        found += u32::from(ok);
        assert_eq!(matched(&b), ok, "{:?} {:?}", b.shields, b.rooms);
    }
    assert!((5_000..35_000).contains(&found), "{found}");
}

/// A full board: every shield fits only when the ones before it move over.
#[test]
fn as_many_shields_as_it_holds() {
    let mut flow = Flow::new(0);
    for q in 0..GROUPS {
        flow.group(
            if q == 0 {
                u32::MAX
            } else {
                1 << q | 1 << (q - 1)
            },
            1,
        );
    }
    assert!((0..GROUPS).all(|k| flow.fill(k, 1)));
    assert!((0..SHIELDS).all(|k| !flow.fill(k, 1)));
}
