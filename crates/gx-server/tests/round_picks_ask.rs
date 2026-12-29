//! CR 101.4b: a player knows the choices made by the previous players when
//! making their choice. A decision posed to a seat in an open APNAP round
//! (`gx_core::control::choose::APNAP`) carries `"picked"`: the objects the
//! earlier seats have chosen, as the deciding seat sees them. A pick the seat
//! may not know (CR 101.4a) is listed without its `"card"`. A decision that
//! is no APNAP round carries no `"picked"`. Slots and cards are invented; the
//! frame is laid by hand, as the other server wire tests do.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, choose};
use gx_server::json::Out;
use gx_server::posed::Posed;
use gx_server::session::{Dv, N, St};
use gx_server::view::{Defs, For, Numbers, write_ask};
use gx_server::wire::{self, Value};
use gx_state::event::emit::{frame, set_tail};
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// The slots of the table: 4 and 5 on the battlefield, 6 in seat 1's hand.
const PUBLIC_A: u32 = 4;
const PUBLIC_B: u32 = 5;
const HIDDEN: u32 = 6;

fn table() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (slot, z, owner) in [
        (PUBLIC_A, zone::battlefield(N), 0u8),
        (PUBLIC_B, zone::battlefield(N), 1),
        (HIDDEN, zone::hand(1), 1),
    ] {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((200 + slot) | u32::from(owner) << 24);
        assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    (g, d)
}

/// Lays a `Choose` frame of `ckind` whose pick set holds `picked`.
fn pose(g: &mut St, ckind: u8, picked: &[u32], topic: Topic) -> Posed {
    let r = g.regions();
    let size = choose::size(r.slots.len());
    let f = r.frames.get_mut(0..size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[offset_of!(FrameChoose, ckind)] = ckind;
    for &s in picked {
        f[FrameChoose::SIZE + s as usize / 8] |= 1 << (s % 8);
    }
    r.control.depth = 1;
    r.control.top = 0;
    r.control.used = size as u16;
    posed(topic, 0)
}

/// The question of seat 2 whose frame is at `frame`.
fn posed(topic: Topic, frame: u16) -> Posed {
    Posed {
        decision: Decision {
            seat: 2,
            answerer: 2,
            kind: DecisionKind::Choose,
            topic,
            frame,
            count: 0,
            tag: 0,
        },
        codes: Vec::new(),
        topic,
        commander: None,
    }
}

/// What the ask of `p` says to `seat`.
fn ask(g: &mut St, p: &Posed, seat: u8) -> Value {
    let mut out = Out::new();
    let mut defs = Defs::default();
    out.obj();
    {
        let nums = Numbers::of(g);
        let mut f = For {
            g,
            seat,
            defs: &mut defs,
            nums: &nums,
        };
        write_ask(&mut out, &mut f, None, &NoBook, p);
    }
    out.end_obj();
    wire::read(&out.finish()).unwrap_or_else(|e| panic!("{e}"))
}

struct NoBook;
impl gx_view::ce::part::Program for NoBook {
    fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face::default()
    }
}

fn picked(v: &Value) -> Option<Vec<(i64, Option<i64>)>> {
    let a = v.get("picked")?.arr()?;
    Some(
        a.iter()
            .map(|o| (wire::int(o, "o").expect("o"), wire::int(o, "card")))
            .collect(),
    )
}

const ROUND: u8 = choose::APNAP | choose::kind::PERMANENT;

/// CR 101.4b: the third seat of a round is told what the first two chose.
#[test]
fn a_later_seat_is_shown_the_earlier_picks() {
    let (mut g, _d) = table();
    let p = pose(&mut g, ROUND, &[PUBLIC_A, PUBLIC_B], Topic::Permanent);
    let v = ask(&mut g, &p, 2);
    assert_eq!(
        picked(&v),
        Some(vec![(4, Some(204)), (5, Some(205))]),
        "{v:?}"
    );
}

/// CR 101.4b: the first seat of a round has no earlier picks, and is told so.
#[test]
fn the_first_seat_is_shown_an_empty_pick_list() {
    let (mut g, _d) = table();
    let p = pose(&mut g, ROUND, &[], Topic::Permanent);
    assert_eq!(picked(&ask(&mut g, &p, 0)), Some(Vec::new()));
}

/// CR 101.4a: a pick from a hand the deciding seat cannot see stays face down.
#[test]
fn a_hidden_pick_is_listed_without_its_card() {
    let (mut g, _d) = table();
    let p = pose(&mut g, ROUND, &[HIDDEN], Topic::Permanent);
    let v = ask(&mut g, &p, 2);
    let told = i64::from(Numbers::of(&mut g).num(2, HIDDEN as u16));
    assert!(
        told > 100,
        "a hidden card is not named by its slot (CR 402.3)"
    );
    assert_eq!(picked(&v), Some(vec![(told, None)]), "{v:?}");
    let own = ask(&mut g, &p, 1);
    assert_eq!(picked(&own), Some(vec![(6, Some(206))]), "{own:?}");
}

