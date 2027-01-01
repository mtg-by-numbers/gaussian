//! A `choose` option's `own` is the owner of the object the option names
//! (issue 687, #642 option A, #771). Every object operand — targets, hand
//! choices, permanent choices, activation costs, and legend choices
//! (CR 601.2c, 701.9, 701.21, 704.5j) — carries `OBJECT_BASE + slot`
//! (`16 + slot`). An option that names a seat has no `own`. Four seats play
//! invented cards; each decision's options are checked against the owners the
//! same line's view lists. Every card is invented in the IR; no card data is
//! read.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana, Players, Recipient, Target, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::bot::Policy;
use gx_server::session::{Answer, N, Session, Setup};
use gx_server::wire::{self, Ask, Value};

fn generic(n: u8) -> ManaCost {
    ManaCost {
        generic: n,
        ..ManaCost::default()
    }
}

fn activated(cost: Vec<CostPart>) -> Ability {
    Ability::Activated {
        cost: Cost { parts: cost },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddMana(vec![(Mana::B, 1)])],
            ..Default::default()
        },
    }
}

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// Card ids: 1 a land (`{T}`: add one), 2 a vanilla 1/1 for `{1}`, 3 an
/// artifact for `{1}` whose ability sacrifices a creature you control, 4 an
/// artifact for `{1}` whose ability discards a card, 5 an instant for `{1}`
/// that deals 1 damage to any target.
fn book() -> RealBook {
    let land = invented(
        "invented-land",
        Card {
            types: vec![CardType::Land],
            abilities: vec![activated(vec![CostPart::Tap])],
            ..Card::default()
        },
    );
    let bear = invented(
        "invented-creature",
        Card {
            types: vec![CardType::Creature],
            cost: Some(generic(1)),
            pt: Some((1, 1)),
            ..Card::default()
        },
    );
    let mine = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let altar = invented(
        "invented-altar",
        Card {
            types: vec![CardType::Artifact],
            cost: Some(generic(1)),
            abilities: vec![activated(vec![CostPart::Sacrifice {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: mine,
                },
                count: 1,
            }])],
            ..Card::default()
        },
    );
    let pit = invented(
        "invented-pit",
        Card {
            types: vec![CardType::Artifact],
            cost: Some(generic(1)),
            abilities: vec![activated(vec![CostPart::Discard {
                count: 1,
                filter: Filter::Any,
                random: false,
            }])],
            ..Card::default()
        },
    );
    let bolt = invented(
        "invented-bolt",
        Card {
            types: vec![CardType::Instant],
            cost: Some(generic(1)),
            abilities: vec![Ability::Spell(Body {
                targets: vec![Target {
                    kind: TargetKind::Any,
                    filter: Filter::Any,
                    players: Players::All,
                }],
                effects: vec![Effect::Damage {
                    to: Recipient::Target(0),
                    amount: Num::Fixed(1),
                }],
                ..Default::default()
            })],
            ..Card::default()
        },
    );
    RealBook::of(&[&land, &bear, &altar, &pit, &bolt]).unwrap_or_else(|e| panic!("{e}"))
}

