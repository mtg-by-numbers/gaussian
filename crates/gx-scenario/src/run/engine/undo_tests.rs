//! Undo and fork at a replacement question whose rows were moved so that the question comes
//! first (`gx-core::replace::each_token`; CR 614.5, 616.1; 03 "Undo marks"): each answer taken
//! back leaves the same store, and a copy of the game answers the rest alike.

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

/// Everything the store holds of the game: objects, zones and the open frames.
fn held(g: &mut n4::Store) -> (Vec<StoreSlot>, Vec<u16>, Vec<u8>) {
    let r = g.regions();
    let used = usize::from(r.control.used);
    (
        r.slots.to_vec(),
        r.order.to_vec(),
        r.frames[..used].to_vec(),
    )
}

fn four(e: &mut CoreEngine) -> &mut Game<n4::Store> {
    match &mut e.game {
        Some(Either::N4(g)) => g,
        _ => panic!("a four-seat game"),
    }
}

#[test]
fn a_moved_question_is_undone_and_forked() {
    let sc = dsl::parse(GAME).expect("the scenario parses");
    let mut e = CoreEngine::new();
    match e.setup(&sc) {
        // No card data in this checkout.
        Err(Lined {
            item: Refusal::NotImpl(m),
            ..
        }) => return eprintln!("skipped: {m}"),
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
    let ask = acts.len() - 3;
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
