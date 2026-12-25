//! A permanent's own choice as it enters, asked in the order of the effects on its entering
//! (`gx-core::act::entering::own`, `gx-core::control::replace`; CR 614.12a, 616.1e, 616.1f): undo, a
//! fork and a save at each question, a player who leaves in the middle, a game saved before the choice was
//! part of the order, and a frame with no option left.

use super::mutant::own_entry_choice::M;
use super::undo_tests::{four, held};
use super::*;
use gx_blob::StoreCodec as _;
use gx_state::event::{open_mark, rollback};
use gx_state::store::d07_replacement::ReplaceFrame;

/// A land that asks for a reveal, "lands you control enter untapped" and "permanents enter tapped".
const LAND: &str = "scenario own-choice-in-the-middle
cites 616.1f
source cr-rule 616.1f
seats 4
format commander
def \"Stand-in Land\" oracle 458d2b12-f578-4392-98d3-c3bc83f316c4
def \"Stand-in Scout\" oracle e8d20361-d9b7-4f9c-8ec5-3ac7c460dcb2
def \"Stand-in Still\" oracle 2c24b7c3-7c90-4109-a4aa-d9cae6febf34
def \"Blue Shore\" oracle b2c6aa39-2d2a-459c-a555-fb48ba993373

[setup]
card p1 battlefield \"Stand-in Scout\" as @scout
card p2 battlefield \"Stand-in Still\" as @still
card p1 hand \"Stand-in Land\" as @land
card p1 hand \"Blue Shore\" as @shore
turn p1 main1
priority p1

[actions]
p1 play @land
";

/// A creature with riot and "creatures your opponents control enter tapped".
const RIOT: &str = "scenario own-riot-in-the-middle
cites 614.12a
source cr-rule 614.12a
seats 4
format commander
def \"Stand-in Rioter\" oracle 181a7b5a-3794-46ae-b6ff-48849ee1470f
def \"Stand-in Edict\" oracle 5d998c09-7d89-4265-ada4-6d80cbf56dae

[setup]
card p1 hand \"Stand-in Rioter\" as @rioter
card p2 battlefield \"Stand-in Edict\" as @edict
mana p1 {9}{R}{R}{R}{G}{G}{G}
turn p1 main1
priority p1

[actions]
p1 cast @rioter
p1 pass
p2 pass
p3 pass
p4 pass
";

/// A land that enters tapped and asks for a colour, "other permanents enter untapped" and
/// "permanents enter tapped".
const COLOUR: &str = "scenario own-colour-in-the-middle
cites 616.1f
source cr-rule 616.1f
seats 4
format commander
def \"Stand-in Land\" oracle d23c3613-bc5e-4fc5-939c-62a090c53a79
def \"Stand-in Scout\" oracle fd19a009-d1ab-4148-a829-3d4c3af1b0b2
def \"Stand-in Still\" oracle 2c24b7c3-7c90-4109-a4aa-d9cae6febf34

[setup]
card p1 battlefield \"Stand-in Scout\" as @scout
card p2 battlefield \"Stand-in Still\" as @still
card p1 hand \"Stand-in Land\" as @land
turn p1 main1
priority p1

[actions]
p1 play @land
";

/// A token copy that enters tapped by its own words, beside the same two effects.
const TOKEN: &str = "scenario own-token-in-the-middle
cites 616.1f
source cr-rule 616.1f
seats 4
format commander
def \"Stand-in Ghoul\" oracle 2acc1657-d716-41d7-aedf-9b080a58ec83
def \"Stand-in Scout\" oracle fd19a009-d1ab-4148-a829-3d4c3af1b0b2
def \"Stand-in Still\" oracle 2c24b7c3-7c90-4109-a4aa-d9cae6febf34
def \"Stand-in Copier\" oracle 9e2adca5-f39c-4a09-bcce-8238ebac2c4a

[setup]
card p1 battlefield \"Stand-in Ghoul\" as @ghoul
card p1 battlefield \"Stand-in Scout\" as @scout
card p2 battlefield \"Stand-in Still\" as @still
card p1 hand \"Stand-in Copier\" as @copier
mana p1 {1}{U}{U}
turn p1 main1
priority p1

[actions]
p1 cast @copier target @ghoul
p1 pass
p2 pass
p3 pass
p4 pass
";

