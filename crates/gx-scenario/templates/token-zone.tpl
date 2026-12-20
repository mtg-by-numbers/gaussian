# Template token-zone (CR 111.7, 603.6a, 603.6c, 603.10a, 700.4, 704.5d): a token that
# leaves the battlefield, for a graveyard or anywhere else, is seen leaving by the triggers
# that look back at it, then ceases to exist at the next check; a token an effect makes
# enters, and the triggers on entering hear it. A "nontoken" watcher hears only a card.
# Wrong engine: TokenLeavingCeasesAtOnce.
scenario {{name}}
cites {{cites}}
source cr-rule {{rule}}
seats 4
format duel
tag token trigger template
def "Subject" oracle {{id}}
def "Plain Creature" oracle {{plain}}
def "Copy" oracle {{copy}}

[setup]
{{setup}}
{{libs}}
turn p{{turn}} main1
priority p{{turn}}

[actions]
{{actions}}

[expect]
{{expect}}
