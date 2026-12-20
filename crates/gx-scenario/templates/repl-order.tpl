# Template repl-order (CR 616.1, 616.1e, 616.1f, 614.5): effects that replace or prevent one event.
# The affected seat picks the order, each applies once, and the amount is the fold of the picks.
# Wrong engines: ReplaceChoiceIgnored, DeciderIsActive, PreventAmountWhole.
scenario {{name}}
cites 616.1 616.1e 616.1f 614.5
source cr-rule 616.1
seats {{seats}}
format duel
tag replace {{kind}} template
{{defs}}

[setup]
{{setup}}
{{libs}}
turn p1 main1
priority p1

[actions]
{{action}}{{picks}}

[expect]
{{facts}}
