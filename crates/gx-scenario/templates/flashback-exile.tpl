# Template flashback-exile (CR 702.34a): countered flashback spell is exiled, not graveyarded.
# Wrong engine: FlashbackStaysInGraveyard.
scenario {{name}}
cites 702.34a
source cr-rule 702.34a
seats 4
format duel
tag cast keyword flashback template
def "Subject" oracle {{id}}
def "Counter" oracle cc187110-1148-4090-bbb8-e205694a39f5
def "Plain Creature" oracle {{cr}}

[setup]
card p{{c}} graveyard "Subject" as @a
card p{{s}} hand "Counter" as @counter
{{setup}}
mana p{{c}} {{mana}}
mana p{{s}} {{cmana}}
{{libs}}
turn p{{c}} main1
priority p{{c}}

[actions]
p{{c}} cast @a as flashback{{target}}
{{to_s}}
p{{s}} cast @counter target @a
{{passes_s}}

[expect]
zone @a exile
count p{{c}} graveyard 0
zone @counter graveyard
