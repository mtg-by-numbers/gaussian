# Template devotion-cost (CR 700.5, 700.5a, 601.2f, 118.7a).
# A real spell costs {1} less to cast for each mana symbol of one colour among the mana costs of
# the permanents its caster controls. A symbol of another colour and a permanent another player
# controls count for nothing; a hybrid symbol with that colour counts once; and the reduction
# takes generic mana only, never a coloured symbol of the spell's own cost. The spell's caster
# holds exactly the mana of the reduced cost, or one unit less: it can be cast, or it cannot.
# With the exact mana it is then cast, and the pool is empty: what is listed is what is paid.
# The expected fact is worked out from the printed costs alone, never from the compiled cards.
# Wrong engines: DevotionReductionIgnored (nothing is taken off), DevotionReadsAnyController
# (every player's permanents count), DevotionReductionAnyColour (every colour's symbols count).
scenario {{name}}
cites 700.5 601.2f
source cr-rule 700.5
seats 4
format duel
tag cast cost devotion template
def "Subject" oracle {{id}}
{{defs}}

[setup]
{{setup}}
{{libs}}
turn p{{c}} main1
priority p{{c}}

[expect]
{{fact}}
