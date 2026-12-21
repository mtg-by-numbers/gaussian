# Template discard-watch (CR 701.9a, 702.29a, 702.29c, 702.29d, 603.2, 113.6b): a card
# discarded triggers "whenever a player discards a card" once, for the players the ability
# names; a card is cycled only when it is discarded to pay a cycling cost; a card that hears
# itself cycled or discarded triggers from the graveyard it is put in; a card milled is not
# discarded.
# Wrong engines: DiscardRowAnySeat, CycleRowHearsAnyDiscard, OwnDiscardRowOnBattlefield,
# DiscardHearsAnyCause.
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

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{turn}}

{{body}}
