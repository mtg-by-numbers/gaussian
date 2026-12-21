# Template discard-own (CR 702.29c, 701.9a, 701.9c, 113.6b, 603.2): a real card that hears
# itself cycled or discarded triggers from the zone the discard put it in, its owner's
# graveyard or, under a replacement effect, exile; a card is cycled only when it is discarded
# to pay a cycling cost; a card milled is not discarded.
# Wrong engines: CycleRowHearsAnyDiscard, OwnDiscardRowOnBattlefield, DiscardHearsAnyCause,
# OwnDiscardHeardFromGraveyardOnly.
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
def "Piece" oracle {{piece}}

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{turn}}

{{body}}
