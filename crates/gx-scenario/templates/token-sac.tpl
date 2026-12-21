# Template token-sac (CR 701.21a, 101.4, 111.7, 700.4, 603.6c, 603.10a, 704.5d): a player
# sacrifices only a permanent they control, and chooses which; a cost or an edict's filter
# says whether a token or a card may be taken. A sacrificed token goes to the graveyard, so
# the abilities that look back see it die or leave, and it then ceases to exist.
# Wrong engine: CostSacrificedTokenSkipsDying.
scenario {{name}}
cites {{cites}}
source cr-rule {{rule}}
seats 4
format duel
tag token sacrifice template
def "Subject" oracle {{id}}
def "Plain Creature" oracle {{plain}}
def "Outlet" oracle {{outlet}}
def "Edict" oracle {{edict}}

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{turn}}

{{body}}
