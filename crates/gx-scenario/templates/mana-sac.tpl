# Template mana-sac (CR 605.1a, 605.3b, 106.4, 701.21a, 602.2b, 700.4, 603.3, 111.10a, 302.6,
# 111.7): a mana ability resolves as it is activated, with no stack; a sacrifice takes only a
# permanent its controller controls that the cost's filter names; a creature sacrificed for
# mana dies, and the triggers that hear it wait for the next priority; mana stays until the
# step ends; a Treasure taps the turn it is made and ceases once sacrificed.
# Wrong engine: ManaSacrificeDeathUnheard.
scenario {{name}}
cites {{cites}}
source cr-rule {{rule}}
seats 4
format duel
tag mana sacrifice template
def "Subject" oracle {{id}}
def "Plain Creature" oracle {{plain}}
def "Watcher" oracle {{watcher}}

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{turn}}

{{body}}
