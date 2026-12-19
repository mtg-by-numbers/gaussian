# Template pick-bounds (CR 101.3, 608.2d, 609.3, 601.2c): a pick list of permanents.
# No pick is asked with no candidate; `done` is offered once the minimum is picked; a picked
# permanent is not offered again; the picks end at the smaller of the maximum and the candidates.
# Wrong engines: UpToDoneNotOffered, TargetCountDoneEarly, PickOfferedAgain, PickDoneEarly.
scenario {{name}}
cites {{cites}}
source cr-rule {{source}}
seats {{seats}}
format duel
tag choose template
def "Gen Cub" creature 1/1
def "Gen Relic" artifact
{{def}}

[setup]
card {{active}} hand "Gen Pick" as @pick
{{setup}}
turn {{active}} main1
priority {{active}}

[actions]
{{cast}}{{steps}}

[expect]
{{facts}}