/// A choice that is no APNAP round has no `"picked"`.
#[test]
fn a_choice_that_is_no_round_carries_no_picks() {
    let (mut g, _d) = table();
    let p = pose(
        &mut g,
        choose::kind::PERMANENT,
        &[PUBLIC_A],
        Topic::Permanent,
    );
    assert_eq!(picked(&ask(&mut g, &p, 2)), None);
}

/// A `Resolve` frame whose second set register holds `before`, what players picked before in a loop over the players,
/// under the `Choose` frame of a pick that names it and holds `own`.
fn pose_loop(g: &mut St, before: &[u32], own: &[u32]) -> Posed {
    let r = g.regions();
    let (s, resolve) = (
        r.slots.len(),
        FrameResolve::SIZE + set_tail::SETS + 2 * r.slots.len() / 8,
    );
    let size = choose::size(s);
    let f = r
        .frames
        .get_mut(0..resolve + size)
        .expect("room for both frames");
    f.fill(0);
    let (host, top) = f.split_at_mut(resolve);
    host[frame::KIND] = FrameKind::Resolve as u8;
    host[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(resolve as u16).to_le_bytes());
    host[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    host[FrameResolve::SIZE + set_tail::K] = 2;
    top[frame::KIND] = FrameKind::Choose as u8;
    top[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    top[offset_of!(FrameChoose, ckind)] = choose::kind::PERMANENT;
    top[offset_of!(FrameChoose, earlier)] = 2;
    for &i in before {
        host[FrameResolve::SIZE + set_tail::SETS + (s + i as usize) / 8] |= 1 << (i % 8);
    }
    for &i in own {
        top[FrameChoose::SIZE + i as usize / 8] |= 1 << (i % 8);
    }
    r.control.depth = 2;
    r.control.top = resolve as u16;
    r.control.used = (resolve + size) as u16;
    posed(Topic::Permanent, resolve as u16)
}
/// CR 101.4b, 101.4a: a player in a loop over the players is told the picks before too, a hidden one without its card.
#[test]
fn the_picks_of_a_loop_are_listed() {
    let (mut g, _d) = table();
    let p = pose_loop(&mut g, &[PUBLIC_A, HIDDEN], &[PUBLIC_B]);
    let told = i64::from(Numbers::of(&mut g).num(2, HIDDEN as u16));
    let mut seen = picked(&ask(&mut g, &p, 2)).expect("picks are listed");
    seen.sort_unstable();
    assert_eq!(seen, vec![(4, Some(204)), (5, Some(205)), (told, None)]);
}

/// CR 101.4b, 701.38a: who votes for an object is told how many votes each has, held in binary by the registers.
#[test]
fn the_votes_for_an_object_are_counted() {
    let (mut g, _d) = table();
    let p = pose_loop(&mut g, &[PUBLIC_A, PUBLIC_B], &[]);
    let r = g.regions();
    let f = r.frames.get_mut(..).expect("frames");
    // Both have the second digit, and one of them the first.
    f[FrameResolve::SIZE + set_tail::SETS + PUBLIC_A as usize / 8] |= 1 << (PUBLIC_A % 8);
    let top = usize::from(r.control.top);
    f[top + offset_of!(FrameChoose, earlier)] = 1 | gx_prog::op::choose_hand::DIGITS;
    let v = ask(&mut g, &p, 2);
    let mut seen: Vec<_> = (v.get("picked").and_then(Value::arr).expect("picks").iter())
        .map(|o| (wire::int(o, "card"), wire::int(o, "votes")))
        .collect();
    seen.sort_unstable();
    assert_eq!(seen, vec![(Some(204), Some(3)), (Some(205), Some(2))]);
    assert!(v.get("votes").is_none());
}

/// CR 101.4b, 701.38b: who votes for a word is told how many votes each option has.
#[test]
fn the_votes_for_a_word_are_counted() {
    let (mut g, _d) = table();
    let mut p = pose_loop(&mut g, &[], &[]);
    p.codes = (0..2)
        .map(|i| gx_core::legal::code(gx_core::legal::class::CHOOSE, i))
        .collect();
    let r = g.regions();
    let top = usize::from(r.control.top);
    r.frames[top + offset_of!(FrameChoose, ckind)] = choose::kind::OPTION;
    for (k, n) in [(1, 2u32), (2, 1)] {
        let at = offset_of!(FrameResolve, regs) + 4 * k;
        r.frames[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    let v = ask(&mut g, &p, 2);
    let votes = v.get("votes").and_then(Value::arr).expect("votes");
    assert_eq!(
        votes.iter().map(Value::int).collect::<Vec<_>>(),
        [Some(2), Some(1)]
    );
    assert!(v.get("picked").is_none());
}
