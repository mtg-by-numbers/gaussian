# Template sacrifice-cost (CR 118.8, 601.2b).
# An instant or sorcery whose printed additional cost is to sacrifice one permanent of a type
# is cast from hand with exactly its mana, or, with a permission to cast from hand for free,
# for no mana. It is offered only when the caster controls a permanent of that type; a
# permanent of another type does not do. The expected fact is worked out from the printed
# cost, never from the compiled card. The free forms are the point: the past bug was in the
# cast origins other than hand.
# Wrong engines: OriginAdditionalCostUnchecked, AdditionalCostUnchecked.
scenario {{name}}
cites 118.8 601.2b
source cr-rule 601.2b
seats 4
format duel
tag cast cost template
{{defs}}

[setup]
card p{{s}} battlefield "Plain Creature" as @oc
card p{{s}} battlefield "Plain Artifact" as @oa
card p{{s}} battlefield "Plain Land" as @ol
card p{{c}} hand "Subject" as @a
{{setup}}
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
turn p{{c}} main1
priority p{{c}}

[expect]
{{fact}}
