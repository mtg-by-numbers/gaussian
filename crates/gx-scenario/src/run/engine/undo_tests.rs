//! Undo and fork at the replacement questions of a creation (`gx-core::replace::creation`; CR
//! 614.5, 616.1, 616.1g; 03 "Undo marks"): each answer taken back leaves the same store, and a copy
//! of the game answers the rest alike. A question asked before phase 1 saves no place in it.

use super::*;
use gx_state::event::{open_mark, rollback};

/// Two "one of each instead" effects, one that adds a token of the second kind and one that adds
/// one of the third: 15 tokens after three answers.
const GAME: &str = "scenario undo-at-a-moved-question
cites 614.5
source cr-rule 614.5
seats 4
format commander
def \"Card E\" oracle f36d1d8b-8303-44a9-ab56-531931641ea2
def \"Card A\" oracle 188da0ad-8524-4fb2-915e-1876dc9df89f
def \"Card B\" oracle 11d8fab8-93af-4291-80bd-cf9436e99f4b
def \"Card S\" oracle c34c17c7-3827-49a2-be25-67f44fdfe150

[setup]
card p1 battlefield \"Card E\" as @first
card p1 battlefield \"Card E\" as @second
card p1 battlefield \"Card A\" as @food
card p1 battlefield \"Card B\" as @treasure
card p1 hand \"Card S\" as @spell
mana p1 {R}
turn p1 main1
priority p1

[actions]
p1 cast @spell
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @first
p1 choose @food
p1 choose @treasure

[expect]
decision p1 priority main1
tokens p1 15 artifact
";

/// A token copy that enters with counters is made twice; two effects of opponents then order how
/// each of the two enters. Three answers.
const ENTRY: &str = "scenario undo-at-an-entry-question
cites 616.1g
source cr-rule 616.1g
seats 4
format commander
def \"Card A\" oracle 74f67dcf-5afb-45aa-8d4b-3cdb23f6f2a1
def \"Card B\" oracle 84dc94b2-95fb-4d53-aaa2-191cb645639f
def \"Card C\" oracle fd19a009-d1ab-4148-a829-3d4c3af1b0b2
def \"Card D\" oracle 2c24b7c3-7c90-4109-a4aa-d9cae6febf34
def \"Card S\" oracle 9e2adca5-f39c-4a09-bcce-8238ebac2c4a

[setup]
card p1 battlefield \"Card A\" as @source
card p1 battlefield \"Card B\" as @double
card p2 battlefield \"Card C\" as @untaps
card p3 battlefield \"Card D\" as @taps
card p1 hand \"Card S\" as @spell
mana p1 {1}{U}{U}
await-copy @one @source
await-copy @two @source
turn p1 main1
priority p1

[actions]
p1 cast @spell target @source
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose @untaps
p1 choose @taps
p1 choose @taps
p1 choose @untaps

[expect]
decision p1 priority main1
tapped @one
untapped @two
power @one 4
power @two 4
";

/// A token copy of a creature with riot (CR 702.136a), beside a doubler: the choice comes before
/// phase 1.
const EARLY: &str = "scenario a-question-before-phase-1
cites 702.136a
source cr-rule 702.136a
seats 4
format commander
def \"Card A\" oracle 1003304f-af01-4235-af82-6ef901bd00bf
def \"Card B\" oracle 84dc94b2-95fb-4d53-aaa2-191cb645639f
def \"Card S\" oracle 9e2adca5-f39c-4a09-bcce-8238ebac2c4a

[setup]
card p1 battlefield \"Card A\" as @source
card p1 battlefield \"Card B\" as @double
card p1 hand \"Card S\" as @spell
mana p1 {1}{U}{U}
turn p1 main1
priority p1

[actions]
p1 cast @spell target @source
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
decision p1 choose
";

/// Everything the store holds of the game: objects, zones and the open frames.
pub(super) fn held(g: &mut n4::Store) -> (Vec<StoreSlot>, Vec<u16>, Vec<u8>) {
    let r = g.regions();
    let used = usize::from(r.control.used);
    (
        r.slots.to_vec(),
        r.order.to_vec(),
        r.frames[..used].to_vec(),
    )
}

