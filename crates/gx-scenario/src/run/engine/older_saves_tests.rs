//! Games saved at a question a token asks as it enters by an engine that asked before the creation was
//! settled (`gx-core::act::entering::late::older`; CR 614.5, 614.12a, 616.1g): they load, and every
//! answer leads where a game played from the start by this engine leads.

use super::undo_tests::four;
use super::*;
use gx_blob::StoreCodec as _;
use gx_core::control as ctl;
use gx_state::event::EventKind;
use std::collections::BTreeSet;

/// A copy of `keyword`'s creature is made, beside a doubler when `twice`; `more` are other cards of
/// the setup.
fn board(keyword: &str, more: &str, twice: bool) -> String {
    let double = if twice {
        "card p1 battlefield \"Card D\"\n"
    } else {
        ""
    };
    format!(
        "scenario an-older-save
cites 616.1g
source cr-rule 616.1g
seats 4
format commander
def \"Card K\" oracle {keyword}
def \"Card D\" oracle 84dc94b2-95fb-4d53-aaa2-191cb645639f
def \"Card B\" oracle 0994d596-0b15-4156-8e94-5b566dcad6cd
def \"Card H\" oracle 5cee3505-0291-4f1b-9e5f-2909a31acd8e
def \"Card C\" oracle 2c24b7c3-7c90-4109-a4aa-d9cae6febf34
def \"Card S\" oracle 9e2adca5-f39c-4a09-bcce-8238ebac2c4a

[setup]
card p1 battlefield \"Card K\" as @source{more}
{double}card p1 hand \"Card S\" as @spell
mana p1 {{1}}{{U}}{{U}}
turn p1 main1
priority p1

[actions]
p1 cast @spell target @source
p1 pass
p2 pass
p3 pass
p4 pass
"
    )
}

/// Creates X tokens that are copies of a creature.
const COPIES: &str = "2e17cd4c-ebf0-40d0-b52d-b4d84bbcf7b3";

/// A Saga with read ahead returns from the graveyard.
const SAGA: &str = "scenario an-older-save-of-a-saga
cites 702.155b
source cr-rule 702.155b
seats 4
format commander
def \"Card K\" oracle 9b87b4cd-4fb9-4bb3-b4c0-de1fcc6f44a2
def \"Card S\" oracle 523ae937-5535-490d-96ea-07f331b5e5ad

[setup]
card p1 graveyard \"Card K\"
card p1 hand \"Card S\" as @spell
mana p1 {3}{W}
turn p1 main1
priority p1

[actions]
p1 cast @spell
p1 pass
p2 pass
p3 pass
p4 pass
";

/// The game at its first question, played by an engine with `mutation`; `None` with no card data in
/// this checkout.
fn at_question(text: &str, mutation: Mutation) -> Option<CoreEngine> {
    let sc = dsl::parse(text).expect("the scenario parses");
    let mut e = CoreEngine::new();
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
    e.mutation = mutation;
    for s in &sc.steps {
        if let dsl::Step::Act(a) = &s.item {
            e.apply(a).expect("an action");
        }
    }
    Some(e)
}

/// The objects on the battlefield, each player's with their counters, and the riot answers for haste.
fn end(g: &mut Game<n4::Store>) -> String {
    let r = g.g.regions();
    let bf = gx_state::zone::battlefield(4);
    let mut all: Vec<_> = (r.slots.iter())
        .filter(|s| s.zone == bf)
        .map(|s| {
            let n = gx_view::sba_cand::counter::counters_total(r.counter_spill, s);
            (s.controller(), s.card, n)
        })
        .collect();
    all.sort_unstable();
    let haste = (r.links.iter())
        .filter(|l| l.owner != 0 && l.link == gx_core::chosen::RIOT_LINK)
        .filter(|l| l.value == gx_core::chosen::RIOT_HASTE)
        .count();
    format!("{all:?} {haste}")
}

