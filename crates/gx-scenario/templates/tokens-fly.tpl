# Template tokens-fly (CR 111.1, 111.3, 702.9b, 702.17b, 509.1a, 509.1b, 508.1a, 302.6): the
# effect that makes a token defines its characteristics, its keyword abilities among them; a
# token with flying is blocked only by creatures with flying or reach, and blocks a flier; it
# attacks once its controller has held it since the start of their turn.
# Wrong engine: TokenFlyingUnreadInBlocks.
scenario {{name}}
cites {{cites}}
source cr-rule 702.9b
seats 4
format duel
tag token combat template
def "Subject" oracle {{id}}
def "Plain Creature" oracle {{plain}}
def "Flyer" oracle {{flyer}}
def "Reacher" oracle {{reacher}}

[setup]
{{setup}}
{{libs}}
turn p{{c}} main2
priority p{{c}}

[actions]
{{act}}
p{{c}} pass-to p{{c}} empty

[expect]
{{made}}

{{body}}
