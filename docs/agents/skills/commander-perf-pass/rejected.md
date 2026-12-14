# Ideas measured and dropped

One line for each idea that a [pass](SKILL.md) measured and did not keep, so nobody repeats it. Try one again only when its reason no longer holds.

<details>
<summary>Ideas measured and dropped: 7 rows</summary>

| Idea | Why it was dropped | Measured | Source |
|---|---|---|---|
| share the mana potential between the cast listing and the activation listing | a second walker over `castable_in` costs more than it saves | `legal@4` +2.4% or more, measured at 5d8ed077c | #3706 |
| compile `castable_card` twice on whether the program has casting records | every real deck has such a card, so real games took the slow copy; a test per card replaced it | `real_cmdr_game@4` +0.02%, while `legal@4/8` fell 4%, measured at d05ef8d11 | #2547, #2554 |
| fewer repetitions to shorten `real_cmdr_game@4` | setup is 99.98% of the run, measured at 113e244e9 | 53.357 G at 0 decisions, 53.365 G at 500, measured at 113e244e9 | #4191 |
| keep the attacking seat's mana supply between the questions of one attack list (`combat::checks::can_afford_attack`) | two of three questions are asked only once a list in real games, so little is repeated | three lists only: 036 -0.48%, 048 and 077 +0.01%, measured at a9db6ddfa | #2925 |
| ask a static's filter once whether it reads past the entry (`chars` scope, `fill_worn` and its like) | the walks were cut first (#4428, #4464, #4491), so few filter tests are left: cut the number of tests, not their price | 2.6% on list 005 before, at most 0.7% on any list after, measured at b090af83b | #2925 |
| look at a library card once, for its zone, when the effect list is built (`ce::statics::add`) | the profile gives this loop up to 6% of a list, but a first pass three times as cheap gains almost nothing; why the two differ is not known | at most -0.6% on any list, 002 -0.2%, 039 +0.2%, measured at 38a566672 | #2925 |
| take a subtype count of a layer walk each time, and the per-seat pass out of `pt_count` (`chars::scope::count`) | #4565 made list 001 a little dearer: 36 instructions more a counted size, for a kept answer that no walk of 180 games asked for twice; both changes together win back a third of it | 001 -0.06%, ten other lists within 0.06%, measured at 54b06f4f1 | #2925 |
| walk the dirty slots first and widen to a counted entry's reach only when one walked entry differs (`chars::refresh`, `widened`; #5227) | half the walks change nothing, but narrowing first made cmdr_mix +0.13% and cmdr_tokens +0.08% (same games, measured at 20d460261): when one entry differs the second walk costs more than the narrow walk saved; members walked is not the cost |

</details>
