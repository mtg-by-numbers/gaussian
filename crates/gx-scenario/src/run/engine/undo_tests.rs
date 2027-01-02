//! Undo and fork at the replacement questions of a creation (`gx-core::replace::creation`; CR
//! 614.5, 616.1, 616.1g; 03 "Undo marks"): each answer taken back leaves the same store, and a copy
//! of the game, forked or saved and loaded, answers the rest alike.

use super::*;
use gx_state::event::{open_mark, rollback};

mod added_phases;
mod another_entry;
mod attack_group;
mod attractions;
mod block_chooser;
mod cast_price;
mod cast_targets;
mod chooser_left;
mod chosen_as_they_enter;
mod chosen_list;
mod chosen_name;
mod combat_history;
mod combat_seats;
mod company;
mod connive_count;
mod copied_card;
mod copied_trigger;
mod copies_that_block;
mod copy_abilities;
mod cost_x;
mod counted_values;
mod crafted;
mod crewed_by;
mod damage_body;
mod deeds_heard;
mod departed_ability;
mod departed_attacker;
mod departed_spell;
mod discarded;
mod distinct_set;
mod disturb;
mod divided_word;
mod drawn_one_by_one;
mod early_turn;
mod emblem;
mod end_reveal;
mod ended_links;
mod entered_counters;
mod entering_attacker;
mod entering_conditions;
mod enters_when;
mod enters_with_more;
mod entry_becomes;
mod entry_quality;
mod event_ban;
mod excess;
mod exile_rule;
mod exiled_and_named;
mod first_of_turn;
mod first_tap;
mod full_table;
mod fused_splice;
mod gained_links;
mod game_long;
mod given_ban;
mod given_keyword;
mod given_suspend;
mod giver_cost;
mod granted_limit;
mod hand_price;
mod harmonize;
mod held_while_out;
mod how_it_came;
mod impossible_option;
mod its_turn;
mod kept_counters;
mod later_draws;
mod leaver_questions;
mod left_types;
mod library_ends;
mod library_orders;
mod made_row;
mod mana_from;
mod melded_return;
mod merged;
mod miracle;
mod mode_choice;
mod next_turns_end;
mod one_event;
mod opening_hand;
mod own_flash;
mod paid_beside;
mod pair_targets;
mod permit_haste;
mod permit_row;
mod pick_rule;
mod prevented;
mod probe_purity;
mod process_again;
mod resolved_spell_row;
mod scry_order;
pub(super) mod seat_copy;
mod secret_answers;
mod set_abilities;
mod set_name;
mod shared_numbers;
mod shown_cards;
mod shuffled_pile;
mod spent_only;
mod spliced_copy;
mod split_mill;
mod stickers;
mod suspend_haste;
mod target_chooser;
mod tested_if;
mod token_entry_copy;
mod transformed;
mod unmade_token;
mod unprevented;
mod untap_skip;
mod until;
mod until_cast;
mod while_over;
mod whole_draw;
mod wide_departure;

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

/// A token copy of a creature with riot (CR 702.136a) is made twice, beside an effect that puts a
/// counter on each: each token's choice comes after the doubler and before its counters. The first
/// takes the counter, the second haste: a 2/2 with two counters and one with one.
const EARLY: &str = "scenario a-question-as-a-token-enters
cites 616.1g
source cr-rule 616.1g
seats 4
format commander
def \"Card A\" oracle 1003304f-af01-4235-af82-6ef901bd00bf
def \"Card B\" oracle 84dc94b2-95fb-4d53-aaa2-191cb645639f
def \"Card C\" oracle cf612cbe-7af8-48fd-875e-a669e05cfb49
def \"Card S\" oracle 9e2adca5-f39c-4a09-bcce-8238ebac2c4a

[setup]
card p1 battlefield \"Card A\" as @source
card p1 battlefield \"Card B\" as @double
card p1 battlefield \"Card C\" as @counter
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
p1 choose 0
p1 choose 1

