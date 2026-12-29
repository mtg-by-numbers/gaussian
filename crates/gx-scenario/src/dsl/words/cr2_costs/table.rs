//! `gx-scenario::dsl::words::cr2_costs::table`: the `costs` lane's word table, one row per
//! word (name, parser, help line); the parsers are in the parent module.

use super::*;

/// The `costs` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "additional",
        parse: additional,
        help: "additional \"{1}\": an additional mana cost of the spell (CR 118.8)",
    },
    Word {
        name: "additional-discard",
        parse: additional_discard,
        help: "additional-discard N [\"{1}\"]: a required additional cost of discarding N cards (and the mana), so the spell is cast only with that many other cards in hand (CR 601.2b, 601.2h, 118.8)",
    },
    Word {
        name: "additional-sacrifice",
        parse: additional_sacrifice,
        help: "additional-sacrifice \"FILTER\" N [\"{1}\"]: a required additional cost of sacrificing N permanents you control (and the mana), cast only while payable (CR 601.2b, 601.2h, 118.8)",
    },
    Word {
        name: "cost-reduce",
        parse: cost_reduce,
        help: "cost-reduce \"{1}\" you|opponents|all [\"TYPES\"]: spells cost less (CR 118.7)",
    },
    Word {
        name: "cost-reduce-where",
        parse: cost_reduce_where,
        help: "cost-reduce-where \"{1}\" you|opponents|all \"FILTER\": spells that pass the filter cost less (CR 601.2f, 118.7)",
    },
    Word {
        name: "cost-reduce-coloured-only",
        parse: cost_reduce_coloured_only,
        help: "cost-reduce-coloured-only \"{W}{U}\" you|opponents|all \"FILTER\": spells that pass the filter cost less coloured mana only, never generic (CR 601.2f, 118.7)",
    },
    Word {
        name: "cost-increase",
        parse: cost_increase,
        help: "cost-increase \"{1}\" you|opponents|all [\"TYPES\"]: spells cost more (CR 118.7)",
    },
    Word {
        name: "self-reduce",
        parse: self_reduce,
        help: "self-reduce \"{1}\": this spell costs less to cast (CR 118.7)",
    },
    Word {
        name: "alt-cost",
        parse: alt_cost,
        help: "alt-cost \"{2}\": cast from the graveyard for this cost (CR 118.9, 702.34a)",
    },
    Word {
        name: "yard-cast-while",
        parse: yard_cast_while,
        help: "yard-cast-while \"Subtype\": cast from the graveyard at its own cost while you control a Subtype permanent (CR 601.3, 113.6)",
    },
    Word {
        name: "kicker",
        parse: kicker,
        help: "kicker \"{1}{R}\": an optional additional kicker cost (CR 702.33a-b, 118.8b)",
    },
    Word {
        name: "kicker-sacrifice",
        parse: kicker_sacrifice,
        help: "kicker-sacrifice \"FILTER\" N [\"{1}\"]: an optional additional kicker cost that sacrifices N permanents you control (and pays the mana), offered only while payable (CR 702.33a, 118.3, 601.2h)",
    },
    Word {
        name: "multikicker",
        parse: multikicker,
        help: "multikicker \"{1}\": an optional multikicker cost paid any number of times (CR 702.33c)",
    },
    Word {
        name: "affinity",
        parse: affinity,
        help: "affinity \"TYPE\": this spell costs {1} less per permanent of TYPE you control (CR 702.41a)",
    },
    Word {
        name: "affinity-subtype",
        parse: affinity_subtype,
        help: "affinity-subtype NAME: this spell costs {1} less per permanent with subtype NAME you control (CR 702.41a, 205.3)",
    },
    Word {
        name: "reduce-per-counter",
        parse: reduce_per_counter,
        help: "reduce-per-counter \"{1}\" you|opponents|all [\"FILTER\"]: spells cost less per +1/+1 counter on this (CR 601.2f, 118.7)",
    },
    Word {
        name: "reduce-by-power",
        parse: reduce_by_power,
        help: "reduce-by-power \"TYPE\": this spell costs {1} less per point of total power of TYPE permanents you control (CR 601.2f, 118.7a)",
    },
    Word {
        name: "reduce-by-count",
        parse: super::super::count_reduce::reduce_by_count,
        help: "reduce-by-count battlefield|graveyard \"TYPES\": {1} less per such permanent of any controller, or card in your graveyard (CR 601.2f)",
    },
    Word {
        name: "activate-only-if-controls",
        parse: activate_only_if_controls,
        help: "activate-only-if-controls N \"FILTER\": the last activated ability only while you control N permanents passing FILTER (CR 602.1b, 602.5)",
    },
    Word {
        name: "requires-same-name",
        parse: requires_same_name,
        help: "requires-same-name \"FILTER\" N: the last activated ability only while you control N permanents passing FILTER that share one name (CR 602.5b, 201.2)",
    },
    Word {
        name: "activate-only-if-total",
        parse: activate_only_if_total,
        help: "activate-only-if-total power|powers|yard N \"FILTER\": the last activated ability only while the total power of, or the different powers among, the permanents you control passing FILTER reach N, or N cards of your graveyard pass FILTER (CR 602.5b, 208.1, 404.1)",
    },
    Word {
        name: "cost-changes",
        parse: cost_changes,
        help: "cost-changes less|more N: the last activated ability costs less or more generic mana by the number its ops from op N, behind the routine's end, leave in register 0 (CR 601.2f, 118.7)",
    },
    Word {
        name: "modes-pick",
        parse: modes_pick,
        help: "modes-pick MIN MAX: choose MIN to MAX of the def's modes, each once (CR 700.2, 700.2d)",
    },
    Word {
        name: "modes-chosen-by",
        parse: modes_chosen_by,
        help: "modes-chosen-by another: a player other than the caster chooses the modes; the caster picks which when there are several (CR 700.2e)",
    },
    Word {
        name: "surcharge",
        parse: surcharge,
        help: "surcharge {G}: a cost for each mode chosen past the first (CR 702.120a)",
    },
    Word {
        name: "mode-budget",
        parse: mode_budget,
        help: "mode-budget N: the chosen modes' weights sum to at most N; modes-pick may start at 0 (CR 107.18, 700.2i)",
    },
    Word {
        name: "mode-weights",
        parse: mode_weights,
        help: "mode-weights A,B,..: the weight of each mode toward the budget (CR 107.18)",
    },
    Word {
        name: "mode-costs",
        parse: mode_costs,
        help: "mode-costs {C},{D},..: the cost each mode adds when chosen (CR 700.2h, 702.172a)",
    },
    Word {
        name: "mode-same",
        parse: mode_same,
        help: "mode-same I,J,..: the modes that repeat the mode before them, chosen only after it (CR 700.2d)",
    },
    Word {
        name: "gift",
        parse: gift,
        help: "gift: the spell has gift, promising an opponent a gift as it is cast (CR 702.174a)",
    },
    Word {
        name: "if-gift",
        parse: if_gift,
        help: "if-gift: gates the def's triggered abilities on the source's spell having had its gift promised (CR 702.174b, 603.4)",
    },
    Word {
        name: "gift-only",
        parse: gift_only,
        help: "gift-only: the target before it is chosen only if the gift was promised (CR 702.174m)",
    },
    Word {
        name: "if-kicked",
        parse: if_kicked,
        help: "if-kicked: gates the def's triggered abilities on the source's spell having been kicked (CR 702.33d, 603.4)",
    },
    Word {
        name: "if-kicked-with",
        parse: if_kicked_with,
        help: "if-kicked-with 0|1: gates the def's triggered abilities on the source's spell having been kicked with its first or second kicker cost (CR 702.33f, 603.4)",
    },
    Word {
        name: "convoke",
        parse: convoke,
        help: "convoke: tap untapped creatures to help pay mana pips of this spell (CR 702.51a)",
    },
    Word {
        name: "improvise",
        parse: improvise,
        help: "improvise: tap untapped artifacts to help pay generic mana of this spell (CR 702.126a)",
    },
    Word {
        name: "delve",
        parse: delve,
        help: "delve: exile cards from your graveyard to help pay generic mana of this spell (CR 702.66a)",
    },
];
