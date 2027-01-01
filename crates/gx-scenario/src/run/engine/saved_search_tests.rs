//! A game saved in the middle of a search of a library, a graveyard and a hand (CR 701.23a, 701.24a): it
//! loads and plays on to the very state of a game that was not saved, at each of its questions.

use super::undo_tests::four;
use super::*;
use gx_blob::StoreCodec as _;
use gx_core::control as ctl;

/// A creature that searches your library and/or graveyard for a cheap artifact card.
const ONE: &str = "scenario a-saved-search
cites 701.23a
source cr-rule 701.23a
seats 4
format commander
def \"Card S\" oracle 60043b87-6008-4cfa-9d8f-6ee6e3f70766
def \"Brass Idol\" oracle 09aeea91-b1dc-443f-a509-4758f052c0a7

[setup]
card p1 hand \"Card S\" as @spell
card p1 graveyard \"Brass Idol\"
card p1 graveyard \"Brass Idol\"
card p1 library \"Brass Idol\"
card p1 library \"Filler Card\" x 3
mana p1 {3}{W}
turn p1 main1
priority p1

[actions]
p1 cast @spell
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
";

/// A creature that may search your graveyard, hand and/or library for a card of each of two names.
const TWO: &str = "scenario a-saved-search-of-two-kinds
cites 701.23a
source cr-rule 701.23a
seats 4
format commander
def \"Card S\" oracle 23b2de61-a29c-4a32-b38c-408c723727ce
def \"Card G\" oracle f2ce9e55-07c0-4f36-a59e-127693fc0f62
def \"Card C\" oracle a54fb3de-0581-461e-be33-dc4f4d16a33e

[setup]
card p1 hand \"Card S\" as @spell
card p1 hand \"Card G\"
card p1 graveyard \"Card G\"
card p1 library \"Card C\"
card p1 library \"Filler Card\" x 3
mana p1 {4}{U}{U}
turn p1 main1
priority p1

[actions]
p1 cast @spell
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
";

/// The game at its first question; `None` with no card data in this checkout.
fn at_question(text: &str) -> Option<CoreEngine> {
    let sc = dsl::parse(text).expect("the scenario parses");
    let mut e = CoreEngine::with_rng_fallback(7);
    match e.setup(&sc) {
        Err(Lined {
            item: Refusal::NotImpl(m),
            ..
        }) => {
            eprintln!("skipped: {m}");
            return None;
        }
        r => r.expect("setup"),
    }
    for s in &sc.steps {
        if let dsl::Step::Act(a) = &s.item {
            e.apply(a).expect("an action");
        }
    }
    Some(e)
}

fn save(e: &mut CoreEngine) -> Vec<u8> {
    let mut b = vec![0u8; n4::Store::MAX_BYTES];
    let n = four(e).g.encode(&mut b).expect("the save");
    b.truncate(n);
    b
}

/// The state after `answers`, saved and loaded before the answer `at`; and how many answers each
/// question had.
fn play(text: &str, answers: &[u16], at: Option<usize>) -> Option<(Vec<u8>, Vec<u16>)> {
    let mut e = at_question(text)?;
    let mut counts = Vec::new();
    for (i, k) in answers.iter().enumerate() {
        if at == Some(i) {
            let b = save(&mut e);
            let g = four(&mut e);
            let mut into = Box::new(n4::Store::EMPTY);
            into.decode(&b).expect("the load");
            (g.g, g.d) = (into, Box::new(n4::Derived::ZERO));
        }
        let g = four(&mut e);
        let dec = g.pending().expect("a step").expect("a question");
        assert_ne!(dec.kind, ctl::DecisionKind::Priority, "{answers:?} at {i}");
        counts.push(dec.count);
        g.control(|g, d, log, env| {
            ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, *k)
        })
        .unwrap_or_else(|why| panic!("{answers:?} at {i}: {why:?}"));
    }
    let g = four(&mut e);
    let dec = g.pending().expect("a step").expect("the game goes on");
    assert_eq!(dec.kind, ctl::DecisionKind::Priority, "{answers:?} ends it");
    Some((save(&mut e), counts))
}

