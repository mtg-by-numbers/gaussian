# Template haste-grant (CR 302.6, 702.10b, 611.2a, 611.3a, 613.1b, 613.1f, 514.2): a creature
# attacks only once its controller has held it since their turn began, unless it has haste; an
# effect of a resolved spell or ability that grants haste until end of turn lasts until the
# cleanup step; a static ability's grant reaches whatever it names at each moment, a creature
# that arrives later or one taken from another player among them, and stops when its source
# leaves; control is decided before abilities are added, and a creature taken this turn is new
# to its controller.
# Wrong engine: TakenHasteUnread.
scenario {{name}}
cites {{cites}}
source cr-rule {{rule}}
seats 4
format duel
tag keyword control combat template
def "Subject" oracle {{id}}
def "Plain Creature" oracle {{plain}}
def "Steal" oracle {{steal}}

[setup]
{{setup}}
{{libs}}
turn p{{c}} main1
priority p{{c}}

{{body}}