/// A land that enters tapped as a copy of a land that asks for a reveal, beside "lands you control enter
/// untapped" and "permanents enter tapped".
const COPIED: &str = "scenario copied-choice-in-the-middle
cites 616.1c
source cr-rule 616.1c
seats 4
format commander
def \"Stand-in Land\" oracle 458d2b12-f578-4392-98d3-c3bc83f316c4
def \"Stand-in Scout\" oracle e8d20361-d9b7-4f9c-8ec5-3ac7c460dcb2
def \"Stand-in Still\" oracle 2c24b7c3-7c90-4109-a4aa-d9cae6febf34
def \"Stand-in Mirror\" oracle 4001b868-ada1-43f4-92e2-27ab0e80c913
def \"Blue Shore\" oracle b2c6aa39-2d2a-459c-a555-fb48ba993373

[setup]
card p1 battlefield \"Stand-in Scout\" as @scout
card p2 battlefield \"Stand-in Still\" as @still
card p2 battlefield \"Stand-in Land\" as @town
card p1 hand \"Stand-in Mirror\" as @land
card p1 hand \"Blue Shore\" as @shore
turn p1 main1
priority p1

[actions]
p1 play @land
p1 choose @town
";

/// The token's own words in the order: the option after every other effect (`replace::OWN_ENTRY`).
const OWN: &str = "p1 choose 320";

/// The handles an answer may name, for the parser alone.
const HANDLES: &str = "card p1 hand \"Filler Card\" as @land
card p1 hand \"Filler Card\" as @scout
card p1 hand \"Filler Card\" as @still
card p1 hand \"Filler Card\" as @rioter
card p1 hand \"Filler Card\" as @edict
";

fn act(e: &mut CoreEngine, line: &str) -> Result<(), String> {
    let text = format!(
        "scenario x\ncites 616.1f\nsource cr-rule 616.1f\nseats 4\nformat commander\n\n\
         [setup]\n{HANDLES}turn p1 main1\npriority p1\n\n[actions]\n{line}\n"
    );
    let sc = dsl::parse(&text).expect("the line parses");
    for s in &sc.steps {
        if let dsl::Step::Act(a) = &s.item {
            e.apply(a).map_err(|r| format!("{r:?}"))?;
        }
    }
    Ok(())
}

/// `game` set up and its actions done; `None` with no card data in this checkout.
fn start(game: &str) -> Option<CoreEngine> {
    start_with(game, CoreEngine::new())
}

/// The game as the engine played it before the choice was part of the order, its save loaded into
/// the engine of now.
fn start_before(game: &str, before: M) -> Option<CoreEngine> {
    let before = Mutation::OwnEntryChoice(before);
    let mut e = start_with(game, CoreEngine::mutant(before))?;
    e.mutation = Mutation::None;
    save_and_load(&mut e);
    Some(e)
}

