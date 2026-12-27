//! Undo, redo, save and load over what follows a prevention of damage that can't be prevented
//! (CR 615.12): the damage and what is done "that many" times are one event.

use super::*;

/// Counters put and removed, and cards milled, for damage that can't be prevented.
const GAME: &str = "scenario saved-around-damage-that-cant-be-prevented
cites 615.12
source cr-rule 615.12
seats 4
format commander
def \"Card A\" oracle 3c7bafe9-80cd-48d0-bcae-e7910c9fb83b
def \"Card B\" oracle 6e32b958-70d3-4f3d-b10e-d6c8cb27dd93
def \"Card C\" oracle 92380c57-0a92-48eb-b562-2be149b5792a
def \"Card D\" oracle c0ce54a1-14a1-45f3-91d0-c57b581afc63

[setup]
card p1 battlefield \"Card A\" as @hero
card p2 battlefield \"Card B\" as @hydra counter +1/+1 6
card p2 battlefield \"Card C\"
card p3 battlefield \"Card D\" as @drake
card p1 library \"Filler Card\" x 9
card p2 library \"Filler Card\" x 9
card p3 library \"Filler Card\" x 9
card p4 library \"Filler Card\" x 9
turn p1 main1
priority p1

[actions]
p3 op DEAL_DAMAGE_UNPREVENTABLE @drake @hero 2
p3 op DEAL_DAMAGE_UNPREVENTABLE @drake @hydra 1
p3 op DEAL_DAMAGE_UNPREVENTABLE @drake p2 3

[expect]
damage @hero 2
counter @hero +1/+1 2
damage @hydra 1
counter @hydra +1/+1 5
life p2 37
count p2 graveyard 6
";

#[test]
fn what_follows_damage_that_cant_be_prevented_is_undone_and_saved() {
    let sc = dsl::parse(GAME).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        return;
    };
    for (i, a) in acts.iter().enumerate() {
        let before = save(&mut e);
        let g = four(&mut e);
        let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
        e.apply(a).unwrap_or_else(|x| panic!("action {i}: {x:?}"));
        let after = save(&mut e);
        assert_ne!(before, after, "action {i} changes the game");
        let g = four(&mut e);
        rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
            .expect("rollback");
        assert_eq!(differences(&before, &save(&mut e)), "", "undo {i}");
        e.apply(a).expect("the same action again");
        assert_eq!(differences(&after, &save(&mut e)), "", "redo {i}");
        load(&mut e, &before);
        e.apply(a).expect("the same action in the loaded game");
        assert_eq!(differences(&after, &save(&mut e)), "", "loaded {i}");
    }
    for w in wants {
        assert!(matches!(e.observe(w), Observed::Holds), "{w:?}");
    }
}
