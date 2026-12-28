//! Undo, fork, save and load between an attacker's leaving and the resolution of the ability that asks
//! what was blocking it (CR 608.2h; `lki_spill_kind::BLOCKED_BY`), and many blockers.

use super::*;

#[test]
fn the_blockers_of_an_attacker_that_left_are_undone_saved_and_loaded() {
    for name in [
        "608/a-real-trigger-damages-what-blocked-its-source-as-it-left",
        "608/a-real-ability-still-hits-a-blocker-of-its-source-that-left",
        "608/a-real-creature-that-dies-with-a-blocker-destroys-the-other-one",
        "608/a-real-creature-that-is-sacrificed-destroys-what-was-blocking-it-then",
        "608/a-real-creature-that-dies-in-a-second-combat-destroys-only-its-blocker-then",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// `n` creatures block an attacker whose trigger destroys them as it dies.
fn blocked_by(n: usize) -> String {
    let each = |f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
    let walls = each(&|i| format!("card p2 battlefield \"Low Wall\" as @w{i}\n"));
    let blocks = each(&|i| format!("p2 block @w{i} @holy\n"));
    let gone = each(&|i| format!("zone @w{i} graveyard\n"));
    let passes = "p1 pass\np2 pass\np3 pass\np4 pass\n";
    format!(
        "scenario many-blockers-of-an-attacker-that-left
cites 608.2h
source cr-rule 608.2h
seats 4
format commander
def \"Stand-in Votary\" oracle a2404d88-0621-49ae-9908-052c23a96ac6
def \"Low Wall\" oracle 08e6c786-d553-4c23-9137-cfad84146739

[setup]
card p1 battlefield \"Stand-in Votary\" as @holy
{walls}turn p1 begin-combat number 3
priority p1

[actions]
{passes}p1 attack @holy p2
{passes}{blocks}p1 op DESTROY @holy
{passes}
[expect]
{gone}"
    )
}

/// As many are kept as there are: 6 and 7 are either side of two entries of the pool, and with a
/// free pool there is no other limit.
#[test]
fn every_blocker_is_kept_however_many() {
    for n in [1, 3, 4, 6, 7, 20] {
        each_action_of(&blocked_by(n));
    }
}

/// A creature that can block any number blocks `n` attackers and dies: its trigger destroys them.
fn blocks(n: usize) -> String {
    let each = |f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
    let hounds = each(&|i| format!("card p1 battlefield \"Field Hound\" as @h{i}\n"));
    let attacks = each(&|i| format!("p1 attack @h{i} p2\n"));
    let pairs = each(&|i| format!("p2 block @holy @h{i}\n"));
    let gone = each(&|i| format!("zone @h{i} graveyard\n"));
    let passes = "p1 pass\np2 pass\np3 pass\np4 pass\n";
    format!(
        "scenario many-attackers-of-a-blocker-that-left
cites 608.2h
source cr-rule 608.2h
seats 4
format commander
def \"Stand-in Votary\" oracle a2404d88-0621-49ae-9908-052c23a96ac6
def \"Broad Guard\" oracle 285cf707-df0c-4eb9-8f60-5d052ee8eb8c
def \"Field Hound\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p2 battlefield \"Stand-in Votary\" as @holy
card p2 battlefield \"Broad Guard\" as @guard attached @holy
{hounds}turn p1 begin-combat number 3
priority p1

[actions]
{passes}{attacks}{passes}{pairs}p1 op DESTROY @holy
{passes}
[expect]
{gone}"
    )
}

/// What a blocker blocked is kept up to six: with a seventh its ability stops by name, and never
/// destroys the six alone.
#[test]
fn a_blocker_of_more_than_are_kept_stops_its_ability() {
    each_action_of(&blocks(6));
    let sc = dsl::parse(&blocks(7)).expect("the scenario parses");
    let Some((mut e, acts, ..)) = game(&sc) else {
        return;
    };
    let (last, first) = acts.split_last().expect("actions");
    for a in first {
        e.apply(a).expect("an action");
    }
    let stop = format!("{:?}", e.apply(last));
    assert!(stop.contains("Pool"), "{stop}");
}

/// What blocked an attacker is written only in a game with a card whose ability asks: the same
/// attacker leaves, with an ability on the stack, in two games that differ in the cards named.
#[test]
fn a_game_with_no_ability_that_asks_keeps_no_blockers() {
    let asks = "def \"Stand-in Votary\" oracle a2404d88-0621-49ae-9908-052c23a96ac6\n";
    for (more, want) in [(asks, 2), ("", 0)] {
        let sc = dsl::parse(&format!(
            "scenario an-attacker-that-leaves-with-an-ability-waiting
cites 608.2h
source cr-rule 608.2h
seats 4
format commander
def \"Red Peak\" oracle a3fb7228-e76b-4e96-a40e-20b5fed75685
def \"Low Wall\" oracle 08e6c786-d553-4c23-9137-cfad84146739
def \"Ember Pup\" oracle 123bfa86-4265-448f-97cd-2c0614212862
{more}
[setup]
card p1 battlefield \"Ember Pup\" as @pup
card p1 battlefield \"Red Peak\" as @m
card p2 battlefield \"Low Wall\" as @a
card p2 battlefield \"Low Wall\" as @b
card p2 battlefield \"Low Wall\" as @c
card p2 battlefield \"Low Wall\" as @d
turn p1 begin-combat number 3
priority p1

[actions]
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @pup p2
p1 pass
p2 pass
p3 pass
p4 pass
p2 block @a @pup
p2 block @b @pup
p2 block @c @pup
p2 block @d @pup
p1 activate @m
p1 activate @pup ability 0
p1 op DESTROY @pup
"
        ))
        .expect("the scenario parses");
        let Some((mut e, acts, ..)) = game(&sc) else {
            return;
        };
        for a in &acts {
            e.apply(a).expect("an action");
        }
        let kind = gx_state::facts::lki_spill_kind::BLOCKED_BY;
        let r = four(&mut e).g.regions();
        let held = r.lki_spill.iter().filter(|x| x.kind == kind).count();
        assert_eq!(held, want, "entries of three blockers each");
    }
}