fn session(deck: Vec<u16>, seed: u64) -> Session<RealBook> {
    let setup = Setup {
        decks: vec![deck; N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay: false,
        ..Default::default()
    };
    Session::new(book(), vec![String::new(); 3], setup).unwrap_or_else(|e| panic!("{e}"))
}

/// Every object a line's view lists, slot to owner.
fn owners(v: &Value, into: &mut BTreeMap<i64, i64>) {
    match v {
        Value::Obj(m) => {
            if let (Some(o), Some(own)) = (wire::int(v, "o"), wire::int(v, "own")) {
                into.insert(o, own);
            }
            m.iter().for_each(|(_, x)| owners(x, into));
        }
        Value::Arr(a) => a.iter().for_each(|x| owners(x, into)),
        _ => {}
    }
}

/// What the options of one decision of topic `topic` showed.
#[derive(Default, Debug)]
struct Seen {
    /// Options with an `own` that matched the view's owner of the slot.
    named: u32,
    /// Of those, ones the chooser's opponent owns.
    opponents: u32,
    /// Seat options, which carry no `own`.
    seats: u32,
}

/// Plays `s` to its end (or `max` decisions) with `pick`; checks every
/// `choose` option of the topics `hand`, `permanent` and `target` against
/// the view's owners, and tallies them by topic.
fn play(
    mut s: Session<RealBook>,
    max: u64,
    mut pick: impl FnMut(&Ask) -> Answer,
) -> BTreeMap<String, Seen> {
    let mut seen: BTreeMap<String, Seen> = BTreeMap::new();
    while s.decisions() < max {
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
        let topic = v.get("topic").and_then(Value::str).unwrap_or("").to_owned();
        if matches!(topic.as_str(), "hand" | "permanent" | "target") {
            let mut map = BTreeMap::new();
            owners(&v, &mut map);
            let t = seen.entry(topic.clone()).or_default();
            for o in a.options.iter().filter(|o| o.act == "choose") {
                let n = o.n.unwrap_or_else(|| panic!("a choose option has n"));
                if topic == "target" && n < 16 {
                    assert_eq!(o.own, None, "a seat target names no object");
                    t.seats += 1;
                    continue;
                }
                let off = i64::from(gx_core::legal::operand::OBJECT_BASE);
                let own = o
                    .own
                    .unwrap_or_else(|| panic!("{topic} option {n}: no own"));
                if let Some(&want) = map.get(&(n - off)) {
                    assert_eq!(own, want, "{topic} option {n}: own");
                }
                if topic != "target" {
                    assert_eq!(own, i64::from(seat), "{topic} option {n}: the chooser's");
                }
                t.named += 1;
                t.opponents += u32::from(own != i64::from(seat));
            }
        }
        let answer = pick(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|e| panic!("seat {seat} refused: {}", e.reason()));
    }
    seen
}

/// The first option of the kind in `want`, in that order of preference,
/// else the first listed.
fn prefer(a: &Ask, want: &[&str]) -> Answer {
    let id = want
        .iter()
        .find_map(|w| a.options.iter().find(|o| o.act == *w))
        .or(a.options.first())
        .map_or(0, |o| o.id);
    Answer {
        tag: a.tag,
        ids: vec![id],
    }
}

/// CR 701.9: a cleanup discard to hand size. Every seat passes and plays
/// nothing, a hand over seven is discarded down, and each option is the
/// chooser's own card, owner and view agreeing.
#[test]
fn a_discard_option_carries_the_choosers_seat() {
    let s = session(vec![1; 40], 3);
    let seen = play(s, 600, |a| prefer(a, &["pass", "done"]));
    let h = seen
        .get("hand")
        .unwrap_or_else(|| panic!("no discard: {seen:?}"));
    assert!(h.named >= 8, "{h:?}");
    assert_eq!(h.opponents, 0, "{h:?}");
}

/// CR 701.21: the cost of an ability that sacrifices a creature the
/// chooser controls. Every option names one of the chooser's own.
#[test]
fn a_sacrifice_option_carries_the_choosers_seat() {
    let deck: Vec<u16> = (0..40u16)
        .map(|i| [1, 2, 3, 1, 2][usize::from(i) % 5])
        .collect();
    let mut found = false;
    for seed in 1..=12 {
        let seen = play(session(deck.clone(), seed), 4000, |a| {
            prefer(
                a,
                &["activate", "play_land", "cast", "mana", "done", "pass"],
            )
        });
        if let Some(p) = seen.get("permanent") {
            assert!(p.named > 0 && p.opponents == 0, "seed {seed}: {p:?}");
            found = true;
            break;
        }
    }
    assert!(found, "no seed posed a sacrifice choice");
}

/// CR 601.2c: a target choice still names its object's owner, an
/// opponent's among them, and a seat target none.
#[test]
fn a_target_option_still_carries_the_targets_owner() {
    let deck: Vec<u16> = (0..40u16)
        .map(|i| [1, 2, 5, 1, 2][usize::from(i) % 5])
        .collect();
    let mut tally = Seen::default();
    for seed in 1..=12 {
        let mut bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
        let seen = play(session(deck.clone(), seed), 4000, |a| {
            bots[usize::from(a.seat)].choose(a)
        });
        if let Some(t) = seen.get("target") {
            tally.named += t.named;
            tally.opponents += t.opponents;
            tally.seats += t.seats;
        }
    }
    assert!(tally.seats > 0, "{tally:?}");
    assert!(tally.named > 0, "{tally:?}");
    assert!(tally.opponents > 0, "{tally:?}");
}

/// Server (`view::write_option`'s `"own"`) and encoder (`SeatView::options`'s
/// `Act::subject`) name the same slot for a hand choice, a permanent choice, an
/// object choice (`CHOOSE_OBJ`), and an activation cost choice (issues #642,
/// #771; CR 701.21).
#[test]
fn server_and_encoder_agree_on_object_operand_slots() {
    use gx_core::control::kind::topic_of;
    use gx_core::control::{
        Decision, DecisionKind, FrameKind, Topic, activate, choose, frame_size,
    };
    use gx_core::legal::operand::{CHOOSE_BASE, OBJECT_BASE};
    use gx_core::legal::{class, code};
    use gx_encode::view::{Board, Named, Pending, SeatView};
    use gx_server::json::Out;
    use gx_server::session::{Dv, St};
    use gx_server::view::{Defs, For, Numbers, write_option};
    use gx_state::event::emit::frame;
    use gx_state::event::{EmitStore, Event, emit};
    use gx_state::journal::NoJournal;
    use gx_state::zone::{self, Cause, Pos, pack_dest};

    let put = |g: &mut St, d: &mut Dv, slot: u32, z: u8, owner: u8, card: u32| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card | u32::from(owner) << 24);
        assert!(emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok());
    };

    let pose_top =
        |g: &mut St, kind: FrameKind, pc: u16, ckind: Option<u8>, sba_choice: Option<u8>| -> u16 {
            let r = g.regions();
            let size = frame_size(kind, r.slots.len(), 0);
            let at = 0usize;
            let f = r.frames.get_mut(at..at + size).expect("room for a frame");
            f.fill(0);
            f[frame::KIND] = kind as u8;
            f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
            f[frame::PC..frame::PC + 2].copy_from_slice(&pc.to_le_bytes());
            f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
            if let Some(c) = ckind {
                f[core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, ckind)] =
                    c;
            }
            if let Some(c) = sba_choice {
                f[core::mem::offset_of!(gx_state::store::d09_sba::SbaFrame, choice)] = c;
            }
            r.control.depth = 1;
            r.control.top = at as u16;
            r.control.used = (at + size) as u16;
            at as u16
        };

    let prog = book();

    // Populate slots 0..60 with distinct owners across slot - 16, slot, and
    // slot + 16 so any base disagreement resolves to a different owner and card.
    // Slot 20 is in seat 0's hand (owner 0); slots 4 and 36 are on the
    // battlefield with owners 1 and 2.
    let mut g = Box::new(St::EMPTY);
    let mut dv = Box::new(Dv::ZERO);
    for i in 0..60u32 {
        let (z, owner) = if i == 20 {
            (zone::hand(0), 0u8)
        } else if i == 4 {
            (zone::battlefield(N), 1u8)
        } else if i == 36 {
            (zone::battlefield(N), 2u8)
        } else {
            (zone::battlefield(N), ((i / 16 + i) % 4) as u8)
        };
        put(&mut g, &mut dv, i, z, owner, 100 + i);
    }

    struct Case {
        label: &'static str,
        kind: FrameKind,
        pc: u16,
        ckind: Option<u8>,
        sba_choice: Option<u8>,
        topic: Topic,
        slot: u32,
        base: u32,
        expected_owner: u8,
    }

    let cases = [
        Case {
            label: "hand choice",
            kind: FrameKind::Choose,
            pc: 0,
            ckind: Some(choose::kind::HAND),
            sba_choice: None,
            topic: Topic::Hand,
            slot: 20,
            base: CHOOSE_BASE,
            expected_owner: 0,
        },
        Case {
            label: "permanent choice",
            kind: FrameKind::Choose,
            pc: 0,
            ckind: Some(choose::kind::PERMANENT),
            sba_choice: None,
            topic: Topic::Permanent,
            slot: 37,
            base: CHOOSE_BASE,
            expected_owner: ((37 / 16 + 37) % 4) as u8,
        },
        // `CHOOSE_OBJ` (CR 701.21, 101.4): the topic the frame poses is the
        // permanent one, so the option names the permanent it picks.
        Case {
            label: "object choice",
            kind: FrameKind::Choose,
            pc: 0,
            ckind: Some(choose::kind::OBJECT),
            sba_choice: None,
            topic: topic_of(FrameKind::Choose, 0, choose::kind::OBJECT),
            slot: 37,
            base: OBJECT_BASE,
            expected_owner: ((37 / 16 + 37) % 4) as u8,
        },
        Case {
            label: "activation cost choice",
            kind: FrameKind::Activate,
            pc: activate::stage::COSTS,
            ckind: None,
            sba_choice: None,
            topic: Topic::Permanent,
            slot: 37,
            base: OBJECT_BASE,
            expected_owner: ((37 / 16 + 37) % 4) as u8,
        },
        Case {
            label: "legend choice",
            kind: FrameKind::Sba,
            pc: 0,
            ckind: None,
            sba_choice: Some(gx_view::sba_cand::obj::LEGEND as u8),
            topic: Topic::StateBased,
            slot: 37,
            base: OBJECT_BASE,
            expected_owner: ((37 / 16 + 37) % 4) as u8,
        },
    ];

    for Case {
        label,
        kind,
        pc,
        ckind,
        sba_choice,
        topic,
        slot,
        base,
        expected_owner,
    } in cases
    {
        // Sanity check that shifted slots carry distinct owners.
        let r = EmitStore::regions(&mut *g);
        assert_ne!(
            r.slots[(slot - 16) as usize].owner(),
            expected_owner,
            "{label}: slot - 16 must differ in owner"
        );
        assert_ne!(
            r.slots[(slot + 16) as usize].owner(),
            expected_owner,
            "{label}: slot + 16 must differ in owner"
        );

        let at = pose_top(&mut g, kind, pc, ckind, sba_choice);
        let c = code(class::CHOOSE, slot + base);

        let mut out = Out::new();
        let mut defs = Defs::default();
        {
            let nums = Numbers::of(&mut g);
            let mut f = For {
                g: &mut g,
                seat: 0,
                defs: &mut defs,
                nums: &nums,
            };
            write_option(&mut out, &mut f, &prog, c, topic);
        }
        let line = out.finish();
        let v = wire::read(&line).unwrap_or_else(|e| panic!("{label}: {e}"));
        let server_own = wire::int(&v, "own");
        // The option names the object it picks (`"src"`), so a client can
        // show the card, not the operand (#2424).
        let src = v
            .get("src")
            .unwrap_or_else(|| panic!("{label}: the option names no object"));
        assert_eq!(
            wire::int(src, "o"),
            Some(i64::from(slot)),
            "{label}: src slot"
        );
        assert_eq!(
            wire::int(src, "card"),
            Some(i64::from(100 + slot)),
            "{label}: src card"
        );

        let dec = Decision {
            seat: 0,
            answerer: 0,
            kind: DecisionKind::Choose,
            topic,
            frame: at,
            count: 1,
            tag: 0,
        };
        let codes = [c];
        let pending = Pending::of(&dec, &codes);
        let sv = SeatView::new(Board::new(&mut *g, None), 0);
        let act = sv
            .options(&pending)
            .expect("seat 0 answers")
            .get(0)
            .expect("one option");
        let Named::Object(pos) = act.subject else {
            panic!("{label}: expected Named::Object, got {:?}", act.subject);
        };
        let enc_obj = sv
            .objects()
            .nth(usize::from(pos))
            .unwrap_or_else(|| panic!("{label}: missing object at {pos}"));

        assert_eq!(
            enc_obj.card,
            (100 + slot) as u16,
            "{label}: encoder resolved wrong slot"
        );
        assert_eq!(
            server_own,
            Some(i64::from(expected_owner)),
            "{label}: server resolved wrong slot"
        );
        assert_eq!(
            server_own,
            Some(i64::from(enc_obj.owner)),
            "{label}: server own and encoder subject disagree"
        );
    }
    // A library choice (a search's finds, CR 701.23a) carries the slot itself,
    // with no base: the option still names its card.
    let at = pose_top(
        &mut g,
        FrameKind::Choose,
        0,
        Some(choose::kind::LIBRARY),
        None,
    );
    let _ = at;
    let mut out = Out::new();
    let mut defs = Defs::default();
    {
        let nums = Numbers::of(&mut g);
        let mut f = For {
            g: &mut g,
            seat: 0,
            defs: &mut defs,
            nums: &nums,
        };
        write_option(
            &mut out,
            &mut f,
            &prog,
            code(class::CHOOSE, 37),
            Topic::Library,
        );
    }
    let v = wire::read(&out.finish()).unwrap_or_else(|e| panic!("library: {e}"));
    let src = v
        .get("src")
        .unwrap_or_else(|| panic!("library choice names no object"));
    assert_eq!(wire::int(src, "o"), Some(37), "library: src slot");
    assert_eq!(wire::int(src, "card"), Some(137), "library: src card");
}