[expect]
decision p1 priority main1
tokens p1 2 creature
power @one 4
power @two 3
";

/// Everything the store holds of the game: objects, their facts, zones and the open frames.
pub(super) fn held(g: &mut n4::Store) -> (Vec<StoreSlot>, Vec<u64>, Vec<u16>, Vec<u8>) {
    let facts = g.facts.to_vec();
    let r = g.regions();
    let used = usize::from(r.control.used);
    (
        r.slots.to_vec(),
        facts,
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

/// The game of `e`, saved.
fn save(e: &mut CoreEngine) -> Vec<u8> {
    let mut b = vec![0; <n4::Store as gx_blob::StoreCodec>::MAX_BYTES];
    let n = gx_blob::StoreCodec::encode(&*four(e).g, &mut b).expect("a save");
    b.truncate(n);
    b
}

/// Goes on with the game saved in `b`.
fn load(e: &mut CoreEngine, b: &[u8]) {
    let mut store = Box::new(n4::Store::EMPTY);
    gx_blob::StoreCodec::decode(&mut *store, b).expect("a load");
    let g = four(e);
    (g.g, g.d) = (store, Box::new(n4::Derived::ZERO));
}

/// Loads a seat's redacted view `b` for read-only observation.
fn load_view(e: &mut CoreEngine, b: &[u8]) {
    let mut store = Box::new(n4::Store::EMPTY);
    gx_blob::StoreCodec::decode_view(&mut *store, b).expect("a view load");
    let g = four(e);
    (g.g, g.d) = (store, Box::new(n4::Derived::ZERO));
}

/// What two saves differ in, a line for each; the stamps of a memo are no part of the game.
fn differences(a: &[u8], b: &[u8]) -> String {
    let mut w = Box::new(gx_blob::diff::Work::<{ <n4::Store as EmitStore>::SLOTS }>::ZERO);
    let mut out = vec![0; 1 << 16];
    let layout = &gx_blob::redact::N4;
    let r = gx_blob::diff::diff(layout, a, b, ["played on", "loaded"], &mut w, &mut out);
    let n = r.expect("two saves of one layout").bytes;
    String::from_utf8_lossy(&out[..n]).into_owned()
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
        // A fork takes the answer first; the game, saved and loaded, then takes the same one.
        let mut blob = vec![0; <n4::Store as gx_blob::StoreCodec>::MAX_BYTES];
        let n = gx_blob::StoreCodec::encode(&*g.g, &mut blob).expect("a save");
        let (mut store, derived) = (Box::new(n4::Store::EMPTY), g.d.clone());
        gx_blob::StoreCodec::decode(&mut *store, &blob[..n]).expect("a load");
        assert!(held(&mut store) == before, "the store after a load");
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

/// CR 701.38: four players vote on two words, two votes each.
const VOTE: &str = "scenario undo-between-two-votes
cites 701.38 701.38a
source cr-rule 701.38
seats 4
format duel
tag vote oracle multiplayer
def \"Grim Council\" oracle ee7d2c2f-e32f-4be6-82ac-ff1e32055376
def \"Plain Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 hand \"Grim Council\" as @grim
card p2 battlefield \"Plain Bear\" as @bear
mana p1 {B}{B}
autopay
card p1 library \"Filler Card\" x 12
card p2 library \"Filler Card\" x 12
card p3 library \"Filler Card\" x 12
card p4 library \"Filler Card\" x 12
turn p1 main1
priority p1

[actions]
p1 cast @grim
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 0
p2 choose 1
p3 choose 1
p4 choose 0

[expect]
decision p1 priority main1
zone @bear battlefield
life p1 20
life p2 16
life p3 16
life p4 16
";

/// Each vote is taken back, forked and given: the votes counted so far are part of the game.
#[test]
fn a_vote_between_two_others_is_undone_and_forked() {
    undone_and_forked(VOTE, 4);
}

/// Plays the scenario file `name` (its folder and stem); each action is taken back, forked, saved,
/// loaded and given again with the same random results, and each fact stands in the game loaded.
fn each_action_undone_and_forked(name: &str) {
    let root = crate::ledger::root().expect("the repository's files");
    let text = std::fs::read_to_string(root.join(format!("scenarios/{name}.scn")));
    each_action_of(&text.expect("the scenario file"));
}

/// [`each_action_undone_and_forked`] for the scenario `text`.
fn each_action_of(text: &str) {
    let sc = dsl::parse(text).expect("the scenario parses");
    let Some((mut e, ..)) = game(&sc) else {
        return;
    };
    for s in &sc.steps {
        let a = match &s.item {
            dsl::Step::Act(a) => a,
            dsl::Step::Expect(x) => {
                let seen = e.observe(x);
                assert!(matches!(seen, Observed::Holds), "{x:?} {seen:?}");
                continue;
            }
            _ => continue,
        };
        let g = four(&mut e);
        if g.g.regions().mb.is_open() {
            // An answer inside an activation: the engine's own mark, open until the costs are paid
            // (CR 602.2b), is the newest. The activation is taken back as a whole at its start.
            e.apply(a).expect("the answer");
            continue;
        }
        let before = held(&mut g.g);
        let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
        let tape = four(&mut e).tape.clone();
        e.apply(a).expect("the action to take back");
        four(&mut e).tape = tape.clone();
        let g = four(&mut e);
        rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
            .expect("rollback");
        assert!(
            held(&mut g.g) == before,
            "the store after the undo of {a:?}"
        );
        let saved = save(&mut e);
        e.apply(a).expect("the fork's action");
        let fork = save(&mut e);
        load(&mut e, &saved);
        four(&mut e).tape = tape;
        e.apply(a).expect("the action");
        let after = save(&mut e);
        let d = differences(&fork, &after);
        assert!(d.is_empty(), "{a:?} played on and loaded differ: {d}");
        load(&mut e, &after);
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

#[test]
fn a_question_asked_early_is_undone_and_forked() {
    undone_and_forked(EARLY, 2);
}

/// The frame of the first such question holds its place, one past the creation, and the doubler
/// that was used on both tokens (CR 614.5).
#[test]
fn a_question_asked_early_saves_its_place() {
    use gx_core::control::{FrameKind, frame_at};
    use gx_state::store::d07_replacement::ReplaceFrame;
    let sc = dsl::parse(EARLY).expect("the scenario parses");
    let Some((mut e, acts, _)) = game(&sc) else {
        return;
    };
    for a in &acts[..acts.len() - 2] {
        e.apply(a).expect("an action");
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
    assert_eq!(word(core::mem::offset_of!(ReplaceFrame, cursor)), 1);
    assert_eq!(
        frame[tail(core::mem::offset_of!(ReplaceFrame, runs))],
        1,
        "the second token"
    );
    assert!(frame[applied..applied + sets].iter().any(|&b| b != 0));
}

/// A game saved by an engine that asked before the creation was settled: the frame holds place 0
/// and no used effect. The answer stands for the token it was asked for, whose entry is not staged
/// again (CR 614.5); the token the doubler adds has its own choice.
#[test]
fn an_older_save_at_an_early_question_goes_on() {
    let sc = dsl::parse(EARLY).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        return;
    };
    let ask = acts.len() - 2;
    e.mutation = Mutation::by_name("EntryBeforeCreation").expect("the older order");
    for a in &acts[..ask] {
        e.apply(a).expect("an action");
    }
    e.mutation = Mutation::None;
    for a in &acts[ask..] {
        e.apply(a).expect("an answer");
    }
    for x in wants {
        assert!(
            matches!(e.observe(x), Observed::Holds),
            "{x:?} {:?}",
            e.observe(x)
        );
    }
}

/// The text after prevented damage asks while the rest of the batch waits in its frame (CR 615.5).
#[test]
fn a_question_after_prevented_damage_is_undone_and_forked() {
    each_action_undone_and_forked("615/two-players-real-instants-make-tokens-one-after-the-other");
    each_action_undone_and_forked(
        "615/a-player-leaves-at-a-question-of-a-real-instants-text-and-the-next-text-follows",
    );
}

/// What is done in place of a destruction and of a loss of the game goes back as well (CR 614.6).
#[test]
fn a_text_in_place_of_an_event_is_undone_and_forked() {
    each_action_undone_and_forked(
        "614/a-real-doctor-has-a-creature-lose-its-counters-instead-of-being-destroyed",
    );
    each_action_undone_and_forked("614/a-real-instant-has-a-player-draw-seven-instead-of-losing");
    each_action_undone_and_forked(
        "616/a-real-land-with-two-of-the-same-aura-and-lethal-damage-has-its-controller-choose",
    );
}

/// The question which kind of counter lists the kinds on an object or a player: the same ones after
/// an undo, a load and in a fork, and the answer does the same (CR 122.1, 608.2d).
#[test]
fn a_question_about_a_counter_kind_is_undone_and_forked() {
    each_action_undone_and_forked("608/a-counter-of-a-kind-its-controller-picks-is-removed");
    each_action_undone_and_forked("122/a-real-second-counter-of-a-picked-kind-goes-on-a-player");
    each_action_undone_and_forked("122/a-real-counter-of-a-picked-kind-moves-to-a-second-creature");
    each_action_undone_and_forked(
        "122/a-real-counter-to-move-is-asked-for-only-while-both-creatures-are-there",
    );
}

/// A chosen permanent that returns to its owner when a third player leaves is taken out of a later
/// sacrifice or tap offer, and every step undoes, forks, and reloads cleanly (CR 701.21a, 118.3, 118.12, 800.4a).
#[test]
fn a_lent_pick_taken_back_on_leave_is_undone_and_forked() {
    for name in [
        "701/a-creature-that-goes-back-to-its-owner-is-not-sacrificed-for-the-player-who-chose-it",
        "701/a-real-offer-of-two-creatures-is-off-when-one-goes-back-to-its-owner",
        "118/a-real-offer-of-two-creatures-that-both-go-back-to-their-owner-is-not-paid",
        "118/a-real-offer-to-tap-a-creature-is-off-when-it-goes-back-to-its-owner",
        "118/a-real-offer-to-tap-a-creature-is-off-when-its-owner-leaves",
        "118/a-lent-pick-stays-off-after-a-payment-rolls-back",
        "118/a-lent-pick-is-off-when-its-lender-leaves-during-a-payment",
        "101/a-set-counted-before-ret-keeps-a-lent-pick-despite-a-later-branch",
        "118/a-player-whose-lent-sacrifice-goes-back-still-loses-life-under-unless",
        "118/a-player-whose-chosen-sacrifice-leaves-with-its-owner-still-loses-life-under-unless",
        "118/a-chooser-who-leaves-after-picking-lent-creatures-does-not-pay-the-offer",
        "118/a-tap-offer-still-triggers-when-another-player-taps-after-a-lent-pick-goes-back",
        "118/a-player-still-choosing-two-for-an-offer-cannot-pay-when-one-goes-back",
        "701/a-player-still-choosing-two-sacrifices-owes-another-when-one-goes-back",
        "701/a-player-done-choosing-two-sacrifices-does-not-choose-again-when-one-goes-back",
        "701/a-set-cleared-and-reused-for-a-sacrifice-keeps-a-lent-pick-for-the-first-step",
        "101/a-lent-creature-returned-to-hand-is-kept-when-its-lender-leaves",
        "101/a-lent-creature-exiled-is-kept-when-its-lender-leaves",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Replays a 4-seat scenario to action `k`, decodes the answering seat's copy strictly, applies
/// action `k`, and diffs the resulting seat copy against the true game after action `k + 1`.
fn play_on_seat_copy_at(
    sc: &dsl::Scenario,
    k: usize,
    mutant: Option<&'static str>,
) -> Result<String, String> {
    let replay = |lim: usize| -> Result<CoreEngine, String> {
        let mut e = CoreEngine::new();
        e.setup(sc).map_err(|x| format!("setup {x:?}"))?;
        let mut n = 0;
        for s in &sc.steps {
            match &s.item {
                dsl::Step::Act(_) if n == lim => return Ok(e),
                dsl::Step::Act(a) => {
                    e.apply(a).map_err(|x| format!("act {n}: {x:?}"))?;
                    n += 1;
                }
                dsl::Step::Tape(t) => e.tape(t).map_err(|x| format!("tape {x:?}"))?,
                _ => {}
            }
        }
        (n == lim)
            .then_some(e)
            .ok_or_else(|| format!("only {n} actions"))
    };
    let act = sc
        .steps
        .iter()
        .filter_map(|s| match &s.item {
            dsl::Step::Act(a) => Some(a),
            _ => None,
        })
        .nth(k)
        .ok_or_else(|| format!("no action #{k}"))?;
    let mut e = replay(k)?;
    let seat = four(&mut e).g.regions().control.answerer;
    let copy_of =
        |eng: &mut CoreEngine| gx_state::mutant::with(mutant, || four(eng).seat_blob(seat));
    let mut store = Box::new(n4::Store::EMPTY);
    gx_blob::StoreCodec::decode(&mut *store, &copy_of(&mut e)?)
        .map_err(|x| format!("decode {x:?}"))?;
    let g = four(&mut e);
    (g.g, g.d) = (store, Box::new(n4::Derived::ZERO));
    e.apply(act).map_err(|x| format!("apply {x:?}"))?;
    let (got, want) = (copy_of(&mut e)?, copy_of(&mut replay(k + 1)?)?);
    Ok(if got == want {
        String::new()
    } else {
        differences(&got, &want)
    })
}

/// CR 616.1, 707.5 (#7953): a seat's copy at a public `Replace` question keeps its rows and
/// payloads (renumbered, not blanked) so the asked seat can decode and play on from it.
#[test]
fn a_seats_copy_at_a_replacement_question_plays_on() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = crate::ledger::root().expect("repo root");
    for (path, k) in [
        (
            "scenarios/707/a-real-land-that-copies-no-card-in-a-graveyard-enters-untapped.scn",
            1,
        ),
        (
            "scenarios/616/a-real-lasting-and-one-time-untap-skip-ask-which-applies.scn",
            10,
        ),
    ] {
        let sc = dsl::parse(&std::fs::read_to_string(root.join(path)).expect("file")).expect("sc");
        assert_eq!(
            play_on_seat_copy_at(&sc, k, None),
            Ok(String::new()),
            "{path} #{k}"
        );
        if gx_state::mutant::LIVE {
            let err = play_on_seat_copy_at(&sc, k, Some("seat-copy-blanks-replace-frame"));
            assert!(
                err.as_ref().is_err_and(|s| s.contains("RedactedResolve")),
                "{path} #{k}: wrong engine should refuse decode, got {err:?}"
            );
        }
    }
}

/// CR 702.190b (#7953): a sneak spell's `object + 1` choice word is renumbered so the entering
/// creature still attacks the planeswalker when playing on from a seat's copy.
#[test]
fn a_sneak_spell_in_a_seats_copy_still_enters_attacking_the_planeswalker() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = crate::ledger::root().expect("repo root");
    let path = "scenarios/702/a-real-sneak-creature-enters-tapped-and-attacking-what-the-returned-one-attacked.scn";
    let text = std::fs::read_to_string(root.join(path))
        .expect("file")
        .replace(
            "card p2 battlefield \"Ash Seer\" as @walker",
            "card p2 hand \"Ash Seer\" as @walker",
        )
        .replace(
            "p1 pass-to p1 begin-combat",
            "p1 op MOVE @walker battlefield\np1 pass-to p1 begin-combat",
        );
    let sc = dsl::parse(&text).expect("sc");
    let k = sc
        .steps
        .iter()
        .filter_map(|s| match &s.item {
            dsl::Step::Act(a) => Some(a),
            _ => None,
        })
        .position(|a| a.verb == dsl::Verb::Choose && a.args == [dsl::Arg::Handle("scout".into())])
        .expect("choose @scout")
        + 4;
    assert_eq!(
        play_on_seat_copy_at(&sc, k, None),
        Ok(String::new()),
        "sneak #{k}"
    );
    if gx_state::mutant::LIVE {
        let w = play_on_seat_copy_at(&sc, k, Some("seat-copy-skips-sneak-choice"));
        assert!(w != Ok(String::new()), "wrong engine should diverge: {w:?}");
    }
}

/// CR 607.2a (#7953): slot 0 at incarnation 16 has link tag `0x0000`, which must be renumbered
/// so the exiled card still returns when playing on from a seat's copy.
#[test]
fn slot_zero_at_incarnation_sixteen_returns_its_exiled_card_from_a_seats_copy() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let root = crate::ledger::root().expect("repo root");
    let path = "scenarios/607/a-real-exiler-back-for-the-eighth-time-returns-no-card-of-its-first-life.scn";
    let sc = dsl::parse(&std::fs::read_to_string(root.join(path)).expect("file")).expect("sc");
    for k in [82, 87] {
        assert_eq!(
            play_on_seat_copy_at(&sc, k, None),
            Ok(String::new()),
            "exiler #{k}"
        );
        if gx_state::mutant::LIVE {
            let w = play_on_seat_copy_at(&sc, k, Some("seat-copy-skips-zero-link-tag"));
            assert!(w != Ok(String::new()), "exiler #{k} wrong engine: {w:?}");
        }
    }
}

/// CR 506.4c, 508.7a: every action of an attacked planeswalker or battle leaving combat and
/// attackers being reselected undoes cleanly and forks identically.
#[test]
fn attacked_permanent_leaving_and_reselect_undoes() {
    each_action_undone_and_forked(
        "506/a-real-reselect-spell-moves-one-attacker-to-a-stolen-planeswalker-and-leaves-the-other-attacking-nothing",
    );
    each_action_undone_and_forked(
        "506/a-real-reselect-spell-moves-one-attacker-to-a-battle-that-lost-and-regained-its-type",
    );
    each_action_undone_and_forked(
        "509/a-real-exactly-one-attacker-still-allows-voluntarily-double-blocking-a-taxed-menace-attacker",
    );
}

/// CR 608.2h, 302.6, 303.4h, 603.7c, 701.21a: every action of reveal-power spells, controlled-since
/// turn-start checks, transformed-attached returns, and delayed sacrifice-if triggers undoes, saves,
/// loads, and forks identically.
#[test]
fn arrival_and_delayed_sacrifice_undo_and_fork() {
    for name in [
        "602/a-real-launcher-artifact-activates-only-after-a-turn-and-destroys-at-end-step",
        "302/a-real-attack-enchantment-destroys-untapped-non-wall-non-sick-non-attackers",
        "303/a-real-transforming-aura-returns-as-a-curse-attached-to-target-opponent",
        "303/a-real-transforming-rogue-returns-as-an-aura-attached-to-target-creature",
        "603/a-real-combat-steal-instant-sacrifices-at-end-step-and-gains-toughness-life",
        "603/a-real-golem-blocker-sacrifices-at-end-of-combat-and-creates-a-wall-token",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 608.2h, 604.3, 707.10: spells linked to a revealed hand card undo, save, load, and fork
/// identically across live CDA changes, pre-leave LKI updates, and copied spells.
#[test]
fn shown_card_live_and_pre_leave_lki_undo_and_fork() {
    for name in [
        "608/a-real-reveal-power-sorcery-reads-live-cda-power-and-lki-when-discarded",
        "608/a-real-reveal-colorless-instant-exiles-if-power-at-most-revealed",
        "608/a-real-reveal-power-sorcery-reads-pre-leave-cda-power-after-discard",
        "608/two-real-reveal-power-spells-linked-to-one-card-both-read-pre-leave-power",
    ] {
        each_action_undone_and_forked(name);
    }
}
