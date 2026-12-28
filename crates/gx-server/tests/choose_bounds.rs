// card-data: none (hand-built cards)
//! Track B · Slice 2b (`27-decision-api.md` §1/§4): a `Choose` decision over
//! objects emits remaining `"min"` and `"max"` bounds clamped to open
//! candidates (CR 609.3) via `gx_core::control::choose::bounds`. Non-pick
//! `Choose` kinds and non-`Choose` decisions (such as `Priority`) omit both.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, choose};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::json::Out;
use gx_server::posed::Posed;
use gx_server::session::{Answer, N, Session, Setup, St};
use gx_server::view::{Defs, For, Numbers, write_ask};
use gx_server::wire::{self, Value};
use gx_state::event::EmitStore;
use gx_state::event::emit::frame;
use gx_state::store::d04_control_stack::FrameChoose;

struct NoBook;
impl gx_view::ce::part::Program for NoBook {
    fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face::default()
    }
}

fn pose(
    g: &mut St,
    kind: DecisionKind,
    ckind: u8,
    min: u8,
    max: u8,
    picked: u8,
    codes: Vec<u32>,
) -> Posed {
    let r = g.regions();
    let size = choose::size(r.slots.len());
    let f = r.frames.get_mut(0..size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[core::mem::offset_of!(FrameChoose, ckind)] = ckind;
    f[core::mem::offset_of!(FrameChoose, min)] = min;
    f[core::mem::offset_of!(FrameChoose, max)] = max;
    f[core::mem::offset_of!(FrameChoose, picked)] = picked;
    r.control.depth = 1;
    r.control.top = 0;
    r.control.used = size as u16;
    Posed {
        decision: Decision {
            seat: 0,
            answerer: 0,
            kind,
            topic: Topic::Permanent,
            frame: 0,
            count: codes.len() as u16,
            tag: 0,
        },
        codes,
        topic: Topic::Permanent,
        commander: None,
    }
}

fn ask_bounds(g: &mut St, p: &Posed) -> (Option<i64>, Option<i64>) {
    let mut out = Out::new();
    let mut defs = Defs::default();
    out.obj();
    {
        let nums = Numbers::of(g);
        let mut f = For {
            g,
            seat: 0,
            defs: &mut defs,
            nums: &nums,
        };
        write_ask(&mut out, &mut f, None, &NoBook, p);
    }
    out.end_obj();
    let v = wire::read(&out.finish()).unwrap_or_else(|e| panic!("{e}"));
    (wire::int(&v, "min"), wire::int(&v, "max"))
}

fn pick_codes(n: u32, with_done: bool) -> Vec<u32> {
    let mut codes: Vec<u32> = (0..n)
        .map(|i| code(class::CHOOSE, OBJECT_BASE + i))
        .collect();
    if with_done {
        codes.push(code(class::DONE, 0));
    }
    codes
}

#[test]
fn choose_bounds_report_remaining_and_clamp_to_open_candidates() {
    use choose::kind;
    let mut g = Box::new(St::EMPTY);

    // Choose 2 of 3 objects -> min:2, max:2; after picking 1 -> min:1, max:1.
    let p = pose(
        &mut g,
        DecisionKind::Choose,
        kind::OBJECT,
        2,
        2,
        0,
        pick_codes(3, false),
    );
    assert_eq!(ask_bounds(&mut g, &p), (Some(2), Some(2)));
    let p = pose(
        &mut g,
        DecisionKind::Choose,
        kind::OBJECT,
        2,
        2,
        1,
        pick_codes(2, false),
    );
    assert_eq!(ask_bounds(&mut g, &p), (Some(1), Some(1)));

    // Choose up to 3 from 2 (DONE must not count as an open candidate) -> min:0, max:2.
    let p = pose(
        &mut g,
        DecisionKind::Choose,
        kind::OBJECT,
        0,
        3,
        0,
        pick_codes(2, true),
    );
    assert_eq!(ask_bounds(&mut g, &p), (Some(0), Some(2)));

    // CR 609.3: choose 3 from 2 -> clamped to min:2, max:2; any number from 4 -> min:0, max:4.
    let p = pose(
        &mut g,
        DecisionKind::Choose,
        kind::OBJECT,
        3,
        3,
        0,
        pick_codes(2, false),
    );
    assert_eq!(ask_bounds(&mut g, &p), (Some(2), Some(2)));
    let p = pose(
        &mut g,
        DecisionKind::Choose,
        kind::OBJECT,
        0,
        u8::MAX,
        0,
        pick_codes(4, true),
    );
    assert_eq!(ask_bounds(&mut g, &p), (Some(0), Some(4)));

    // Non-pick Choose kinds omit min/max; Priority omits min/max.
    for ck in [
        kind::YES_NO,
        kind::FLOW,
        kind::MODAL,
        kind::DAMAGE,
        kind::PAY,
        kind::NAME,
        kind::TYPE,
        kind::COLOUR,
        kind::WORD,
        kind::OPTION,
        kind::PLAYER,
    ] {
        let p = pose(
            &mut g,
            DecisionKind::Choose,
            ck,
            1,
            1,
            0,
            pick_codes(2, false),
        );
        assert_eq!(ask_bounds(&mut g, &p), (None, None), "ckind={ck}");
    }
    let prio = pose(
        &mut g,
        DecisionKind::Priority,
        kind::OBJECT,
        1,
        1,
        0,
        pick_codes(2, false),
    );
    assert_eq!(ask_bounds(&mut g, &prio), (None, None));
}

/// Live `Session` wire check: a `{0}` sorcery draws 3 cards so cleanup asks
/// for 2 discards (`min:2, max:2` then `min:1, max:1`), while `Priority` omits
/// both fields.
#[test]
fn session_decision_emits_bounds_on_multi_discard_and_omits_on_priority() {
    let draw3 = Lowered {
        oracle_id: "invented-draw3".to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card: Card {
            types: vec![CardType::Sorcery],
            cost: Some(ManaCost::default()),
            abilities: vec![Ability::Spell(Body {
                effects: vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(3))],
                ..Default::default()
            })],
            ..Card::default()
        },
        ..Default::default()
    };
    let book = RealBook::of(&[&draw3]).unwrap_or_else(|e| panic!("{e}"));
    let setup = Setup {
        decks: vec![vec![1; 40]; N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed: 7,
        autopay: false,
        ..Default::default()
    };
    let mut s = Session::new(book, vec![String::new()], setup).unwrap_or_else(|e| panic!("{e}"));
    let mut cast_once = false;
    let mut prio_checked = 0usize;
    let mut hand_bounds: Vec<(i64, i64)> = Vec::new();
    for _ in 0..200 {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    let a = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                    ask = Some((seat, v, a));
                }
            }
        }
        let Some((seat, v, a)) = ask else { break };
        if a.kind == "priority" {
            assert_eq!(wire::int(&v, "min"), None, "priority must omit min");
            assert_eq!(wire::int(&v, "max"), None, "priority must omit max");
            prio_checked += 1;
        }
        if v.get("topic").and_then(Value::str) == Some("hand") {
            let lo = wire::int(&v, "min").expect("hand choose emits min");
            let hi = wire::int(&v, "max").expect("hand choose emits max");
            hand_bounds.push((lo, hi));
            if hand_bounds.len() >= 3 {
                break;
            }
        }
        let id = if !cast_once && a.kind == "priority" {
            if let Some(o) = a.options.iter().find(|o| o.act == "cast") {
                cast_once = true;
                o.id
            } else {
                a.options[0].id
            }
        } else {
            a.options
                .iter()
                .find(|o| matches!(o.act.as_str(), "keep" | "pass" | "done"))
                .or(a.options.first())
                .map_or(0, |o| o.id)
        };
        s.answer(seat, &Answer { tag: a.tag, ids: vec![id] })
            .unwrap_or_else(|e| panic!("seat {seat} refused: {}", e.reason()));
    }
    assert!(prio_checked > 0);
    // Opening 7 + turn-1 draw 1 - 1 cast + 3 drawn = 10 -> discard 3: (3,3), (2,2), (1,1).
    assert_eq!(hand_bounds, vec![(3, 3), (2, 2), (1, 1)]);
}