/// Every way through `text` of the answers `ways`, saved before each of them.
fn a_save_changes_nothing(text: &str, ways: &[&[u16]]) {
    for way in ways {
        let Some(plain) = play(text, way, None) else {
            return;
        };
        for at in 0..way.len() {
            assert_eq!(
                play(text, way, Some(at)),
                Some(plain.clone()),
                "{way:?} at {at}"
            );
        }
    }
}

#[test]
fn a_game_saved_in_a_search_of_two_zones_plays_on() {
    // The library or not, then a card; after "yes" a third match and "done" too.
    a_save_changes_nothing(ONE, &[&[0, 0], &[0, 1], &[1, 0], &[1, 1], &[1, 2], &[1, 3]]);
}

#[test]
fn a_game_saved_between_two_finds_plays_on() {
    // "You may", the library or not, a card of each name.
    a_save_changes_nothing(
        TWO,
        &[
            &[0],
            &[1, 0, 0],
            &[1, 0, 2],
            &[1, 1, 0, 0],
            &[1, 1, 0, 1],
            &[1, 1, 2, 0],
        ],
    );
}

/// Asserts that `hidden_slots` are zeroed in slots and cleared in every Choose and Resolve set
/// of `g` when redacted by `gx-blob::redact` for seats 1..4 (CR 400.2, 701.23a, 701.23e).
fn assert_redacted_hidden(g: &mut Game<n4::Store>, hidden_slots: &[usize]) {
    use gx_blob::redact::{Room, redact};

    let mut raw = vec![0u8; n4::Store::MAX_BYTES];
    let end = g.g.encode(&mut raw).expect("encode");
    let mut out = vec![0u8; end];
    let mut room = Box::new(Room::<n4::Store>::ZERO);
    for seat in 1u8..4 {
        let n = redact(&raw[..end], seat, &mut room, &mut out).expect("redact");
        assert_eq!(n, end);
        let mut dec = Box::new(n4::Store::EMPTY);
        assert_eq!(
            dec.decode(&out[..n]),
            Err(gx_blob::CodecError::Invalid(
                gx_blob::Invalid::RedactedResolve
            )),
            "seat {seat}: decode refuses mid-resolution redacted copy"
        );
        dec.decode_view(&out[..n]).expect("decode redacted");
        let r = dec.regions();
        for &si in hidden_slots {
            assert_eq!(r.slots[si].card, 0, "seat {seat} saw slot {si} card id");
            assert_eq!(
                r.slots[si].known & (1 << seat),
                0,
                "seat {seat} saw slot {si} known bit"
            );
        }
        assert_frames_clear(r.frames, r.control, r.slots.len(), hidden_slots, seat);
    }
}

fn assert_frames_clear(
    frames: &[u8],
    ctl: &gx_state::store::d04_control_stack::Control,
    nslots: usize,
    hidden_slots: &[usize],
    seat: u8,
) {
    use gx_state::event::emit::{frame, set_tail};
    use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};

    let mut at = usize::from(ctl.top);
    let (sbytes, cbytes) = (nslots / 8, nslots.div_ceil(8).next_multiple_of(8));
    for _ in 0..ctl.depth {
        let kind = frames[at + frame::KIND];
        let below = u16::from_le_bytes([frames[at + frame::BELOW], frames[at + frame::BELOW + 1]]);
        if kind == ctl::FrameKind::Choose as u8 {
            let base = at + FrameChoose::SIZE;
            for set in [base, base + cbytes] {
                for &si in hidden_slots {
                    assert_eq!(
                        frames[set + si / 8] & (1 << (si % 8)),
                        0,
                        "seat {seat} Choose {si}"
                    );
                }
            }
        } else if kind == ctl::FrameKind::Resolve as u8 {
            let t = at + FrameResolve::SIZE;
            for j in 0..usize::from(frames[t + set_tail::K]) {
                let base = t + set_tail::SETS + j * sbytes;
                for &si in hidden_slots {
                    assert_eq!(
                        frames[base + si / 8] & (1 << (si % 8)),
                        0,
                        "seat {seat} Resolve {j} {si}"
                    );
                }
            }
        }
        if below == frame::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
}

