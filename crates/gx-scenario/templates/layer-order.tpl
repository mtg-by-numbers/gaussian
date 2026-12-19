# Template layer-order (CR 613.1, 613.4, 613.7): continuous effects on one creature, in an arrival order.
# Layers 4, 5, 6 and sublayers 7b, 7c, 7d apply in that order; within one, by timestamp.
# Wrong engines: the `layer-order` row of `template.rs` (twelve, sublayers, timestamps and layers 4 to 6).
scenario {{name}}
cites 613.1 613.4b 613.4c 613.4d 613.7
source cr-rule 613.1
seats 2
format duel
tag layer template
def "Gen Golem" artifact creature 2/2 colour G keywords vigilance
{{defs}}

[setup]
card p1 battlefield "Gen Golem" as @golem
{{hand}}
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
turn p1 main1
priority p1

[actions]
{{arrivals}}

[expect]
{{facts}}