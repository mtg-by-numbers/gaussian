# Template draw-sac (CR 121.1, 121.2, 121.4, 121.6a, 614.11, 704.5b, 701.21a, 101.4, 603.3a,
# 603.3b, 603.10a, 700.4): the controller of a draw ability draws, one card at a time, whoever
# sacrificed; a draw from an empty library takes nothing and loses at the next state-based
# check, after the cards a short library holds are drawn; a replaced draw on an empty library
# loses nothing; edicted players choose in turn order.
# Wrong engine: ReplacedEmptyDrawEndsDraws.
scenario {{name}}
cites {{cites}}
source cr-rule {{rule}}
seats 4
format duel
tag draw sacrifice template
def "Subject" oracle {{id}}
def "Plain Creature" oracle {{plain}}
def "Outlet" oracle {{outlet}}
def "Edict" oracle {{edict}}
def "Drawer" oracle {{drawer}}

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{prio}}

{{body}}