/// Every end the open questions of `e` lead to, answered by `mutation`; `at` sees the engine at each.
fn walk(e: &mut CoreEngine, ends: &mut BTreeSet<String>, at: &mut dyn FnMut(&mut CoreEngine)) {
    let dec = four(e)
        .pending()
        .expect("a step")
        .expect("the game goes on");
    if dec.kind == ctl::DecisionKind::Priority {
        ends.insert(end(four(e)));
        return;
    }
    at(e);
    for k in 0..dec.count {
        let g = four(e);
        let kept = (g.g.clone(), g.d.clone());
        answer(g, &dec, k);
        walk(e, ends, at);
        let g = four(e);
        (g.g, g.d) = kept;
    }
}

fn answer(g: &mut Game<n4::Store>, dec: &ctl::Decision, k: u16) {
    g.control(|g, d, log, env| {
        ctl::apply::<Full, Counts, n4::Store, ScenarioTape>(g, d, log, env, dec.tag, k)
    })
    .unwrap_or_else(|why| panic!("answer {k}: {why:?}"));
}

fn saved(e: &mut CoreEngine) -> Vec<u8> {
    let mut b = vec![0u8; n4::Store::MAX_BYTES];
    let n = four(e).g.encode(&mut b).expect("the save");
    b.truncate(n);
    b
}

fn load(e: &mut CoreEngine, b: &[u8]) {
    let g = four(e);
    let mut into = Box::new(n4::Store::EMPTY);
    into.decode(b).expect("the load");
    (g.g, g.d) = (into, Box::new(n4::Derived::ZERO));
}

fn before() -> Mutation {
    Mutation::by_name("EntryBeforeCreation").expect("the older order")
}

/// Saves the older engine's game at each of its questions, reads each save, and plays on every way.
fn older_saves_go_on(text: &str, twice: bool) {
    let Some(mut e) = at_question(text, Mutation::None) else {
        return;
    };
    let mut fresh = BTreeSet::new();
    walk(&mut e, &mut fresh, &mut |_| {});
    let mut old = at_question(text, before()).expect("card data");
    let (mut saves, mut older) = (Vec::new(), BTreeSet::new());
    // The older engine answers for itself with its own order on.
    walk(&mut old, &mut older, &mut |e| {
        saves.push(saved(e));
    });
    assert!(!saves.is_empty(), "the older engine asks");
    if !twice {
        assert_eq!(older, fresh, "one token: the order makes no difference");
    }
    let mut all = BTreeSet::new();
    for (i, b) in saves.iter().enumerate() {
        load(&mut e, b);
        let mut ends = BTreeSet::new();
        walk(&mut e, &mut ends, &mut |_| {});
        assert!(
            ends.is_subset(&fresh),
            "save {i}: {ends:?} not in {fresh:?}"
        );
        all.extend(ends);
    }
    assert_eq!(all, fresh, "no end is lost");
}

/// One test for each question asked before a counter is put on: riot, riot beside the token's own
/// counters, amplify, devour, tribute, unleash.
macro_rules! asks {
    ($($name:ident: $id:literal, $more:literal;)*) => {$(
        #[test]
        fn $name() {
            older_saves_go_on(&board($id, $more, false), false);
            older_saves_go_on(&board($id, $more, true), true);
        }
    )*};
}

asks! {
    an_older_save_at_riot_goes_on: "1003304f-af01-4235-af82-6ef901bd00bf", "";
    an_older_save_at_riot_keeps_the_own_counters_once: "bf86376d-474d-4658-8cf3-d0e2a01cdfff", " counter +1/+1 4";
    an_older_save_at_amplify_is_not_asked_twice: "377177f3-65e5-4909-bf12-48a473b1861d", "\ncard p1 hand \"Card H\"";
    an_older_save_at_devour_goes_on: "5797684a-a022-45d2-aa2e-4d375b33017e", "\ncard p1 battlefield \"Card B\"";
    an_older_save_at_tribute_goes_on: "ef0c8193-8cbe-409e-9c2e-96b46ffcc420", "";
    an_older_save_at_unleash_goes_on: "dbe3e317-3c39-4b38-ae06-eae02a910c37", "";
}

