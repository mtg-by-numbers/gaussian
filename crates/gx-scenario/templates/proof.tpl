# Proof template {{kind}} (CR {{cites}}): one real card does what its typed text says, on a
# standing board of four seats. Every fact below was worked out from the text and the rules.
scenario {{name}}
cites {{cites}}
source cr-rule {{first}}
seats 4
format duel
tag template
{{defs}}

[setup]
{{setup}}
turn p{{c}} main1
priority p{{c}}

{{body}}

[expect]
{{facts}}
