//! The seat view's relations on real four-seat Commander games: attacks and
//! what they attack (CR 508.1b), blocks (509.1a), stack targets (601.2c) and
//! stack order (405.2). At sampled decisions every seat's reads agree with
//! the store, read the kit's way (each slot's list position from a walk of
//! the listed zones), and are unchanged when the kit permutes every card
//! that seat does not know: they are public. Counts only, no card names;
//! skips, saying so, when the release is absent.

gx_alloc::install!();

#[path = "relations/game.rs"]
mod game;

use game::{Game, N, St};
use gx_bench::real_cmdr;
use gx_core::control::{Outcome, combat};
use gx_encode::kit;
use gx_encode::view::{Attack, Blocking, Board, Named, SeatView, StackTarget};
use gx_state::event::{EmitStore, stack_word};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};

// ------------------------------------------------------------ the checks

/// Everything the relation reads say to one seat.
#[derive(Debug, PartialEq, Eq)]
struct Reads {
    attacks: Vec<Attack>,
    blocks: Vec<Blocking>,
    targets: Vec<StackTarget>,
    stack: Vec<Option<u16>>,
}

fn reads(g: &mut St, seat: u8) -> Reads {
    let v = SeatView::new(Board::new(g, None), seat);
    Reads {
        attacks: v.attacks().collect(),
        blocks: v.blocks().collect(),
        targets: v.stack_targets().collect(),
        stack: (0..v.object_count() as u16)
            .map(|at| v.stack_index(at))
            .collect(),
    }
}

/// The listed slots in list order, by the kit's own walk of the zones.
fn listed(g: &mut St, seat: u8) -> Vec<u16> {
    let r = g.regions();
    let seg = |z| zone::segment(r.order, r.zones, r.index, z).to_vec();
    let mut out = Vec::new();
    for z in [
        zone::battlefield(N),
        zone::stack(N),
        zone::exile(N),
        zone::command(N),
    ] {
        out.extend(seg(z));
    }
    for k in 0..N {
        out.extend(seg(zone::graveyard((usize::from(seat) + k) % N)));
    }
    out.extend(seg(zone::hand(usize::from(seat))));
    out
}

/// What a seat- or object-naming word should read as, for `seat`.
fn word(g: &mut St, list: &[u16], seat: u8, t: u32) -> Named {
    if t == stack_word::UNCHOSEN {
        return Named::None;
    }
    if t < 0x1_0000 {
        return Named::Seat(((t as usize + N - usize::from(seat)) % N) as u8);
    }
    resolve(g.regions().slots, ObjRef::from_u32(t))
        .and_then(|s| list.iter().position(|&x| x == s))
        .map_or(Named::Unlisted, |i| Named::Object(i as u16))
}

#[derive(Default, Debug)]
struct Seen {
    positions: u32,
    attacks_on_seats: u32,
    blocks: u32,
    object_targets: u32,
    seat_targets: u32,
    stack_objects: u32,
}

/// Seat `seat`'s reads against the store, read the kit's way.
fn check_store(g: &mut St, seat: u8, got: &Reads, seen: &mut Seen) {
    let list = listed(g, seat);
    let slots: Vec<_> = g.regions().slots.to_vec();
    let st = |at: u16| slots[usize::from(list[usize::from(at)])].status;
    let attacking = list
        .iter()
        .filter(|&&s| slots[usize::from(s)].status & status::ATTACKING != 0)
        .count();
    assert_eq!(
        got.attacks.len(),
        attacking,
        "one attack per attacking creature"
    );
    for a in &got.attacks {
        assert_ne!(st(a.attacker) & status::ATTACKING, 0);
        seen.attacks_on_seats += u32::from(matches!(a.target, Named::Seat(_)));
    }
    for b in &got.blocks {
        assert_ne!(st(b.blocker) & status::BLOCKING, 0, "{b:?}");
        assert_ne!(st(b.attacker) & status::ATTACKING, 0, "{b:?}");
        seen.blocks += 1;
    }
    let r = g.regions();
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(N)).to_vec();
    let top = list.iter().position(|&s| Some(&s) == stack.first());
    let mut want = Vec::new();
    for (k, &s) in stack.iter().enumerate() {
        let r = g.regions();
        let run = stack_word::run(slots[usize::from(s)].targets_at)
            .map_or(Vec::new(), |(f, n)| r.targets[f..f + n].to_vec());
        for (i, t) in run.iter().enumerate() {
            let source = (top.expect("a top") + k) as u16;
            let target = word(g, &list, seat, t.to_u32());
            want.push(StackTarget {
                source,
                index: i as u8,
                target,
            });
        }
    }
    assert_eq!(got.targets, want, "stack targets");
    for t in &got.targets {
        seen.object_targets += u32::from(matches!(t.target, Named::Object(_)));
        seen.seat_targets += u32::from(matches!(t.target, Named::Seat(_)));
    }
    for (at, k) in got.stack.iter().enumerate() {
        let on = stack.iter().position(|&s| s == list[at]);
        assert_eq!(k.map(usize::from), on, "stack index of list position {at}");
    }
    seen.stack_objects += stack.len() as u32;
}

/// Attacks, blocks, stack targets and stack order on real games: each read
/// agrees with the store for every seat and is unchanged by the kit's
/// hidden-card permutation (two permutations per seat).
#[test]
fn relations_are_public_and_agree_with_the_store() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => {
            println!("relations: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let mut seen = Seen::default();
    for seed in 11..19u64 {
        let (mut w, mut d) = Game::start(&c, seed);
        let mut n = 0u64;
        while w.turn() <= 40 {
            let r = w.g.regions();
            let busy = combat::rows(&*r.combat) > 0
                || !zone::segment(r.order, r.zones, r.index, zone::stack(N)).is_empty();
            if w.turn() >= 2 && (busy || n.is_multiple_of(11)) {
                seen.positions += 1;
                for seat in 0..N as u8 {
                    let got = reads(&mut w.g, seat);
                    check_store(&mut w.g, seat, &got, &mut seen);
                    for k in 0..2 {
                        let u = kit::permute(&mut *w.g, seat, seed ^ n ^ k);
                        let again = reads(&mut w.g, seat);
                        kit::restore(&mut *w.g, &u);
                        assert_eq!(again, got, "seed {seed} decision {n} seat {seat}");
                    }
                }
            }
            let codes = w.codes(&d);
            let i = w.choose(&d, &codes);
            match w.apply(&d, i) {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
            n += 1;
        }
    }
    println!("relations: {seen:?}");
    assert!(seen.attacks_on_seats > 0, "{seen:?}");
    assert!(seen.blocks > 0, "{seen:?}");
    assert!(seen.object_targets > 0, "{seen:?}");
    assert!(seen.seat_targets > 0, "{seen:?}");
    assert!(seen.stack_objects > 0, "{seen:?}");
}
