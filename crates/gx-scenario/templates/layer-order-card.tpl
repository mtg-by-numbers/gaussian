# Template layer-order-card (CR 613.1, 613.4, 613.7): two real cards' static effects on one real creature.
# Each card arrives in turn; layers and sublayers apply in order and, within one, by timestamp,
# with each card's changes and numbers read from its printed record.
# Wrong engines: the `layer-order-card` row of `template.rs`.
scenario {{name}}
cites 613.1 613.4b 613.4c 613.7
source cr-rule 613.1
seats 2
format duel
tag layer template oracle
{{defs}}

[setup]
card p1 battlefield "Gen Card S" as @s
{{hand}}
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
turn p1 main1
priority p1

[actions]
{{arrivals}}

[expect]
{{facts}}
