//! Clean-room `gx-server::spellbench` session, redaction, CR 400.7 handles, elision & codec tests.

gx_alloc::install!();

use gx_core::control::{FrameKind, choose};
use gx_policy::mode::PlayMode;
use gx_server::spellbench::{Session, StepError};
use gx_server::wire::{self, Value};
use gx_state::event::{EmitStore, Event, emit, emit::frame};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n2::{Derived, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

const FOREST: u16 = 1;
const BEAR: u16 = 2;
const DECK: [u16; 20] = [1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2];

struct MiniProg;
impl Program for MiniProg {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face::default();
        match card {
            FOREST => f.types = gx_prog::subtype_kinds::ty::LAND,
            BEAR => (f.types, f.power, f.toughness) = (gx_prog::subtype_kinds::ty::CREATURE, 2, 2),
            _ => {}
        }
        f
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        (card == FOREST && i == 0).then_some(gx_prog::spell::Ability {
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: gx_prog::spell::Spell::EMPTY,
            costs: &[],
            identity: 0,
            zone: 0,
            any_player: false,
        })
    }
}

fn snap(s: &mut Session<MiniProg>, seat: Option<u8>) -> (String, Value) {
    let mut out = gx_server::json::Out::new();
    let nm = |id| ["Bear", "Forest"][(id == FOREST) as usize];
    match seat {
        Some(p) => s.write_frame_json_for(p, &mut out, nm),
        None => s.write_frame_json(&mut out, nm),
    }
    let text = out.finish();
    assert!(!text.contains('\n'));
    let val = wire::read(&text).unwrap();
    (text, val)
}
fn find_act<'a>(v: &'a Value, ty: &str) -> Option<(&'a Value, usize)> {
    let a = v.get("decision")?.get("actions")?.arr()?;
    let x = a
        .iter()
        .find(|x| x.get("type").and_then(Value::str) == Some(ty))?;
    Some((x, x.get("id")?.uint()? as usize))
}
fn bf_id(s: &mut Session<MiniProg>, p: u8) -> String {
    let (_, v) = snap(s, Some(p));
    let z = v.get("state").unwrap().get("zones").unwrap();
    let b = &z.get("battlefield").unwrap().arr().unwrap()[0];
    b.get("id").unwrap().str().unwrap().to_owned()
}
fn choose_sess(p1: [u16; 4]) -> Session<MiniProg> {
    let (mut g, mut d) = (Store::EMPTY, Derived::ZERO);
    let (h0, h1, l1) = (zone::hand(0), zone::hand(1), zone::library(1));
    let zs = [h0, h0, h0, h1, h1, l1, l1];
    let cs = [FOREST, FOREST, BEAR, p1[0], p1[1], p1[2], p1[3]];
    for (i, (&z, &c)) in zs.iter().zip(&cs).enumerate() {
        let ev = Event::zone_move(0, i as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(c) | u32::from(i > 2) << 24);
        assert!(emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    let r = g.regions();
    let sz = choose::size(r.slots.len());
    let f = &mut r.frames[0..sz];
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(sz as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[core::mem::offset_of!(FrameChoose, ckind)] = choose::kind::HAND;
    f[core::mem::offset_of!(FrameChoose, min)] = 1;
    f[core::mem::offset_of!(FrameChoose, max)] = 2;
    (r.control.depth, r.control.top, r.control.used) = (1, 0, sz as u16);
    Session::from_store(MiniProg, g, None, 99, PlayMode::MANUAL).unwrap()
}

#[test]
fn determinism_handles_and_elision() {
    let mut a = Session::new(MiniProg, [&DECK, &DECK], 42, PlayMode::SPELLBENCH_V2).unwrap();
    let mut b = Session::new(MiniProg, [&DECK, &DECK], 42, PlayMode::SPELLBENCH_V2).unwrap();
    assert_eq!(snap(&mut a, None).0, snap(&mut b, None).0);
    assert_eq!((a.step(0), a.step(0)), (b.step(0), b.step(0)));
    let (ja, v0) = snap(&mut a, None);
    assert_eq!(ja, snap(&mut b, None).0);
    let (p, id) = find_act(&v0, "play_land").unwrap();
    let hand_h = p.get("object_id").unwrap().str().unwrap();
    a.step(id).unwrap();
    assert!(bf_id(&mut a, 0) != hand_h && bf_id(&mut a, 0) != bf_id(&mut a, 1));
    assert!(a.frame().elide_counts.total() > 0);
    assert!(find_act(&snap(&mut a, None).1, "activate_mana_ability").is_none());
}

#[test]
fn redaction_and_choose_bounds() {
    let mut s1 = choose_sess([FOREST, BEAR, FOREST, BEAR]);
    let mut s2 = choose_sess([BEAR, FOREST, BEAR, FOREST]);
    let (j1, v) = snap(&mut s1, Some(0));
    assert_eq!(j1, snap(&mut s2, Some(0)).0);
    let dec = v.get("decision").unwrap();
    assert_eq!(dec.get("kind").and_then(Value::str), Some("select_object"));
    assert_eq!(dec.get("min").and_then(Value::uint), Some(1));
    assert_eq!(dec.get("max").and_then(Value::uint), Some(2));
    assert_eq!(dec.get("actions").unwrap().arr().unwrap().len(), 3);
}

#[test]
fn manual_mana_invalid_action_and_concede() {
    let mut s = Session::new(MiniProg, [&DECK, &DECK], 7, PlayMode::MANUAL).unwrap();
    while find_act(&snap(&mut s, None).1, "play_land").is_none() {
        s.step(0).unwrap();
    }
    let id = find_act(&snap(&mut s, None).1, "play_land").unwrap().1;
    s.step(id).unwrap();
    assert!(find_act(&snap(&mut s, None).1, "activate_mana_ability").is_some());
    let (before, n) = (snap(&mut s, None).0, s.frame().action_count);
    assert_eq!(s.step(n), Err(StepError::InvalidAction(n)));
    assert_eq!(snap(&mut s, None).0, before);
    let (over, (_, ov)) = (s.concede(0), snap(&mut s, None));
    assert!(over.done && over.winner == Some(1) && ov.get("decision").unwrap().is_null());
    assert_eq!(ov.get("winner").and_then(Value::str), Some("p1"));
    assert_eq!(s.step(0), Err(StepError::GameOver));
}
