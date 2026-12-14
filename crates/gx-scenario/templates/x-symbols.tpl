# Template x-symbols (CR 107.3a, 601.2b, 601.2f, 601.2h): cast with X = 2 and exact pool.
# Wrong engine: XLeftOut.
scenario {{name}}
cites 107.3a 601.2b 601.2f 601.2h
source cr-rule 107.3a
seats 4
format duel
tag cast cost x template
def "Subject" oracle {{id}}

[setup]
card p{{c}} hand "Subject" as @a
mana p{{c}} {{mana}}
{{libs}}
turn p{{c}} main1
priority p{{c}}

[actions]
p{{c}} cast @a x 2

[expect]
zone @a stack
pool p{{c}} 0
mana-value @a {{mv}}