fn start_with(game: &str, mut e: CoreEngine) -> Option<CoreEngine> {
    let sc = dsl::parse(game).expect("the scenario parses");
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

fn status(e: &mut CoreEngine, handle: &str) -> (u8, u8, bool) {
    let g = four(e);
    let card = g.handles[handle].card;
    let s =
        g.g.slots
            .iter()
            .find(|s| s.card == card && s.zone != gx_state::zone::NONE)
            .expect("the card");
    let tapped = s.status & gx_state::zone::status::TAPPED != 0;
    (s.zone, gx_state::zone::battlefield(4), tapped)
}

/// Whether `handle` is on the battlefield, tapped as `tapped` says.
fn entered(e: &mut CoreEngine, handle: &str, tapped: bool) {
    let (zone, bf, t) = status(e, handle);
    assert_eq!((zone, t), (bf, tapped), "{handle}");
}

/// The store written out and read back into an empty one, its views rebuilt.
fn save_and_load(e: &mut CoreEngine) {
    let g = four(e);
    let mut b = vec![0u8; n4::Store::MAX_BYTES];
    let n = g.g.encode(&mut b).expect("the save");
    let mut into = Box::new(n4::Store::EMPTY);
    into.decode(&b[..n]).expect("the load");
    assert!(*into == *g.g, "the loaded store");
    (g.g, g.d) = (into, Box::new(n4::Derived::ZERO));
}

/// Undoes, forks and saves the game at each of `lines`, then takes the answer.
fn walk(e: &mut CoreEngine, lines: &[&str]) {
    for a in lines {
        let g = four(e);
        let before = held(&mut g.g);
        let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
        act(e, a).expect("the answer to take back");
        let g = four(e);
        assert!(held(&mut g.g) != before, "{a} changed the game");
        rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
            .expect("rollback");
        assert!(held(&mut g.g) == before, "{a}: the store after the undo");
        let (store, derived) = (g.g.clone(), g.d.clone());
        act(e, a).expect("the fork's answer");
        let g = four(e);
        let fork = held(&mut g.g);
        (g.g, g.d) = (store, derived);
        save_and_load(e);
        act(e, a).expect("the answer after the load");
        assert!(held(&mut four(e).g) == fork, "{a}: the end of the fork");
    }
}

/// CR 616.1e, 616.1f, 614.5: each order of the land's own reveal and the two other effects.
#[test]
fn each_question_is_undone_forked_and_saved() {
    for (lines, tapped) in [
        (
            &["p1 choose @land", "p1 choose 1", "p1 choose @still"][..],
            false,
        ),
        (
            &["p1 choose @land", "p1 choose 1", "p1 choose @scout"],
            true,
        ),
        (
            &["p1 choose @scout", "p1 choose @land", "p1 choose 1"],
            true,
        ),
        (
            &["p1 choose @still", "p1 choose @land", "p1 choose 0"],
            false,
        ),
        (
            &["p1 choose @still", "p1 choose @scout", "p1 choose 1"],
            true,
        ),
    ] {
        let Some(mut e) = start(LAND) else { return };
        walk(&mut e, lines);
        entered(&mut e, "land", tapped);
    }
    for (lines, plus) in [
        (&["p1 choose @rioter", "p1 choose 0"][..], 1),
        (&["p1 choose @edict", "p1 choose 1"], 0),
    ] {
        let Some(mut e) = start(RIOT) else { return };
        walk(&mut e, lines);
        entered(&mut e, "rioter", true);
        let g = four(&mut e);
        let slot = g.handles["rioter"].card;
        let at = g.g.slots.iter().position(|s| s.card == slot && s.zone != 0);
        let n = at.map_or(0, |i| plus_ones(&g.g, i));
        assert_eq!(n, plus, "{lines:?}");
    }
}

fn plus_ones(g: &n4::Store, slot: usize) -> u32 {
    gx_view::sba_cand::counters_in(
        &g.counter_spill,
        &g.slots[slot],
        gx_view::sba_cand::counter::PLUS_ONE,
    )
}

/// CR 800.4a: a player who leaves while the choice is open takes no part of it along; the one who
/// makes it leaves with the land.
#[test]
fn a_player_leaves_while_the_choice_is_open() {
    let Some(mut e) = start(LAND) else { return };
    act(&mut e, "p1 choose @scout").expect("the first effect");
    act(&mut e, "p1 choose @land").expect("the land's own");
    act(&mut e, "p3 concede").expect("a bystander leaves");
    act(&mut e, "p1 choose 1").expect("the reveal is asked again");
    entered(&mut e, "land", true);

    // The controller of the last effect leaves: nothing is left to tap or untap it after the reveal.
    let Some(mut e) = start(LAND) else { return };
    act(&mut e, "p1 choose @land").expect("the land's own");
    act(&mut e, "p2 concede").expect("the other effect leaves");
    act(&mut e, "p1 choose 1").expect("the reveal is asked again");
    entered(&mut e, "land", false);

    let Some(mut e) = start(LAND) else { return };
    act(&mut e, "p1 choose @land").expect("the land's own");
    act(&mut e, "p1 concede").expect("its player leaves");
    assert_ne!(
        four(&mut e).g.regions().control.depth,
        0,
        "the game goes on"
    );
}

/// A game saved before the choice was part of the order goes on as it did: the choice is asked where
/// it was, and the order has no new option.
#[test]
fn a_save_from_before_goes_on_as_it_did() {
    let Some(mut e) = start_before(LAND, M::OwnEntryChoiceAlwaysLast) else {
        return;
    };
    assert!(act(&mut e, "p1 choose @land").is_err(), "no new option");
    act(&mut e, "p1 choose @scout").expect("the order");
    act(&mut e, "p1 choose 1").expect("the reveal, last");
    entered(&mut e, "land", true);

    let Some(mut e) = start_before(RIOT, M::OwnEntryChoiceAlwaysLast) else {
        return;
    };
    act(&mut e, "p1 choose 1").expect("riot, first");
    entered(&mut e, "rioter", true);

    // Before, the colour came after the order, and the token was tapped before it.
    let Some(mut e) = start_before(COLOUR, M::OwnEntryChoiceAlwaysLast) else {
        return;
    };
    act(&mut e, "p1 choose @still").expect("the order");
    act(&mut e, "p1 choose @land").expect("the land's own");
    act(&mut e, "p1 choose G").expect("the colour");
    entered(&mut e, "land", false);

    let Some(mut e) = start_before(TOKEN, M::TokenEntryGoesFirst) else {
        return;
    };
    assert!(act(&mut e, OWN).is_err(), "no new option");
    act(&mut e, "p1 choose @still").expect("the order");
    assert!(!token_tapped(&mut e), "untapped last");
}

/// CR 616.1e, 616.1f, 614.12a: a colour, and what a token does itself, in every order.
#[test]
fn a_colour_and_a_tokens_own_words_are_undone_forked_and_saved() {
    let scout = "p1 choose @scout";
    let still = "p1 choose @still";
    for (lines, tapped) in [
        (&["p1 choose @land", "p1 choose G", still][..], false),
        (&["p1 choose @land", "p1 choose G", scout], true),
        (&[still, "p1 choose @land", "p1 choose G"], false),
        (&[scout, "p1 choose @land", "p1 choose G"], true),
    ] {
        let Some(mut e) = start(COLOUR) else { return };
        walk(&mut e, lines);
        entered(&mut e, "land", tapped);
    }
    for (lines, tapped) in [
        (&[OWN, still][..], false),
        (&[OWN, scout], true),
        (&[still, OWN], false),
        (&[scout, OWN], true),
    ] {
        let Some(mut e) = start(TOKEN) else { return };
        walk(&mut e, lines);
        assert_eq!(token_tapped(&mut e), tapped, "{lines:?}");
    }
}

/// CR 616.1c, 616.1e, 616.1f, 707.5: what a copied land asks as the copy enters is in the order of the other
/// effects, at each of them the game is undone, forked and saved, and a player may leave.
#[test]
fn a_copied_lands_reveal_is_undone_forked_and_saved() {
    let (scout, still, own) = ("p1 choose @scout", "p1 choose @still", "p1 choose @land");
    for (lines, tapped) in [
        (&[own, "p1 choose 1", still][..], false),
        (&[own, "p1 choose 1", scout], true),
        (&[scout, own, "p1 choose 1"], true),
        (&[still, own, "p1 choose 0"], false),
        (&[still, scout, "p1 choose 1"], true),
    ] {
        let Some(mut e) = start(COPIED) else { return };
        walk(&mut e, lines);
        entered(&mut e, "land", tapped);
    }
    let Some(mut e) = start(COPIED) else { return };
    act(&mut e, scout).expect("the first effect");
    act(&mut e, own).expect("the copied land's own");
    act(&mut e, "p3 concede").expect("a bystander leaves");
    act(&mut e, "p1 choose 1").expect("the reveal is asked again");
    entered(&mut e, "land", true);

    // A game saved before the copied card's own words were part of the order goes on as it did.
    let Some(mut e) = start_before(COPIED, M::CopiedEntryGoesFirst) else {
        return;
    };
    assert!(act(&mut e, own).is_err(), "no new option");
    act(&mut e, still).expect("the order");
    entered(&mut e, "land", false);
}

/// Whether the token on the battlefield is tapped.
fn token_tapped(e: &mut CoreEngine) -> bool {
    use gx_state::zone::{battlefield, status};
    let g = four(e);
    let of = |s: &&gx_state::store::d01_store_identity_zones::Slot| {
        s.zone == battlefield(4) && s.status & status::TOKEN != 0
    };
    let token = g.g.slots.iter().find(of).expect("a token");
    token.status & status::TAPPED != 0
}

/// A frame at the order with its options wiped is refused, not a crash.
#[test]
fn an_order_with_no_option_is_refused() {
    let Some(mut e) = start(LAND) else { return };
    let g = four(&mut e);
    let r = g.g.regions();
    let top = usize::from(r.control.top);
    let sets = r.slots.len() / 32;
    let at = top + core::mem::offset_of!(ReplaceFrame, applied) + sets;
    g.g.frames[at..at + sets].fill(0);
    for line in ["p1 choose 0", "p1 choose @scout", "p1 choose 1"] {
        assert!(act(&mut e, line).is_err(), "{line}");
    }
}
