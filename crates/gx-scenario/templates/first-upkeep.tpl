# Template first-upkeep (CR 503.1, 603.2, 500.1, 113.6b, 903.6).
# A legendary creature's ability works only in the command zone: at the beginning of its
# owner's first upkeep of the game that player mills cards. A case puts the card in the
# command zone as a seat's commander, or on the battlefield, says how many turns that seat
# has begun before the case starts, starts at the end of some seat's turn and plays to the
# owner's next upkeep and then to the one after it. The ability triggers at the first of the
# two only when the card is in the command zone and that upkeep is in the first turn its
# owner begins; it never triggers at the second.
# Wrong engines: FirstUpkeepIsEveryUpkeep (the row tests nothing), FirstUpkeepReadsTheGameTurn
# (the turns all the seats have begun together are read).
scenario {{name}}
cites 503.1 603.2
source cr-rule 503.1
seats 4
format commander
tag trigger upkeep commander template
def "Subject" {{def}}

[setup]
{{setup}}
turn p{{s}} end
priority p{{s}}

[actions]
p{{s}} pass-to p{{c}} upkeep

[expect]
count p{{c}} stack {{fires}}
count p{{c}} graveyard 0

[actions]
{{resolve}}

[expect]
count p{{c}} stack 0
count p{{c}} graveyard {{milled}}

[actions]
p{{c}} pass-to p{{next}} upkeep
p{{next}} pass-to p{{c}} upkeep

[expect]
count p{{c}} stack 0
count p{{c}} graveyard {{milled}}