/// Two tokens from one spell, beside a doubler and an effect on the counters of what enters: the
/// older engine's save between their two questions holds the entry of both, own counters and all
/// (CR 614.5, 616.1e).
#[test]
fn an_older_save_between_two_riot_questions_keeps_the_own_counters_once() {
    let one = board(
        "bf86376d-474d-4658-8cf3-d0e2a01cdfff",
        " counter +1/+1 4\ncard p2 battlefield \"Card C\"",
        true,
    );
    let two = (one.replace("9e2adca5-f39c-4a09-bcce-8238ebac2c4a", COPIES))
        .replace("mana p1 {1}{U}{U}", "mana p1 {R}{R}{R}{R}{R}")
        .replace("cast @spell target", "cast @spell x 2 target");
    let Some(mut old) = at_question(&two, before()) else {
        return;
    };
    let mut saves = Vec::new();
    line(&mut old, false, &mut |e| saves.push(saved(e)));
    assert!(saves.len() > 1, "two questions");
    let mut e = at_question(&two, Mutation::None).expect("card data");
    for (i, b) in saves.iter().enumerate() {
        for last in [false, true] {
            load(&mut e, b);
            line(&mut e, last, &mut |_| {});
            let n = counters(four(&mut e));
            // The source and four tokens: four own counters, and one more from riot.
            assert_eq!(n.len(), 5, "save {i}: {n:?}");
            assert!(n.iter().all(|n| matches!(n, 4 | 5)), "save {i}: {n:?}");
        }
    }
}

/// Answers every question of `e` with its first option, or its `last`; `at` sees the engine at each.
fn line(e: &mut CoreEngine, last: bool, at: &mut dyn FnMut(&mut CoreEngine)) {
    loop {
        let dec = four(e)
            .pending()
            .expect("a step")
            .expect("the game goes on");
        if dec.kind == ctl::DecisionKind::Priority {
            return;
        }
        at(e);
        answer(four(e), &dec, if last { dec.count - 1 } else { 0 });
    }
}

/// The counters on each creature of player 1 with one.
fn counters(g: &mut Game<n4::Store>) -> Vec<u32> {
    let r = g.g.regions();
    let bf = gx_state::zone::battlefield(4);
    (r.slots.iter())
        .filter(|s| s.zone == bf && s.controller() == 0)
        .map(|s| gx_view::sba_cand::counter::counters_total(r.counter_spill, s))
        .filter(|&n| n != 0)
        .collect()
}

#[test]
fn an_older_save_at_read_ahead_goes_on() {
    older_saves_go_on(SAGA, false);
}

/// `n` creatures with riot are copied and an effect makes three times as many. The older engine asks
/// for `n` tokens only. Its saves go on with a question for each token where all of them fit in the
/// frame, and else (32 already asked, or 129 in all) as they did there, where the others get neither
/// counter nor haste: they never stop.
#[test]
fn an_older_save_of_very_many_tokens_never_stops() {
    let thrice = "card p1 battlefield \"Card T\"\ncard p1 hand \"Card C\"";
    for (n, asked) in [(31usize, 31 * 3), (32, 32), (43, 43)] {
        let text = (packed_tests::board(n).replace("card p1 hand \"Card C\"", thrice))
            .replace(
                "\n[setup]",
                "def \"Card T\" oracle 486bb9a5-73f1-4cec-b097-fb07ac80b72e\n\n[setup]",
            )
            .replace("p1 choose 0\np4 concede\n", "");
        let Some(mut old) = at_question(&text, before()) else {
            return;
        };
        // Its first `n` questions, on the tokens first meant.
        let mut saves = Vec::new();
        for _ in 0..n {
            saves.push(saved(&mut old));
            let dec = four(&mut old).pending().expect("a step");
            answer(four(&mut old), &dec.expect("a question"), 0);
        }
        let mut e = at_question(&text, Mutation::None).expect("card data");
        for i in [0, n / 2, n - 1] {
            load(&mut e, saves.get(i).expect("a save"));
            line(&mut e, false, &mut |_| {});
            let with = counters(four(&mut e)).len();
            assert_eq!(with, asked, "{n} tokens, save {i}");
        }
    }
}

