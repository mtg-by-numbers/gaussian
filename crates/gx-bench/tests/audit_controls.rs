//! Negative controls of the audit (`examples/audit/`, issue #5172): a store edited to break each
//! invariant prints that invariant's name, an unedited position of a real Commander game prints
//! none, and the comparison of a decision's answers tells all-equal from differing. The edits are
//! made on a copy of the store, field by field (an `emit` event refuses most of them). Skipped,
//! saying so, when the card-data release is absent.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../examples/audit/mod.rs"]
mod audit;

use audit::{Hasher, Same, inv, same_ending};
use gx_bench::transition::n4::RealWorld;
use gx_core::control::game::Options;
use gx_core::control::{Decision, DecisionKind, FrameKind, Outcome, Topic};
use gx_state::store::ObjRef;
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;

/// A priority decision with a creature on the battlefield, after the first decisions of seed 1.
fn position() -> Option<(RealWorld, Decision, inv::Cards, usize)> {
    let (mut w, mut d, _) = RealWorld::commander_game(1, Options::DEFAULT).unwrap()?;
    let start = inv::cards(w.position().0);
    for _ in 0..4000 {
        if d.kind == DecisionKind::Priority {
            let (g, dv, ..) = w.position();
            let bf = g.zone_slots(zone::battlefield(4)).to_vec();
            let v = gx_view::derive::Buffer::view(dv);
            let creature = bf.iter().copied().find(|&s| {
                gx_view::chars::get(&v, usize::from(s))
                    .is_some_and(|e| gx_view::chars::types(&e) & 1 << 3 != 0 && g.slots[usize::from(s)].zone != zone::NONE)
            });
            if let Some(c) = creature {
                return Some((w, d, start, usize::from(c)));
            }
        }
        match w.play(&d).unwrap() {
            Outcome::Decision(n) => d = n,
            _ => return None,
        }
    }
    None
}

fn names(g: &Store, dv: &Derived, prog: &dyn Program, d: &Decision, start: &inv::Cards) -> Vec<&'static str> {
    inv::broken((g, dv, prog), d, start)
}

#[test]
fn each_invariant_prints_when_broken() {
    let Some((mut w, d, start, c)) = position() else {
        eprintln!("audit_controls: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut buf = [0u32; 512];
    let (g, dv, prog, _) = w.posed(&d, &mut buf);
    assert_eq!(names(g, dv, prog, &d, &start), Vec::<&str>::new(), "an unedited position breaks none");

    let host = usize::from(g.zone_slots(zone::battlefield(4))[0]);
    let hand = usize::from(g.zone_slots(zone::hand(0))[0]);
    type Edit<'a> = (&'a str, Box<dyn Fn(&mut Store, &mut Derived, &mut Decision)>);
    let cases: Vec<Edit> = vec![
        ("cards-changed", Box::new(move |g, _, _| g.slots[hand].card ^= 1)),
        ("zone-list-wrong-zone", Box::new(move |g, _, _| g.slots[hand].zone = zone::graveyard(0))),
        ("object-not-in-one-list", Box::new(move |g, _, _| g.slots[hand].zone = zone::NONE)),
        ("attachment-not-listed", Box::new(move |g, _, _| g.slots[c].attached = g.obj(host as u16).unwrap().to_u32())),
        ("attachment-host-gone", Box::new(move |g, _, _| {
            let r = g.obj(host as u16).unwrap();
            g.slots[c].attached = ObjRef { slot: r.slot, incarnation: r.incarnation.wrapping_add(7) }.to_u32();
        })),
        ("negative-damage", Box::new(move |g, _, _| g.slots[c].damage = 0xFFFF)),
        ("negative-counter", Box::new(move |g, _, _| g.slots[c].counters_0 = (0xFF_FFFF << 8) | 1)),
        ("leaver-owns", Box::new(move |g, _, _| g.header.seat_fields[4] |= 1 << g.slots[hand].owner())),
        ("leaver-controls", Box::new(move |g, _, _| g.header.seat_fields[4] |= 1 << g.slots[c].controller())),
        ("token-off-battlefield", Box::new(move |g, _, _| g.slots[hand].status |= status::TOKEN)),
        ("creature-lethal-damage", Box::new(move |g, _, _| g.slots[c].damage = 0x4000)),
        ("creature-toughness-zero", Box::new(move |_, dv, _| dv.chars[56 * c + 26..56 * c + 28].fill(0))),
        ("decision-without-answers", Box::new(|_, _, d| d.count = 0)),
        ("pick-minimum-over-candidates", Box::new(|g, _, d| {
            let at = usize::from(d.frame);
            g.frames[at + core::mem::offset_of!(gx_state::store::d04_control_stack::FrameHeader, kind)] = FrameKind::Choose as u8;
            g.frames[at + core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, min)] = 5;
            g.frames[at + core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, picked)] = 0;
            *d = Decision { kind: DecisionKind::Choose, topic: Topic::Plain, count: 1, ..*d };
        })),
    ];
    for (name, edit) in cases {
        let (mut g2, mut d2, mut dec) = (Box::new(*g), Box::new(*dv), d);
        edit(&mut g2, &mut d2, &mut dec);
        let got = names(&g2, &d2, prog, &dec, &start);
        assert!(got.contains(&name), "{name}: got {got:?}");
    }
}

