# Template damage-assign (CR 510.1c at the pinned text, 702.19b, 702.2c): a blocked attacker
# divides its combat damage among its blockers as its controller chooses; with trample it may
# assign past them once each has lethal, counting damage already marked, and one with deathtouch
# needs only 1 on each. Blockers have power 0 so only the attacker's damage matters.
# Wrong engines: DamageAutoDivided, DamageDestroysAtOnce.
scenario {{name}}
cites {{cites}}
source cr-rule {{source}}
seats {{seats}}
format duel
tag combat
{{def}}

[setup]
{{setup}}
turn p1 begin-combat

[actions]
{{actions}}

[expect]
{{facts}}
