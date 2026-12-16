# Template that-player (CR 603.2): a trigger whose body acts on "that player"
# acts on the triggering seat and leaves every other seat untouched.
# Wrong engine: EventSubjectPlayerUnfilled.
scenario {{name}}
cites 603.2
source cr-rule 603.2
seats 4
format duel
tag trigger multiplayer template
def "Watcher" oracle {{id}}
def "Act" oracle {{act}}
def "Kill" oracle 4c054431-3667-4e28-9d68-03b43447c35b

[setup]
card p{{c}} battlefield "Watcher" as @watch
{{setup}}
{{libs}}
turn p{{turn}} {{step}}
priority p{{turn}}

[actions]
{{actions}}

[expect]
{{expect}}
