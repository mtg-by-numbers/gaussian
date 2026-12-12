# Template block-matrix (CR 509.1b; keywords 702.9b, 702.13b, 702.28b, 702.31b, 702.36b, 702.118b).
# An attacker whose printed abilities are all keywords, one of them an evasion keyword, is
# declared against a seat that controls eight fixed blockers. Each keyword limits who may
# block; the creature is offered as a blocker exactly when every keyword allows it. The
# expected facts are worked out from the printed record of the attacker and of each blocker
# (the rule is written by hand over those records), never from the compiled card.
# Wrong engine: NoFlying (a flying attacker is blocked by any creature).
scenario {{name}}
cites 509.1b 702.9b 702.13b 702.28b 702.31b 702.36b 702.118b
source cr-rule 509.1b
seats 4
format duel
tag combat template
{{defs}}

[setup]
{{setup}}
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
turn p{{c}} begin-combat

[actions]
{{passes}}
p{{c}} attack @a p{{s}}
{{passes}}

[expect]
decision p{{s}} blockers
{{facts}}