#[test]
fn permanent_checks_print_planeswalker_and_aura() {
    let hit = |p: inv::Perm| {
        let mut out = Vec::new();
        inv::perm_broken(&p, &mut |n, bad| if bad { out.push(n) });
        out
    };
    let base = inv::Perm { creature: false, toughness: 0, damage: 0, planeswalker: false, loyalty: 0, aura: false, attached: true };
    assert_eq!(hit(inv::Perm { planeswalker: true, ..base }), ["planeswalker-no-loyalty"]);
    assert_eq!(hit(inv::Perm { planeswalker: true, loyalty: 3, ..base }), Vec::<&str>::new());
    assert_eq!(hit(inv::Perm { aura: true, attached: false, ..base }), ["aura-unattached"]);
}

#[test]
fn comparison_tells_equal_from_differing() {
    let Some((w, ..)) = position() else {
        eprintln!("audit_controls: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut h = Hasher::new();
    let a = h.of(w.position().0).unwrap();
    assert_eq!(same_ending(3, |_| Ok(a)), Same::All);
    let mut g2 = Box::new(*w.position().0);
    g2.seats[0].life -= 1;
    let b = h.of(&g2).unwrap();
    assert_ne!(a, b);
    assert_eq!(same_ending(3, |i| Ok(if i == 2 { b } else { a })), Same::Differ);
    assert!(matches!(same_ending(2, |_| Err("boom".into())), Same::Error(_)));
}

/// A copy of the live position taken after the copy played a sibling answer (#6590, 04 "Flow"):
/// the sibling line can reach the live line's next decision at the same list tag (generation,
/// frame, seat, kind, count, generator and timestamp: a library pick draws and stamps nothing)
/// with another list. `RealWorld::copy_from` forgets the copy's kept list, so at every choice of
/// 2 to 32 answers inside the first 320 decisions of seed 2, compared answer by answer on a copy
/// as the audit compares them (up to the first two that differ; the first collision is a library
/// choice at decision 308), the copy lists what the live world lists and takes every answer.
#[test]
fn a_copy_after_a_sibling_answer_lists_and_answers_as_live() {
    let seed = gx_policy::seed::game_seed(gx_policy::seed::NUMBERED, 2);
    let Some((mut w, mut d, _)) = RealWorld::commander_game(seed, Options::DEFAULT).unwrap() else {
        eprintln!("audit_controls: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let (mut work, _, _) = RealWorld::commander_game(seed, Options::DEFAULT).unwrap().expect("data present");
    let mut h = Hasher::new();
    let mut asked = 0u32;
    for at in 0..320u32 {
        let mut live = [0u32; 512];
        let n = w.posed(&d, &mut live).3;
        if d.kind != DecisionKind::Priority && d.topic != Topic::Mana && (2..=32).contains(&n) {
            asked += 1;
            let same = same_ending(n as u16, |i| {
                work.copy_from(&w);
                let mut copy = [0u32; 512];
                let cn = work.posed(&d, &mut copy).3;
                if copy[..cn] != live[..n] {
                    return Err(format!("the copy lists {:x?}, live {:x?}", &copy[..cn], &live[..n]));
                }
                work.play_at::<gx_state::journal::NoJournal>(&d, i)
                    .map_err(|e| format!("{e:?}"))?;
                h.of(work.position().0)
            });
            assert!(!matches!(same, Same::Error(_)), "decision {at} ({:?}): {same:?}", d.topic);
        }
        match w.play(&d).unwrap() {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
    }
    assert!(asked >= 5, "{asked} choices");
}
