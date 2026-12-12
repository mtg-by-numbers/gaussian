# Template short-pool (CR 601.2h, 118.3, 107.4e).
# A permanent spell is in hand with exactly the mana its printed cost asks for, a hybrid symbol
# paid by its first half: it can be cast. The same pool one unit short cannot. The expected fact
# is worked out from the printed cost alone, never from the compiled card.
# Wrong engine: RealFlexPipsUnread (a hybrid symbol is not read from the pool).
scenario {{name}}
cites 601.2h 118.3 107.4e
source cr-rule 601.2h
seats 4
format duel
tag cast cost template
def "Subject" oracle {{id}}

[setup]
card p{{c}} hand "Subject" as @a
{{mana}}
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
turn p{{c}} main1
priority p{{c}}

[expect]
{{fact}}
