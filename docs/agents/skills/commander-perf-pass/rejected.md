# Ideas measured and dropped

One line for each idea that a [pass](SKILL.md) measured and did not keep, so nobody repeats it. Try one again only when its reason no longer holds.

| Idea | Why it was dropped | Measured | Source |
|---|---|---|---|
| share the mana potential between the cast listing and the activation listing | a second walker over `castable_in` costs more than it saves | `legal@4` +2.4% or more, measured at 5d8ed077c | #3706 |
| compile `castable_card` twice on whether the program has casting records | every real deck has such a card, so real games took the slow copy; a test per card replaced it | `real_cmdr_game@4` +0.02%, while `legal@4/8` fell 4%, measured at d05ef8d11 | #2547, #2554 |
| fewer repetitions to shorten `real_cmdr_game@4` | setup is 99.98% of the run, measured at 113e244e9 | 53.357 G at 0 decisions, 53.365 G at 500, measured at 113e244e9 | #4191 |
| keep the attacking seat's mana supply between the questions of one attack list (`combat::checks::can_afford_attack`) | two of three questions are asked only once a list in real games, so little is repeated | three lists only: 036 -0.48%, 048 and 077 +0.01%, measured at a9db6ddfa | #2925 |