/// Damage kills a creature of two players; an effect of player 4 exiles each instead and creates a
/// token, and player 4 orders the effects on those tokens (CR 614.6, 616.1).
const SWEEP: &str = "scenario an-older-save-of-tokens-for-two-deaths
cites 614.6
source cr-rule 614.6
seats 4
format commander
def \"Card E\" oracle e1cfd1cb-44a5-429f-a5c1-e6d29bad1c71
def \"Card C\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0
def \"Card S\" oracle 99915b5a-5092-4900-8824-6de2aab1b2c1
def \"Card M\" oracle f15b3b76-d38a-48db-bb44-3296183c8641
def \"Card A\" oracle 188da0ad-8524-4fb2-915e-1876dc9df89f
def \"Card D\" oracle 7246d45b-2185-4cdd-981b-5419b7d52bce

[setup]
card p4 battlefield \"Card E\"
card p4 battlefield \"Card M\"
card p4 battlefield \"Card A\"
card p4 battlefield \"Card D\"
card p2 battlefield \"Card C\"
card p3 battlefield \"Card C\"
card p1 hand \"Card S\" as @spell
mana p1 {1}{R}{R}
turn p1 main1
priority p1

[actions]
p1 cast @spell
p1 pass
p2 pass
p3 pass
p4 pass
";

/// Player 3 leaves.
fn concede(e: &mut CoreEngine) {
    let text = format!("{SWEEP}p3 concede\n");
    let sc = dsl::parse(&text).expect("the scenario parses");
    match sc.steps.last().map(|s| &s.item) {
        Some(dsl::Step::Act(a)) => drop(e.apply(a).expect("player 3 leaves")),
        _ => panic!("the last step is an action"),
    }
}

/// An older engine did not name, in the row of a token made in place of an exile, the object that is
/// exiled (`gx-core::replace::rider`). Its save at each question about such tokens loads, and goes on
/// to the same ends as in the older engine: with every player there, and when player 3 leaves at
/// that question.
#[test]
fn an_older_save_at_tokens_made_for_two_exiles_goes_on_as_it_did() {
    let older = Mutation::by_name("TokenForAMoveThatIsGone").expect("the older rows");
    let Some(mut old) = at_question(SWEEP, older) else {
        return;
    };
    let mut saves = Vec::new();
    walk(&mut old, &mut BTreeSet::new(), &mut |e| {
        saves.push(saved(e))
    });
    assert!(saves.len() > 1, "more than one question");
    let mut e = at_question(SWEEP, Mutation::None).expect("card data");
    let own = saved(&mut e);
    let ends = |engine: &mut CoreEngine, save: &[u8], leaves: bool| {
        load(engine, save);
        if leaves {
            concede(engine);
        }
        let mut ends = BTreeSet::new();
        walk(engine, &mut ends, &mut |_| {});
        ends
    };
    for (i, b) in saves.iter().enumerate() {
        for leaves in [false, true] {
            let before = ends(&mut old, b, leaves);
            assert!(!before.is_empty());
            assert_eq!(
                ends(&mut e, b, leaves),
                before,
                "save {i}, player 3 leaves: {leaves}"
            );
        }
    }
    // The first question is one where the older rows matter: a save of this engine makes one token less.
    let first = saves.first().expect("a save");
    assert_eq!(ends(&mut e, &own, false), ends(&mut e, first, false));
    assert_ne!(ends(&mut e, &own, true), ends(&mut e, first, true));
}

/// Two tokens are made at once, copies of a creature with amplify except that each has one more
/// creature type, which the one card in hand shares.
const TWO_WITH_A_NEW_TYPE: &str = "scenario an-older-save-at-amplify-of-a-new-type
cites 702.38a
source cr-rule 702.38a
seats 4
format commander
def \"Card K\" oracle 696bff10-4e46-48a7-b2af-13387b9d9da0
def \"Card S\" oracle 0b786547-67ed-49fa-9981-35c4c2175f62
def \"Card H\" oracle fc8ee6e1-a2e1-4033-a164-7968fc79dd27
def \"Card D\" oracle 7246d45b-2185-4cdd-981b-5419b7d52bce

