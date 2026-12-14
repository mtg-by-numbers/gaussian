# Template crewed-size (CR 301.7b, 702.122a, 611.2a): crewed Vehicle keeps printed P/T until cleanup.
# Wrong engine: VehicleSizeDropped.
scenario {{name}}
cites 301.7b 702.122a 611.2a
source cr-rule 301.7b
seats 4
format duel
tag activate cost template
def "Vehicle" oracle {{id}}
def "Pilot" oracle {{pilot}}

[setup]
card p{{c}} battlefield "Vehicle" as @v
card p{{c}} battlefield "Pilot" as @pilot
{{libs}}
turn p{{c}} end
priority p{{c}}

[expect]
not-type @v creature

[actions]
p{{c}} activate @v ability 0
p{{c}} choose @pilot
{{passes}}

[expect]
zone @v battlefield
has-type @v creature
stats @v {{p}} {{t}}

[actions]
{{passes}}

[expect]
zone @v battlefield
not-type @v creature
