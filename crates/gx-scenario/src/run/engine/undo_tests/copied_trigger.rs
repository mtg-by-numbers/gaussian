//! Undo, fork, save and load while a trigger that a copy effect gave is put on the stack with the mark
//! that no choice was made for it, and resolves after its source left (CR 607.5a, 603.3, 113.7a).

use super::undone_and_forked;

const GAME: &str = r#"scenario a-copied-trigger-undone
cites 607.5a
source cr-rule 607.5a
seats 4
format commander
tag copy choice triggers
def "Card A" enchantment cost {0} enters-choose-type
def "Card B" enchantment triggered end "COUNT r0, #0; GAIN_LIFE ctx.controller, r0; RET" filter "creature chosen-type" activated {0} "COUNT r0, #0; GAIN_LIFE ctx.controller, r0; RET" filter "creature chosen-type"
def "Card C" instant cost {0} target permanent target permanent copy-of 1 eot
def "Card D" creature 1/1 subtype Goblin
def "Card E" instant cost {0} filter "in-stack another" does "FOR_EACH_OBJ r0, #0, #2; COPY_STACK_OBJECT r1, r0, ctx.controller; RET"

[setup]
life p1 40
card p1 hand "Card A" as @a
card p2 battlefield "Card B" as @b
card p1 hand "Card C" as @c
card p1 hand "Card E" as @e
card p2 battlefield "Card D" as @g1
card p2 battlefield "Card D" as @g2
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
turn p1 main1
priority p1

[actions]
p1 cast @a
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose Goblin
p1 cast @c target @a target @b
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass-to p1 main2
p1 pass
p2 pass
p3 pass
p4 pass

p2 op DESTROY @a
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
life p1 40
"#;

/// The passes that put the trigger, the destruction of its source and the passes that resolve it.
#[test]
fn a_trigger_with_no_choice_is_undone_saved_and_loaded() {
    undone_and_forked(GAME, 9);
}