pub(super) fn four(e: &mut CoreEngine) -> &mut Game<n4::Store> {
    match &mut e.game {
        Some(Either::N4(g)) => g,
        _ => panic!("a four-seat game"),
    }
}

/// `text`'s game set up, its actions and its facts; `None` with no card data in this checkout.
fn game(sc: &dsl::Scenario) -> Option<(CoreEngine, Vec<&dsl::Action>, Vec<&dsl::Expect>)> {
    let mut e = CoreEngine::new();
    match e.setup(sc) {
        Err(Lined {
            item: Refusal::NotImpl(m),
            ..
        }) => {
            eprintln!("skipped: {m}");
            return None;
        }
        r => r.expect("setup"),
    }
    let (mut acts, mut wants) = (Vec::new(), Vec::new());
    for s in &sc.steps {
        match &s.item {
            dsl::Step::Act(a) => acts.push(a),
            dsl::Step::Expect(x) => wants.push(x),
            _ => {}
        }
    }
    Some((e, acts, wants))
}

/// Plays `text`; each of its last `asks` answers is taken back, forked, and given.
fn undone_and_forked(text: &str, asks: usize) {
    let sc = dsl::parse(text).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        return;
    };
    let ask = acts.len() - asks;
    for a in &acts[..ask] {
        e.apply(a).expect("an action");
    }
    for a in &acts[ask..] {
        let g = four(&mut e);
        let before = held(&mut g.g);
        let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
        e.apply(a).expect("the answer to take back");
        let g = four(&mut e);
        assert!(held(&mut g.g) != before, "the answer changed the game");
        rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
            .expect("rollback");
        assert!(held(&mut g.g) == before, "the store after the undo");
        // A fork takes the answer first; the game then takes the same one.
        let (store, derived) = (g.g.clone(), g.d.clone());
        e.apply(a).expect("the fork's answer");
        let g = four(&mut e);
        let fork = held(&mut g.g);
        (g.g, g.d) = (store, derived);
        e.apply(a).expect("the answer");
        assert!(held(&mut four(&mut e).g) == fork, "the fork's end");
    }
    for x in wants {
        assert!(matches!(e.observe(x), Observed::Holds), "{x:?}");
    }
}

#[test]
fn a_question_about_a_creation_is_undone_and_forked() {
    undone_and_forked(GAME, 3);
}

#[test]
fn a_question_about_an_entry_is_undone_and_forked() {
    undone_and_forked(ENTRY, 4);
}

/// The frame of a question asked before phase 1 holds cursor 0 and no applied effect: the entry
/// was staged with the batch, and phase 1 starts at the first row after the answer.
#[test]
fn a_question_before_phase_1_saves_no_place() {
    use gx_core::control::{FrameKind, frame_at};
    use gx_state::store::d07_replacement::ReplaceFrame;
    let sc = dsl::parse(EARLY).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        return;
    };
    for a in acts {
        e.apply(a).expect("an action");
    }
    for x in wants {
        assert!(matches!(e.observe(x), Observed::Holds), "{x:?}");
    }
    let r = four(&mut e).g.regions();
    // The seat's choice sits on the batch it is about.
    let mut at = r.control.top;
    let batch = loop {
        let f = frame_at(r.frames, r.control.used, at).expect("a frame");
        if f.kind == FrameKind::Replace {
            break f;
        }
        at = f.below;
    };
    let frame = &r.frames[usize::from(batch.at)..][..usize::from(batch.size)];
    let sets = <n4::Store as EmitStore>::SLOTS / 4 / 8;
    let tail = |f: usize| {
        core::mem::offset_of!(ReplaceFrame, applied) + 2 * sets + f
            - core::mem::offset_of!(ReplaceFrame, decider)
    };
    let word = |f: usize| u16::from_le_bytes([frame[tail(f)], frame[tail(f) + 1]]);
    let applied = core::mem::offset_of!(ReplaceFrame, applied);
    assert_eq!(
        word(core::mem::offset_of!(ReplaceFrame, count)),
        3,
        "the creation, its mark and its counter"
    );
    assert_eq!(word(core::mem::offset_of!(ReplaceFrame, cursor)), 0);
    assert_eq!(frame[tail(core::mem::offset_of!(ReplaceFrame, runs))], 0);
    assert!(frame[applied..applied + sets].iter().all(|&b| b == 0));
}