[setup]
card p1 battlefield \"Card K\" as @source
card p1 battlefield \"Card D\"
card p1 hand \"Card H\"
card p1 hand \"Card S\" as @spell
mana p1 {W}{W}{W}{W}{U}{U}{U}{U}{R}{R}{R}{R}
turn p1 main1
priority p1

[actions]
p1 cast @spell mode 0 target @source
p1 pass
p2 pass
p3 pass
p4 pass
";

/// Makes the waiting batch of `g` what an older engine wrote: its `PatchAdd` rows do not say
/// their patch (`b` 0). How many rows that changed.
fn forget_patches(g: &mut Game<n4::Store>) -> usize {
    let mut changed = 0;
    for at in 0..g.g.frames.len() - 16 {
        let bytes: [u8; 16] = g.g.frames[at..at + 16].try_into().expect("16 bytes");
        let ev = Event::from_bytes(&bytes);
        // The row of patch 1, the first the game makes, with its short form.
        if ev.event_kind() == Some(EventKind::PatchAdd) && ev.c() == 1 && ev.b != 0 {
            g.g.frames[at..at + 16].copy_from_slice(&ev.with_b(0).to_bytes());
            changed += 1;
        }
    }
    changed
}

/// An older engine's `PatchAdd` row did not say its patch. Its save at the first of two amplify
/// questions loads and asks both, since each token has the type the exception gives it (CR 702.38a,
/// 707.9b, 614.12): every answer leads where it leads in a game this engine played.
#[test]
fn an_older_save_at_amplify_of_a_type_from_an_exception_asks_for_each_token() {
    let Some(mut e) = at_question(TWO_WITH_A_NEW_TYPE, Mutation::None) else {
        return;
    };
    let own = saved(&mut e);
    let mut fresh = BTreeSet::new();
    walk(&mut e, &mut fresh, &mut |_| {});
    load(&mut e, &own);
    assert_eq!(
        forget_patches(four(&mut e)),
        1,
        "both tokens have one patch"
    );
    let older = saved(&mut e);
    assert_ne!(older, own);
    load(&mut e, &older);
    let mut ends = BTreeSet::new();
    walk(&mut e, &mut ends, &mut |_| {});
    assert_eq!(ends, fresh);
    // The first option of each question reveals the card: both tokens get their counter.
    load(&mut e, &older);
    line(&mut e, false, &mut |_| {});
    assert_eq!(counters(four(&mut e)), [1, 1]);
}

/// The row of a token made for prevented damage says whose damage it is for only until the batch is written
/// (`gx-core::replace::rider`), also when no other effect touches the tokens: each token's values name its card.
#[test]
fn tokens_made_for_prevented_damage_name_their_card_in_the_store() {
    let text = "scenario tokens-for-prevented-damage
cites 615.5
source cr-rule 615.5
seats 4
format commander
def \"Card Hot\" oracle be16e9d8-aa73-448b-919c-7d02e2e15911
def \"Card Spark\" oracle a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d

[setup]
card p1 battlefield \"Card Hot\"
card p1 hand \"Card Spark\" as @s
mana p1 {R}
turn p1 main1
priority p1

[actions]
p1 cast @s target p2
p1 pass
p2 pass
p3 pass
p4 pass
";
    let Some(mut e) = at_question(text, Mutation::None) else {
        return;
    };
    let bf = gx_state::zone::battlefield(4);
    let named: Vec<_> = (four(&mut e).g.regions().slots.iter())
        .filter(|s| s.zone == bf && s.status & gx_state::zone::status::TOKEN != 0)
        .map(|s| s.base & 0xFFFF == u32::from(s.card))
        .collect();
    assert_eq!(named, [true, true]);
}
