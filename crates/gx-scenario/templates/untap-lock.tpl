# Template untap-lock (CR 502.3, 611.2a): next-untap lock follows controller when stolen.
# Wrong engine: SkipUntapPinsController.
scenario {{name}}
cites 502.3 611.2a
source cr-rule 502.3
seats 4
format duel
tag untap turn control template
def "Lock" oracle {{id}}
def "Steal" oracle cd0d7141-46d2-4aa3-bc77-6b3b4513803e
def "Plain Cub" oracle {{cub}}

[setup]
card p{{c}} hand "Lock" as @lock
card p{{c}} hand "Steal" as @steal
card p{{s}} battlefield "Plain Cub" as @victim tapped
{{other}}
card p{{c}} battlefield "Plain Cub" as @free tapped
mana p{{c}} {{mana}}
{{libs}}
turn p{{c}} main1
priority p{{c}}

[actions]
p{{c}} cast @lock {{targets}}
{{passes}}
p{{c}} cast @steal target @victim
{{passes}}

[expect]
tapped @victim
controller @victim p{{c}}

[actions]
p{{c}} pass-to p{{s}} upkeep

[expect]
tapped @victim

[actions]
p{{s}} pass-to p{{c}} upkeep

[expect]
tapped @victim
untapped @free
