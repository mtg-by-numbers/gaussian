# Template discard-watch (CR 701.9a, 702.29a, 702.29c, 702.29d, 603.2, 113.6b): a card
# discarded triggers "whenever a player discards a card" once, for the players the ability
# names; a card is cycled only when it is discarded to pay a cycling cost; a card that hears
# itself cycled or discarded triggers from the zone it is put in, a graveyard or, under a
# replacement effect, exile (CR 701.9c); a card milled is not discarded.
# Wrong engines: DiscardRowAnySeat, CycleRowHearsAnyDiscard, OwnDiscardRowOnBattlefield,
# DiscardHearsAnyCause, OwnDiscardHeardFromGraveyardOnly.
scenario {{name}}
cites {{cites}}
source cr-rule {{rule}}
seats 4
format duel
tag discard cycling trigger multiplayer template
def "Subject" oracle {{id}}
def "Cycler" oracle {{cycler}}
def "Outlet" oracle {{outlet}}
def "Spell" oracle {{spell}}
def "Exiler" oracle {{exiler}}

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{turn}}

{{body}}
