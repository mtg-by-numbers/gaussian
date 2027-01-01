//! Undo, fork, save and load while more objects leave at once than one list holds, each of them the
//! object of an ability on the stack (CR 608.2h).

use super::{each_action_undone_and_forked, undone_and_forked};

#[test]
fn many_creatures_that_leave_at_once_are_undone_saved_and_loaded() {
    for name in [
        "608/sixty-five-creatures-that-leave-at-once-are-each-known-to-their-ability",
        "608/sixty-five-creatures-that-leave-at-once-are-each-known-to-two-abilities",
        "800/a-player-with-ninety-waiting-triggers-concedes",
        "400/eighty-one-creatures-leave-while-abilities-that-would-destroy-them-wait",
        "800/a-player-leaves-while-abilities-about-eighty-one-of-their-creatures-wait",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 104.3b, 704.5a, 800.4a: a player at no life leaves with 200 creatures while an ability of another player about each
/// of them waits. The last three answers, the one that ends the player's game among them, are taken back.
#[test]
fn a_player_at_no_life_leaves_with_two_hundred_awaited_creatures() {
    let made = |at: &str| {
        let orders: String = (0..99).map(|i| format!("p2 order {i}\n")).collect();
        format!("p1 cast {at} x 100\np1 pass\np2 pass\np3 pass\np4 pass\n{orders}")
    };
    let text = format!(
        "scenario two-hundred-leave
cites 104.3b
source cr-rule 104.3b
seats 4
format commander
def \"Card M\" oracle b2347910-d6c6-4681-8316-7ef27056485c
def \"Card F\" oracle a3c35742-e306-49b6-b042-db4f685c6f86
def \"Card B\" oracle 4457ed35-7c10-48c8-9776-456485fdf070

[setup]
life p1 3
card p1 hand \"Card M\" as @one
card p1 hand \"Card M\" as @two
card p2 battlefield \"Card F\"
card p2 hand \"Card B\" as @bolt
mana p1 {{200}}{{200}}{{W}}{{W}}{{B}}{{B}}{{B}}{{B}}
mana p2 {{R}}
turn p1 main1
priority p1

[actions]
{}{}p1 pass
p2 cast @bolt target p1
p2 pass
p3 pass
p4 pass
p1 pass

[expect]
lost p1
tokens p1 0 creature
count p2 stack 200
decision p2 priority main1
",
        made("@one"),
        made("@two")
    );
    undone_and_forked(&text, 3);
}