/// A card found in the hand or library stays hidden from every other seat in `gx-blob::redact`
/// both while the pick list is open and between picks of a two-card search (CR 400.2, 701.23e).
#[test]
fn hidden_cards_stay_redacted_before_and_between_picks() {
    for first_pick in [0u16, 2u16] {
        let Some(mut e) = at_question(TWO) else {
            return;
        };
        let g = four(&mut e);
        let hidden: Vec<usize> = {
            let r = g.g.regions();
            let (h0, l0) = (gx_state::zone::hand(0), gx_state::zone::library(0));
            r.slots
                .iter()
                .enumerate()
                .filter(|(_, sl)| sl.card != 0 && (sl.zone == h0 || sl.zone == l0))
                .map(|(i, _)| i)
                .collect()
        };
        assert!(hidden.len() >= 2, "hand and library cards present");
        for ans in [1u16, 1u16] {
            let dec = g.pending().expect("step").expect("may");
            g.control(|g, d, log, env| {
                ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, ans)
            })
            .expect("apply yes");
        }
        assert_redacted_hidden(g, &hidden);
        let dec = g.pending().expect("step").expect("pick 1");
        assert_eq!(dec.topic, ctl::Topic::Library);
        g.control(|g, d, log, env| {
            ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, first_pick)
        })
        .expect("apply pick 1");
        let dec2 = g.pending().expect("step").expect("pick 2");
        assert_eq!(dec2.topic, ctl::Topic::Library);
        assert_redacted_hidden(g, &hidden);
    }
}

/// Three permanents whose triggered abilities fire together on one death, creating
/// a 3-way `TriggerOrder` decision; placing the middle row leaves a hole in `pending`.
const WAITING_TRIGGERS: &str = "scenario a-saved-game-with-waiting-triggers
cites 603.3b
source cr-rule 603.3b
seats 4
format commander
def \"Card A\" creature 1/1 triggered dies \"GAIN_LIFE ctx.controller, #1; RET\"
def \"Card B\" creature 1/1 triggered dies \"GAIN_LIFE ctx.controller, #2; RET\"
def \"Card C\" creature 1/1 triggered dies \"GAIN_LIFE ctx.controller, #4; RET\"
def \"Card V\" creature 1/1
def \"Card S\" sorcery cost {0} target creature does \"DESTROY r0; RET\"

[setup]
card p1 battlefield \"Card A\"
card p1 battlefield \"Card B\"
card p1 battlefield \"Card C\"
card p1 battlefield \"Card V\" as @victim
card p1 hand \"Card S\" as @spell
turn p1 main1
priority p1

[actions]
p1 cast @spell target @victim
p1 pass
p2 pass
p3 pass
p4 pass
";

/// A game saved while triggers are waiting (including after placing the middle trigger
/// so `pending` has a hole), loaded, and played on reaches the exact same state as one
/// that was not saved.
#[test]
fn a_game_saved_with_waiting_triggers_plays_on() {
    let mut probe = at_question(WAITING_TRIGGERS).expect("synthetic scenario needs no card data");
    let dec = four(&mut probe).pending().expect("step").expect("question");
    assert_eq!((dec.kind, dec.count), (ctl::DecisionKind::TriggerOrder, 3));
    // Answering index 1 puts the middle trigger on the stack, leaving a hole at row 1.
    four(&mut probe)
        .control(|g, d, log, env| {
            ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, 1)
        })
        .expect("answer middle trigger");
    let g = four(&mut probe);
    assert!(!gx_state::zone::bit(&g.g.pending_free, 0), "row 0 waiting");
    assert!(gx_state::zone::bit(&g.g.pending_free, 1), "row 1 is a hole");
    assert!(!gx_state::zone::bit(&g.g.pending_free, 2), "row 2 waiting");
    a_save_changes_nothing(
        WAITING_TRIGGERS,
        &[&[0, 0], &[0, 1], &[1, 0], &[1, 1], &[2, 0], &[2, 1]],
    );
}
