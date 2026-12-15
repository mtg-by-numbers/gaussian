# Template lifelink-once (CR 120.3f, 702.15e): double-blocked lifelink gains life once.
# Wrong engine: LifelinkPerRecipient.
scenario {{name}}
cites 120.3f 702.15e
source cr-rule 702.15e
seats 4
format duel
tag combat keyword damage trigger template
def "Subject" oracle {{id}}
def "Watcher" oracle 95e94dea-5ac0-4d6f-adec-ca147aee861f
def "Blocker" oracle {{blocker}}

[setup]
card p{{c}} battlefield "Watcher" as @w
card p{{c}} battlefield "Subject" as @a
card p{{s}} battlefield "Blocker" as @b1
card p{{s}} battlefield "Blocker" as @b2
{{libs}}
turn p{{c}} begin-combat

[actions]
{{passes}}
p{{c}} attack @a p{{s}}
{{passes}}
p{{s}} block @b1 @a
p{{s}} block @b2 @a
{{passes}}
p{{c}} choose 1

[expect]
life p{{c}} {{life}}
events TriggerPend 1

[actions]
{{passes}}

[expect]
counter @w +1/+1 1
