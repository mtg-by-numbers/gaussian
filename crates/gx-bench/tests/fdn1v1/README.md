# Two-seat FDN lists

Name lists for `[game] seats = 2` runs (`lists = "names"`, `GX_DECKS_DIR` = this directory), read by
`tools/repro/cpu.sh --pair`.

- `FDN_top_04956_UG`, `FDN_top_20626_WG`: **FDN pair A**, the two 40-card FDN decks of mtg-kernel's
  `data/limited/draftzero_sample_v1` (MIT), the pair gorge's cross-engine bench plays against mtg-kernel.
  Some of their cards do not compile yet; `--pair fdn-a` plays them with stand-ins.
- `rg`: a 40-card red-green list of simple FDN cards that both gaussian and mtg-kernel's FDN build play
  in full, for a like-for-like run with no stand-ins.
