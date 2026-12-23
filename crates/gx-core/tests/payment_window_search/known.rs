//! What the engine answers wrongly today inside a payment (`payment_window_search`): the issue, what
//! is wrong and at which question, and each payment with how often. A payment is the mode, the board
//! in slot order with what it starts with, and its black, red, green and generic pips. Rows are only
//! deleted, or their numbers lowered.

pub const TWO: &[(u32, &str, &str)] = &[
    (6840, "DEAD colour", "Delve SIEVE VAULT+B 2002*12"),
    (
        6939,
        "DEAD convoke",
        "Convoke DOLL WITCH 0101*1, Convoke PEAT KILN+r 1001*1, Convoke WISP HUSK+B 1011*1",
    ),
    (
        6939,
        "DEAD delve",
        "Delve SIEVE VAULT+B 2002*2, Delve VAULT LENS+B 0113*2",
    ),
    (
        6939,
        "DEAD help",
        "Convoke BLOOM PEAT 1011*2, Convoke CHOIR WITCH+r 0101*1, Convoke DOLL SPIRE+B 2001*1, \
         Convoke PRISM PEAT+B 2001*2, Convoke SEED PEAT 1021*2, Convoke WITCH CENSER+r 0201*1, \
         Delve HAVEN VAULT 1001*1, Delve SIEVE VAULT+B 2002*2, Delve VAULT LENS+B 0113*2",
    ),
    (
        6938,
        "DEAD play",
        "Relic BEACON DOLL 0001*1, Relic BEACON DOLL+B 1001*1, Relic NOVICE WITCH+r 0400*1, \
         Relic PEAT PEAT+B 3000*1, Relic PEAT WISP+r 0111*1",
    ),
    (
        6939,
        "DEAD sacrificing-source",
        "Convoke WITCH CENSER+r 0201*1, Delve KILN SIEVE+r 0111*1, Plain CENSER PEAT+r 1001*1, \
         Plain FEN MOSS+B 1011*1, Plain PLINTH PEAT+B 2002*1, Plain PLINTH WISP 0010*1, \
         Plain WISP SPIRE+B 0012*1, Sacrifice PEAT FEN 1000*2, Sacrifice SPIRE NOVICE+B 0002*2, \
         Sacrifice WITCH SPIRE 0102*2",
    ),
    (
        6939,
        "DEAD source",
        "Convoke NOVICE SLUICE+B 2001*1, Plain FEN SIEVE+B 1000*1, Plain SIEVE WITCH+B 1000*1, \
         Plain SLUICE SPIRE+B 3000*1, Sacrifice WITCH SIEVE+B 1000*1",
    ),
    (
        6734,
        "DEAD tapping-source",
        "Convoke BEACON MOSS 0002*3, Delve MOSS BEACON+B 1011*4, Delve PEAT LOOM 1001*2",
    ),
    (
        6938,
        "STUCK window",
        "Relic BEACON DOLL 0001*1, Relic BEACON DOLL+B 1001*1, Relic NOVICE WITCH+r 0400*1, \
         Relic PEAT PEAT+B 3000*1, Relic PEAT WISP+r 0111*1",
    ),
    (
        6406,
        "UNLISTED play",
        "Delve BLOOM DOLL+r 1002*1, Delve BLOOM MOSS+r 0211*1, Delve BLOOM PLINTH+r 0012*1, \
         Delve BLOOM WITCH+r 2201*1, Delve CAIRN DOLL+r 1002*1, Delve CAIRN WITCH+r 0201*1, \
         Delve HAVEN WITCH+r 0201*1, Delve MOSS SEED+r 0041*1, Delve SEED DOLL+r 0031*1",
    ),
    (
        6704,
        "UNLISTED play",
        "Convoke KILN BLOOM+B 2011*1, Convoke WITCH WITCH 0201*1, Plain CENSER KILN 0200*1, \
         Plain KILN BLOOM 0011*1, Plain KILN BLOOM 1000*1, Plain SEED TOMB+r 0130*1, \
         Sacrifice HAVEN MOSS+r 1000*1",
    ),
];
pub const TAPS: &[(u32, &str, &str)] = &[
    (
        6939,
        "DEAD convoke",
        "Convoke BEACON WISP NOVICE BEACON+B 2011*5, Convoke BEACON WITCH PEAT PEAT+B 3001*2, \
         Convoke CHOIR MOSS WISP HUSK 0211*1, Convoke CHOIR WITCH WISP BEACON+B 1111*1, \
         Convoke HAVEN DOLL NOVICE PEAT 2002*2, Convoke HUSK BEACON NOVICE HUSK+B 2001*2, \
         Convoke HUSK WISP DOLL HAVEN+r 2011*3, Convoke HUSK WISP LOOM HUSK+B 1031*3, \
         Convoke HUSK WITCH BEACON NOVICE+r 0301*5, Convoke MOSS BEACON HUSK WISP 0021*5, \
         Convoke NOVICE BEACON WISP PEAT+r 0022*14, Convoke NOVICE CHOIR DOLL WISP+B 1202*5, \
         Convoke NOVICE WISP NOVICE BEACON+r 1001*4, Convoke NOVICE WITCH LOOM DOLL 0211*3, \
         Convoke PEAT HAVEN WISP WITCH+B 3012*7, Convoke PEAT WISP LOOM PEAT+B 2021*3, \
         Convoke WISP BEACON MOSS MOSS 0121*6, Convoke WISP BEACON WISP HUSK+B 2011*3",
    ),
    (
        6939,
        "DEAD help",
        "Convoke BEACON WISP NOVICE BEACON+B 2011*12, \
         Convoke BEACON WITCH BEACON BEACON+B 2001*12, Convoke BEACON WITCH PEAT PEAT+B 3001*6, \
         Convoke CHOIR MOSS WISP HUSK 0211*1, Convoke CHOIR WITCH WISP BEACON+B 1111*2, \
         Convoke HAVEN DOLL NOVICE PEAT 2002*2, Convoke HUSK WISP LOOM HUSK+B 1031*1, \
         Convoke MOSS BEACON HUSK WISP 0021*6, Convoke NOVICE BEACON WISP PEAT+r 0022*1, \
         Convoke NOVICE CHOIR DOLL WISP+B 1202*2, Convoke NOVICE WISP NOVICE BEACON+r 1001*3, \
         Convoke NOVICE WITCH LOOM DOLL 0211*1, Convoke PEAT BEACON BEACON DOLL 0101*8, \
         Convoke PEAT HAVEN WISP WITCH+B 3012*1, Convoke PEAT WISP LOOM PEAT+B 2021*8, \
         Convoke WISP BEACON MOSS MOSS 0121*1, Convoke WISP BEACON WISP HUSK+B 2011*1",
    ),
    (
        6938,
        "DEAD play",
        "Relic BEACON HUSK WISP HAVEN 1110*1, Relic CHOIR HUSK WISP PEAT 1210*1, \
         Relic CHOIR WITCH MOSS WITCH+B 1201*1, Relic DOLL PEAT PEAT BEACON+B 2101*1, \
         Relic DOLL WITCH HAVEN PEAT+r 2301*1, Relic HAVEN BEACON NOVICE WITCH 2301*1, \
         Relic LOOM DOLL BEACON HUSK+B 0030*1, Relic LOOM NOVICE MOSS WISP 0230*1, \
         Relic MOSS HUSK LOOM PEAT+r 1111*1, Relic NOVICE BEACON HAVEN DOLL+r 0310*1, \
         Relic NOVICE HUSK BEACON MOSS+r 1210*1, Relic NOVICE MOSS WITCH HAVEN+B 2211*1, \
         Relic NOVICE WITCH LOOM HUSK+r 0411*1, Relic PEAT LOOM WISP MOSS+r 0131*1, \
         Relic WISP BEACON WISP MOSS+B 0130*1, Relic WISP CHOIR NOVICE BEACON+r 0501*1, \
         Relic WISP HAVEN WISP NOVICE 2120*1, Relic WISP NOVICE MOSS HAVEN+B 2220*1, \
         Relic WISP PEAT BEACON BEACON+r 0310*1, Relic WISP WITCH NOVICE HAVEN+r 2501*1, \
         Relic WITCH BEACON HAVEN BEACON+B 3010*1, Relic WITCH HUSK LOOM WITCH+B 1021*1",
    ),
    (
        6939,
        "DEAD source",
        "Convoke BEACON WISP NOVICE BEACON+B 2011*13, Convoke CHOIR MOSS WISP HUSK 0211*2, \
         Convoke HAVEN DOLL NOVICE PEAT 2002*12, Convoke HUSK WITCH BEACON NOVICE+r 0301*6, \
         Convoke NOVICE BEACON WISP PEAT+r 0022*11, Convoke NOVICE CHOIR DOLL WISP+B 1202*4, \
         Convoke NOVICE WISP NOVICE BEACON+r 1001*6, Convoke NOVICE WITCH LOOM DOLL 0211*6, \
         Convoke PEAT BEACON BEACON DOLL 0101*4, Convoke PEAT HAVEN WISP WITCH+B 3012*4, \
         Delve BEACON NOVICE WISP WISP 1012*3, Delve BEACON PEAT BEACON NOVICE+B 2001*8, \
         Delve CHOIR NOVICE WITCH BEACON 1102*5, Delve HAVEN NOVICE HUSK BEACON 1101*6, \
         Delve MOSS MOSS BEACON HAVEN+B 0111*4, Delve PEAT WISP WISP LOOM+B 1042*14, \
         Delve WISP HAVEN MOSS WISP+B 2031*4, Plain BEACON BEACON DOLL WITCH+r 0110*2, \
         Plain BEACON BEACON MOSS WISP+r 1010*8, Plain BEACON NOVICE WISP CHOIR 1000*1, \
         Plain BEACON PEAT DOLL BEACON 0200*3, Plain HAVEN BEACON MOSS NOVICE+B 1011*2, \
         Plain HAVEN BEACON PEAT NOVICE 2000*5, Plain WISP CHOIR PEAT WISP 0220*2, \
         Plain WITCH CHOIR WISP HUSK+r 0311*1, Relic BEACON WISP HUSK WISP+r 1021*2, \
         Relic HAVEN BEACON WISP NOVICE+r 2211*2, Relic PEAT BEACON PEAT MOSS+B 1020*6, \
         Relic PEAT MOSS CHOIR WITCH+r 1300*3, Relic WISP BEACON PEAT DOLL+B 1021*2, \
         Relic WISP BEACON WITCH HUSK 0211*2, Relic WITCH WITCH HAVEN WISP 2110*3, \
         Sacrifice BEACON HAVEN WISP WITCH 0300*1, Sacrifice BEACON HUSK PEAT LOOM 0110*3, \
         Sacrifice HAVEN NOVICE BEACON HUSK+r 3000*3, \
         Sacrifice NOVICE HAVEN WISP BEACON+r 2010*6, Sacrifice PEAT NOVICE BEACON WISP+B 2020*2",
    ),
    (
        6734,
        "DEAD tap",
        "Convoke BEACON WISP NOVICE BEACON+B 2011*6, Convoke BEACON WITCH PEAT PEAT+B 3001*10, \
         Convoke CHOIR MOSS WISP HUSK 0211*2, Convoke CHOIR WITCH WISP BEACON+B 1111*1, \
         Convoke HUSK WITCH BEACON NOVICE+r 0301*3, Convoke MOSS BEACON HUSK WISP 0021*7, \
         Convoke NOVICE BEACON WISP PEAT+r 0022*5, Convoke NOVICE CHOIR DOLL WISP+B 1202*2, \
         Convoke NOVICE WITCH LOOM DOLL 0211*5, Convoke PEAT BEACON BEACON DOLL 0101*4, \
         Convoke PEAT HAVEN WISP WITCH+B 3012*5, Convoke PEAT WISP LOOM PEAT+B 2021*4, \
         Convoke WISP BEACON MOSS MOSS 0121*6, Delve BEACON DOLL HUSK BEACON 0111*8, \
         Delve BEACON PEAT BEACON NOVICE+B 2001*8, Delve BEACON WISP PEAT DOLL+B 2102*6, \
         Delve CHOIR NOVICE WITCH BEACON 1102*2, Delve DOLL WITCH MOSS BEACON 0212*22, \
         Delve HAVEN NOVICE HUSK BEACON 1101*2, Delve HAVEN WITCH HUSK DOLL 2201*2, \
         Delve PEAT HAVEN DOLL HUSK+B 4001*2, Delve WISP HAVEN MOSS WISP+B 2031*6, \
         Plain BEACON BEACON DOLL WITCH+r 0110*2, Plain BEACON MOSS WITCH BEACON+r 0121*6, \
         Plain BEACON MOSS WITCH PEAT+B 1111*4, Plain HAVEN WITCH PEAT DOLL+r 3200*3, \
         Plain LOOM BEACON NOVICE WITCH 0200*7, Plain WITCH CHOIR WISP HUSK+r 0311*3, \
         Plain WITCH DOLL DOLL HAVEN+r 1200*1, Plain WITCH HAVEN HUSK HUSK 1200*1, \
         Relic BEACON WISP HUSK WISP+r 1021*3, Relic DOLL HAVEN BEACON PEAT+B 4000*1, \
         Relic HAVEN BEACON WISP NOVICE+r 2211*2, Relic WISP BEACON PEAT DOLL+B 1021*2, \
         Relic WISP BEACON WITCH HUSK 0211*9, Relic WITCH HAVEN PEAT WITCH+B 4000*1, \
         Relic WITCH WITCH HAVEN WISP 2110*4, Sacrifice BEACON HAVEN WISP WITCH 0300*1, \
         Sacrifice DOLL HAVEN WITCH DOLL+r 1201*1, Sacrifice NOVICE HUSK HAVEN WITCH 2200*2, \
         Sacrifice WITCH BEACON PEAT DOLL 1210*3, Sacrifice WITCH HAVEN PEAT DOLL+B 4000*1, \
         Sacrifice WITCH WISP HAVEN MOSS+B 3011*2",
    ),
    (
        6734,
        "DEAD tapping-source",
        "Convoke BEACON WISP NOVICE BEACON+B 2011*12, \
         Convoke BEACON WITCH BEACON BEACON+B 2001*18, Convoke BEACON WITCH PEAT PEAT+B 3001*6, \
         Convoke CHOIR WITCH WISP BEACON+B 1111*3, Convoke MOSS BEACON HUSK WISP 0021*2, \
         Convoke NOVICE WITCH LOOM DOLL 0211*3, Convoke PEAT BEACON BEACON DOLL 0101*12, \
         Convoke PEAT WISP LOOM PEAT+B 2021*8, Delve BEACON BEACON CHOIR HUSK 0011*10, \
         Delve BEACON LOOM WISP BEACON 0031*34, Delve BEACON PEAT BEACON NOVICE+B 2001*16, \
         Delve CHOIR NOVICE WITCH BEACON 1102*5, Delve DOLL BEACON CHOIR NOVICE 0101*4, \
         Delve LOOM BEACON MOSS WISP+B 1032*27, Delve MOSS MOSS BEACON HAVEN+B 0111*10, \
         Delve PEAT BEACON BEACON BEACON 2001*36, Delve WISP HUSK BEACON CHOIR+B 2011*4, \
         Plain BEACON BEACON DOLL WITCH+r 0110*2, Relic CHOIR MOSS DOLL WITCH+r 0210*2, \
         Relic DOLL HAVEN BEACON PEAT+B 4000*4, Relic HAVEN BEACON WISP NOVICE+r 2211*3, \
         Relic MOSS BEACON MOSS WITCH+B 1020*6, Relic PEAT MOSS CHOIR WITCH+r 1300*2, \
         Sacrifice BEACON HAVEN WISP WITCH 0300*1",
    ),
    (
        6406,
        "HIDDEN source",
        "Delve BEACON LOOM WISP BEACON 0031*1, Delve PEAT WISP WISP LOOM+B 1042*4",
    ),
    (
        6763,
        "STUCK window",
        "Convoke NOVICE BEACON WISP PEAT+r 0022*2",
    ),
    (
        6938,
        "STUCK window",
        "Relic BEACON HUSK WISP HAVEN 1110*4, Relic BEACON WISP HUSK WISP+r 1021*2, \
         Relic CHOIR HUSK WISP PEAT 1210*2, Relic CHOIR WITCH MOSS WITCH+B 1201*2, \
         Relic DOLL HAVEN BEACON PEAT+B 4000*1, Relic DOLL PEAT PEAT BEACON+B 2101*5, \
         Relic DOLL WITCH HAVEN PEAT+r 2301*4, Relic HAVEN BEACON NOVICE WITCH 2301*4, \
         Relic HAVEN BEACON WISP NOVICE+r 2211*2, Relic LOOM DOLL BEACON HUSK+B 0030*4, \
         Relic LOOM NOVICE MOSS WISP 0230*5, Relic MOSS BEACON MOSS WITCH+B 1020*2, \
         Relic MOSS HUSK LOOM PEAT+r 1111*4, Relic NOVICE BEACON HAVEN DOLL+r 0310*2, \
         Relic NOVICE HUSK BEACON MOSS+r 1210*5, Relic NOVICE MOSS WITCH HAVEN+B 2211*4, \
         Relic NOVICE WITCH LOOM HUSK+r 0411*4, Relic PEAT BEACON PEAT MOSS+B 1020*4, \
         Relic PEAT LOOM WISP MOSS+r 0131*6, Relic PEAT MOSS CHOIR WITCH+r 1300*1, \
         Relic WISP BEACON PEAT DOLL+B 1021*3, Relic WISP BEACON WISP MOSS+B 0130*10, \
         Relic WISP BEACON WITCH HUSK 0211*5, Relic WISP CHOIR NOVICE BEACON+r 0501*2, \
         Relic WISP HAVEN WISP NOVICE 2120*8, Relic WISP NOVICE MOSS HAVEN+B 2220*5, \
         Relic WISP PEAT BEACON BEACON+r 0310*7, Relic WISP WITCH NOVICE HAVEN+r 2501*5, \
         Relic WITCH BEACON HAVEN BEACON+B 3010*4, Relic WITCH HUSK LOOM WITCH+B 1021*4, \
         Relic WITCH WITCH HAVEN WISP 2110*2",
    ),
    (
        6406,
        "UNLISTED play",
        "Delve HAVEN BEACON WITCH MOSS+B 3101*1, Delve HAVEN WITCH NOVICE MOSS+r 2202*1, \
         Delve MOSS WISP PEAT BEACON+r 1031*1, Delve NOVICE WITCH HAVEN PEAT 3102*1",
    ),
    (
        6704,
        "UNLISTED play",
        "Convoke BEACON BEACON NOVICE WISP 0022*1, Convoke NOVICE BEACON HAVEN PEAT+B 2101*1, \
         Convoke NOVICE CHOIR DOLL NOVICE+B 0202*1, Convoke PEAT NOVICE CHOIR DOLL 1101*1, \
         Convoke PEAT WITCH NOVICE BEACON 2101*1, Convoke WISP DOLL CHOIR BEACON+B 2002*1, \
         Delve BEACON NOVICE DOLL BEACON+B 2101*1, Delve HUSK MOSS CHOIR NOVICE+r 0201*1, \
         Delve NOVICE DOLL LOOM NOVICE 0021*1, Plain BEACON PEAT MOSS NOVICE+B 3010*1, \
         Plain CHOIR NOVICE NOVICE HUSK+B 1100*1, Plain HAVEN NOVICE BEACON PEAT 2100*1, \
         Plain LOOM NOVICE PEAT BEACON+r 1020*1, Plain LOOM WITCH PEAT MOSS+B 1030*1, \
         Plain MOSS NOVICE DOLL LOOM+B 0031*1, Plain MOSS WITCH BEACON NOVICE 0121*1, \
         Plain NOVICE PEAT HUSK LOOM+r 0021*1, Plain WITCH HAVEN PEAT WITCH+r 3101*1, \
         Sacrifice BEACON MOSS CHOIR WISP 0220*1, Sacrifice CHOIR BEACON PEAT MOSS 0200*1, \
         Sacrifice CHOIR MOSS MOSS PEAT+B 2100*1, Sacrifice CHOIR MOSS PEAT PEAT+B 1210*1, \
         Sacrifice DOLL NOVICE CHOIR PEAT 1101*1, Sacrifice DOLL WITCH WITCH CHOIR 0400*1, \
         Sacrifice HAVEN BEACON WITCH MOSS+r 3000*1, Sacrifice HAVEN NOVICE PEAT MOSS+r 3010*1, \
         Sacrifice MOSS BEACON HAVEN DOLL+r 1101*1, Sacrifice MOSS LOOM NOVICE NOVICE+B 1021*1, \
         Sacrifice NOVICE CHOIR NOVICE WITCH+B 0200*1, Sacrifice NOVICE DOLL LOOM BEACON 0030*1, \
         Sacrifice PEAT BEACON NOVICE CHOIR+r 0201*1, \
         Sacrifice PEAT NOVICE BEACON WITCH+r 2200*1, Sacrifice WISP CHOIR BEACON PEAT+B 3001*1, \
         Sacrifice WITCH NOVICE LOOM PEAT+B 2011*1, Sacrifice WITCH WITCH BEACON LOOM+r 1000*1",
    ),
];
pub const THREE: &[(u32, &str, &str)] = &[
    (
        6840,
        "DEAD colour",
        "Convoke SLUICE HUSK BLOOM 0101*8, Convoke VAULT CAIRN SIEVE+B 1121*6, \
         Delve VAULT VAULT SIEVE 0101*8, Plain BEACON SLUICE BLOOM+r 4000*4, \
         Plain BEACON VAULT SIEVE+B 1101*7, Plain VAULT SLUICE CAIRN+B 1111*5",
    ),
    (
        6939,
        "DEAD convoke",
        "Convoke CAIRN WITCH KILN 0101*1, Convoke NOVICE HUSK SIEVE+r 0021*2, \
         Convoke WISP PEAT BLOOM+r 1111*2",
    ),
    (
        6939,
        "DEAD delve",
        "Delve GROVE TOMB LOOM+B 0212*2, Delve TOMB PRISM LEECH+B 3112*4",
    ),
    (
        6939,
        "DEAD help",
        "Convoke BLOOM SPIRE HUSK 1002*3, Convoke HUSK FEN VAULT+B 0121*2, \
         Convoke MOSS CENSER BLOOM+B 3101*2, Convoke PLINTH WISP WISP+r 0011*2, \
         Convoke PRISM FEN MOSS+B 2011*2, Convoke PRISM PLINTH WISP+B 0103*2, \
         Convoke PRISM WISP PLINTH+r 0003*4, Convoke SEED HAVEN BEACON+B 3021*2, \
         Convoke SPIRE PEAT TOMB 0203*2, Convoke WISP PEAT BLOOM+r 1111*5, \
         Convoke WITCH KILN DOLL 0301*3, Delve GROVE TOMB LOOM+B 0212*2, \
         Delve TOMB PRISM LEECH+B 3112*4, Delve TOMB SPIRE CAIRN 0102*2, \
         Delve VAULT VAULT SIEVE 0101*1",
    ),
    (6763, "DEAD play", "Convoke LOOM SEED NOVICE+r 0041*1"),
    (
        6938,
        "DEAD play",
        "Relic CENSER HUSK SIEVE+r 0020*1, Relic DOLL PLINTH PLINTH+B 0003*1, \
         Relic HUSK FEN SPIRE 0002*1, Relic MOSS SPIRE WISP 2011*1, \
         Relic NOVICE BEACON MOSS+B 0300*1, Relic NOVICE PRISM MOSS 0310*1, \
         Relic PEAT KILN PLINTH+r 1202*1",
    ),
    (
        6734,
        "DEAD sacrifice",
        "Delve DOLL BLOOM KILN 0211*2, Plain SEED SIEVE KILN+B 1130*1, \
         Relic PEAT SPIRE KILN 3000*1, Sacrifice MOSS KILN FEN+B 1020*1, \
         Sacrifice SPIRE HUSK MOSS+r 0011*1",
    ),
    (
        6939,
        "DEAD sacrificing-source",
        "Convoke MOSS CENSER BLOOM+B 3101*2, Convoke PLINTH WISP WISP+r 0011*4, \
         Convoke PRISM FEN MOSS+B 2011*2, Convoke SPIRE PEAT TOMB 0203*2, \
         Convoke VAULT CAIRN SIEVE+B 1121*5, Delve PLINTH MOSS CAIRN+B 2013*3, \
         Delve SIEVE CAIRN WITCH 2011*4, Plain MOSS SLUICE SPIRE+B 5000*1, \
         Plain SPIRE WITCH BLOOM+r 2310*2, Relic DOLL FEN VAULT 2000*1, \
         Relic PEAT SPIRE KILN 3000*1, Sacrifice MOSS KILN FEN+B 1020*3",
    ),
    (
        6939,
        "DEAD source",
        "Convoke LENS NOVICE SLUICE+r 1003*4, Delve BEACON WITCH PEAT+r 0012*3, \
         Delve NOVICE GROVE LOOM+B 0022*6, Delve PEAT BEACON GROVE+B 1102*6, \
         Delve SIEVE CAIRN WITCH 2011*2, Plain BEACON SIEVE SIEVE+B 1000*2, \
         Plain MOSS SLUICE SPIRE+B 5000*1, Plain SEED SIEVE KILN+B 1130*1, \
         Sacrifice BEACON SLUICE NOVICE+B 1011*2, \
         Sacrifice LOOM SLUICE WISP+r 2010*4, Sacrifice SIEVE SEED HUSK+B 1021*1, \
         Sacrifice WITCH TOMB LOOM+r 0010*1",
    ),
    (6734, "DEAD tap", "Delve BEACON WITCH PEAT+r 0012*1"),
    (
        6734,
        "DEAD tapping-source",
        "Relic HAVEN KILN BEACON 1000*1, Relic HUSK CHOIR WITCH+r 0201*1",
    ),
    (
        6763,
        "STUCK window",
        "Convoke LOOM SEED NOVICE+r 0041*2, Sacrifice LOOM SLUICE WISP+r 2010*2, \
         Sacrifice MOSS KILN FEN+B 1020*1",
    ),
    (
        6938,
        "STUCK window",
        "Relic CENSER HUSK SIEVE+r 0020*5, Relic DOLL PLINTH PLINTH+B 0003*1, \
         Relic HUSK FEN SPIRE 0002*2, Relic MOSS SPIRE WISP 2011*1, \
         Relic NOVICE BEACON MOSS+B 0300*2, Relic NOVICE PRISM MOSS 0310*2, \
         Relic PEAT KILN PLINTH+r 1202*1",
    ),
    (
        6406,
        "UNLISTED play",
        "Delve BEACON PLINTH CHOIR+r 0003*1, Delve CAIRN NOVICE HAVEN+B 3001*1, \
         Delve CENSER BLOOM KILN+r 1021*1, Delve KILN CENSER TOMB 0302*1, \
         Delve LENS CENSER KILN 0202*1, Delve PLINTH DOLL SIEVE+r 0022*1, \
         Delve PLINTH NOVICE VAULT 0023*1, Delve SLUICE CHOIR WITCH+r 1202*1, \
         Delve TOMB WITCH HAVEN+B 3102*1, Delve WITCH CHOIR TOMB 0302*1",
    ),
    (
        6704,
        "UNLISTED play",
        "Convoke CENSER MOSS VAULT+r 3001*1, Convoke CHOIR PEAT WISP 0201*1, \
         Plain CENSER KILN VAULT 1210*1, Plain CHOIR WITCH MOSS+B 1100*1, \
         Plain KILN HAVEN LOOM+r 1000*1, Plain KILN SEED SEED+B 0060*1, \
         Plain LENS CENSER KILN 0101*1, Plain TOMB BLOOM CENSER+r 1210*1, \
         Plain VAULT HUSK SPIRE+r 1201*1, Sacrifice HAVEN NOVICE BLOOM 3000*1, \
         Sacrifice WITCH TOMB SIEVE+r 0130*1",
    ),
];
