//! What the engine answers wrongly today inside a payment (`payment_window_search`): the issue, what
//! is wrong and at which question, and each payment with how often. A payment is the mode, the board
//! in slot order with what it starts with, and its black, red, green and generic pips. Rows are only
//! deleted, or their numbers lowered.

pub const TWO: &[(u32, &str, &str)] = &[
    (
        6939,
        "DEAD convoke",
        "Convoke DOLL WITCH 0101*1, Convoke PEAT KILN+r 1001*1, Convoke WISP HUSK+B 1011*1",
    ),
    (6939, "DEAD delve", "Delve SIEVE VAULT+B 2002*2, Delve VAULT LENS+B 0113*2"),
    (
        6939,
        "DEAD help",
        "Convoke BLOOM PEAT 1011*2, Convoke CHOIR WITCH+r 0101*1, Convoke DOLL SPIRE+B 2001*1, \
         Convoke PRISM PEAT+B 2001*2, Convoke SEED PEAT 1021*2, Convoke WITCH CENSER+r 0201*1, \
         Delve HAVEN VAULT 1001*1, Delve SIEVE VAULT+B 2002*2, Delve VAULT LENS+B 0113*2",
    ),
    (6406, "HIDDEN source", "Delve MOSS SEED+r 0041*1"),
];
pub const TAPS: &[(u32, &str, &str)] = &[
    (
        6939,
        "DEAD convoke",
        "Convoke BEACON BEACON NOVICE WISP 0022*11, Convoke BEACON WISP NOVICE BEACON+B 2011*5, \
         Convoke BEACON WITCH PEAT PEAT+B 3001*2, Convoke CHOIR MOSS WISP HUSK 0211*1, \
         Convoke CHOIR WITCH WISP BEACON+B 1111*1, Convoke HAVEN DOLL NOVICE PEAT 2002*2, \
         Convoke HUSK BEACON NOVICE HUSK+B 2001*2, Convoke HUSK WISP DOLL HAVEN+r 2011*3, \
         Convoke HUSK WISP LOOM HUSK+B 1031*3, Convoke HUSK WITCH BEACON NOVICE+r 0301*5, \
         Convoke MOSS BEACON HUSK WISP 0021*5, Convoke NOVICE BEACON WISP PEAT+r 0022*14, \
         Convoke NOVICE CHOIR DOLL NOVICE+B 0202*6, Convoke NOVICE CHOIR DOLL WISP+B 1202*5, \
         Convoke NOVICE WISP NOVICE BEACON+r 1001*4, Convoke NOVICE WITCH LOOM DOLL 0211*3, \
         Convoke PEAT HAVEN WISP WITCH+B 3012*7, Convoke PEAT WISP LOOM PEAT+B 2021*3, \
         Convoke WISP BEACON MOSS MOSS 0121*6, Convoke WISP BEACON WISP HUSK+B 2011*3, \
         Convoke WISP DOLL CHOIR BEACON+B 2002*4",
    ),
    (
        6939,
        "DEAD help",
        "Convoke BEACON WISP NOVICE BEACON+B 2011*12, \
         Convoke BEACON WITCH BEACON BEACON+B 2001*12, Convoke BEACON WITCH PEAT PEAT+B 3001*6, \
         Convoke CHOIR MOSS WISP HUSK 0211*1, Convoke CHOIR WITCH WISP BEACON+B 1111*2, \
         Convoke HAVEN DOLL NOVICE PEAT 2002*2, Convoke HUSK WISP LOOM HUSK+B 1031*1, \
         Convoke MOSS BEACON HUSK WISP 0021*6, Convoke NOVICE BEACON HAVEN PEAT+B 2101*5, \
         Convoke NOVICE BEACON WISP PEAT+r 0022*1, Convoke NOVICE CHOIR DOLL NOVICE+B 0202*3, \
         Convoke NOVICE CHOIR DOLL WISP+B 1202*2, Convoke NOVICE WISP NOVICE BEACON+r 1001*3, \
         Convoke NOVICE WITCH LOOM DOLL 0211*1, Convoke PEAT BEACON BEACON DOLL 0101*8, \
         Convoke PEAT HAVEN WISP WITCH+B 3012*1, Convoke PEAT NOVICE CHOIR DOLL 1101*3, \
         Convoke PEAT WISP LOOM PEAT+B 2021*8, Convoke PEAT WITCH NOVICE BEACON 2101*7, \
         Convoke WISP BEACON MOSS MOSS 0121*1, Convoke WISP BEACON WISP HUSK+B 2011*1, \
         Convoke WISP DOLL CHOIR BEACON+B 2002*1",
    ),
    (
        6406,
        "HIDDEN source",
        "Delve BEACON LOOM WISP BEACON 0031*1, Delve MOSS WISP PEAT BEACON+r 1031*2, \
         Delve PEAT WISP WISP LOOM+B 1042*4",
    ),
];
pub const THREE: &[(u32, &str, &str)] = &[
    (
        6939,
        "DEAD convoke",
        "Convoke CAIRN WITCH KILN 0101*1, Convoke NOVICE HUSK SIEVE+r 0021*2, \
         Convoke WISP PEAT BLOOM+r 1111*2",
    ),
    (
        6939,
        "DEAD delve",
        "Delve GROVE TOMB LOOM+B 0212*2, Delve KILN CENSER TOMB 0302*1, \
         Delve PLINTH NOVICE VAULT 0023*2, Delve TOMB PRISM LEECH+B 3112*4, \
         Delve TOMB WITCH HAVEN+B 3102*2, Delve WITCH CHOIR TOMB 0302*1",
    ),
    (
        6939,
        "DEAD help",
        "Convoke BLOOM SPIRE HUSK 1002*3, Convoke CENSER MOSS VAULT+r 3001*1, \
         Convoke CHOIR PEAT WISP 0201*1, Convoke HUSK FEN VAULT+B 0121*2, \
         Convoke MOSS CENSER BLOOM+B 3101*2, Convoke PLINTH WISP WISP+r 0011*2, \
         Convoke PRISM FEN MOSS+B 2011*2, Convoke PRISM PLINTH WISP+B 0103*2, \
         Convoke PRISM WISP PLINTH+r 0003*4, Convoke SEED HAVEN BEACON+B 3021*2, \
         Convoke SPIRE PEAT TOMB 0203*2, Convoke WISP PEAT BLOOM+r 1111*5, \
         Convoke WITCH KILN DOLL 0301*3, Delve GROVE TOMB LOOM+B 0212*2, \
         Delve KILN CENSER TOMB 0302*1, Delve PLINTH NOVICE VAULT 0023*2, \
         Delve TOMB PRISM LEECH+B 3112*4, Delve TOMB SPIRE CAIRN 0102*2, \
         Delve TOMB WITCH HAVEN+B 3102*2, Delve VAULT VAULT SIEVE 0101*1, \
         Delve WITCH CHOIR TOMB 0302*1",
    ),
    (6734, "DEAD sacrifice", "Delve DOLL BLOOM KILN 0211*2"),
    (
        6939,
        "DEAD sacrificing-source",
        "Convoke CENSER MOSS VAULT+r 3001*1, Convoke SPIRE PEAT TOMB 0203*1, \
         Convoke VAULT CAIRN SIEVE+B 1121*1",
    ),
    (
        6939,
        "DEAD source",
        "Delve SIEVE CAIRN WITCH 2011*2",
    ),
    (6406, "HIDDEN source", "Delve CENSER BLOOM KILN+r 1021*1"),
];

/// A source that turns one mana into one of any colour. Main lists the same losing answers.
pub const SWAPS: &[(u32, &str, &str)] = &[
    (
        6939,
        "DEAD help",
        "Convoke MOSS SEED KEY 0031*2",
    ),
];
/// Of abilities with a cost of their own: the plays no run of listed answers finishes.
pub const OWN: &[(u32, &str, &str)] = &[
];
