# Template borrowed-permanent (CR 701.21a, 109.5, 603.3a): a permanent whose
# owner and controller differ keeps owner's graveyard and controller's effects.
# Wrong engines: SacrificeCostToController, BlitzSacksStolen, StolenTriggerForOwner.
scenario {{name}}
cites 701.21a 109.5 603.3a
source cr-rule 701.21a
seats 4
format duel
tag sacrifice control trigger template
def "Subject" oracle {{id}}
def "Steal" oracle cd0d7141-46d2-4aa3-bc77-6b3b4513803e
def "Grab" oracle 634d6357-af76-4e25-8c63-81522bc726f5
def "Kill" oracle 4c054431-3667-4e28-9d68-03b43447c35b

[setup]
{{setup}}
{{libs}}
turn p{{c}} main1
priority p{{c}}

[actions]
{{actions}}

[expect]
{{expect}}
