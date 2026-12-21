# Template life-zone (CR 119.3, 119.6, 603.2, 603.3a, 603.3b, 603.6a, 603.6c, 603.10a, 700.4,
# 704.5a, 800.4a): a zone-change trigger's gain or loss of life moves the totals of the players
# it names, "you" being whoever controlled the source as it moved; triggers that fire together
# go on the stack in turn order from the active player; a player at 0 life loses at the check
# before the next priority, between two resolutions, and their abilities leave the stack.
# Wrong engine: ZeroLifeWaitsForEmptyStack.
scenario {{name}}
cites {{cites}}
source cr-rule {{rule}}
seats 4
format duel
tag life trigger template
def "Subject" oracle {{id}}
def "Plain Creature" oracle {{plain}}
def "Rival" oracle {{rival}}

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{turn}}

[actions]
{{actions}}

[expect]
{{expect}}
