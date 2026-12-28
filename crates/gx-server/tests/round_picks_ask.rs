//! CR 101.4b: a player knows the choices made by the previous players when
//! making their choice. A decision posed to a seat in an open APNAP round
//! (`gx_core::control::choose::APNAP`) carries `"picked"`: the objects the
//! earlier seats have chosen, as the deciding seat sees them. A pick the seat
//! may not know (CR 101.4a) is listed without its `"card"`. A decision that
//! is no APNAP round carries no `"picked"`. Slots and cards are invented; the
//! frame is laid by hand, as the other server wire tests do.

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, choose};
use gx_server::json::Out;
use gx_server::posed::Posed;
use gx_server::session::{Dv, N, St};
use gx_server::view::{Defs, For, Numbers, write_ask};
use gx_server::wire::{self, Value};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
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
    f[core::mem::offset_of!(FrameChoose, ckind)] = ckind;
    for &s in picked {
        f[FrameChoose::SIZE + s as usize / 8] |= 1 << (s % 8);
    }
    r.control.depth = 1;
    r.control.top = 0;
    r.control.used = size as u16;
    Posed {
        decision: Decision {
            seat: 2,
            answerer: 2,
            kind: DecisionKind::Choose,
            topic,
            frame: 0,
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
    assert!(told > 100, "a hidden card is not named by its slot (CR 402.3)");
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
