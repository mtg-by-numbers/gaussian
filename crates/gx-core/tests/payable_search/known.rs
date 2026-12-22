//! What the listing answers wrongly today (`payable_search`, #6704): a board, and each cost with how
//! many of its questions (slot orders, flexible sources off and on) are answered wrongly. A cost is
//! its black, red, green and generic pips, one digit each; `!` is listed and cannot be paid, without
//! it can be paid and is not listed. Rows are only deleted, or their numbers lowered.

pub const PAIRS: &[(&str, &str)] = &[
    ("Convoke CENSER KILN", "0002*2 0100*2 0101*2 0200*2 1000*2"),
    ("Convoke HAVEN WITCH", "1000*4 1001*4 2000*4"),
    ("Convoke KILN SEED", "0010*2 0011*2 0030*2 0031*4 0100*2 0101*2 0200*2"),
    ("Convoke MOSS HAVEN", "0002*4 1000*4 1001*4 2000*4"),
    ("Convoke PEAT HAVEN", "0002*4 1001*4 2000*4"),
    ("Convoke PLINTH KILN", "0100*2 0101*2 0200*2"),
    ("Convoke SEED CAIRN", "0010*2 0030*2 1000*2 2000*2"),
    ("Convoke SPIRE WISP", "0010*2 0011*2 1000*2 1001*2 2000*2"),
    ("Convoke WITCH WITCH", "0003*2 0102*2 0201*2"),
    ("Plain CENSER KILN", "0100*2 0200*2 1000*2"),
    ("Plain HAVEN WITCH", "1000*4 2000*4"),
    ("Plain KILN SEED", "0010*2 0030*2 0100*2 0200*2"),
    ("Plain MOSS HAVEN", "1000*4 2000*4"),
    ("Plain PEAT HAVEN", "1001*4 2000*4"),
    ("Plain PLINTH KILN", "0100*2 0200*2"),
    ("Plain SEED CAIRN", "0010*2 0030*2 1000*2 2000*2"),
    ("Plain SPIRE WISP", "0010*2 0011*2 1000*2 1001*2 2000*2"),
    ("Sacrifice CENSER KILN", "0100*2 0200*2"),
    ("Sacrifice HAVEN WITCH", "1000*4 2000*4"),
    ("Sacrifice KILN SEED", "0010*2 0030*2 0100*2 0200*2"),
    ("Sacrifice MOSS HAVEN", "1000*4 2000*4"),
    ("Sacrifice PEAT HAVEN", "1001*4 2000*4"),
    ("Sacrifice PLINTH KILN", "0100*2 0200*2"),
];
pub const THREES: &[(&str, &str)] = &[
    ("Convoke HUSK KILN LOOM", "0020*12"),
    ("Convoke PEAT WITCH WITCH", "0004*6 0103*6 0202*6 1003*6 1102*6 1201*6"),
    ("Convoke PLINTH CENSER KILN", "0202*6 1000*6 1001*6 1002*6 1100*6 1200*6"),
    ("Convoke PLINTH CENSER WISP", "0002*6 1000*6"),
    ("Convoke PLINTH PEAT HAVEN", "1003*12 2000*12 2001*12 2002*12"),
    ("Convoke SEED CAIRN FEN", "0010*6 0030*6 1000*6 2000*6"),
    ("Convoke SEED HAVEN WITCH", "1000*12 1001*12 1030*12 1031*12 2000*12 2001*12 2010*12 2030*12"),
    ("Convoke SEED SEED CAIRN", "0040*4 0060*4 1000*2 1030*2 2000*2 2001*2 2010*2 2030*2"),
    ("Convoke SPIRE WISP HAVEN", "0010*6 0011*6 0012*6 1010*6 1011*6 2010*6 2011*6 3000*6 3001*6 4000*6"),
    ("Convoke SPIRE WISP LENS", "0010*6 0011*6 0012*6 1000*6 1001*6 1002*6 2000*6 2001*6"),
    ("Plain HUSK KILN LOOM", "0020*12"),
    ("Plain PLINTH CENSER KILN", "0202*6 1000*6 1001*6 1002*6 1100*6 1200*6"),
    ("Plain PLINTH CENSER WISP", "0002*6 1000*6"),
    ("Plain PLINTH PEAT HAVEN", "1003*12 2000*12 2001*12 2002*12"),
    ("Plain SEED CAIRN FEN", "0010*6 0030*6 1000*6 2000*6"),
    ("Plain SEED HAVEN WITCH", "1000*12 1030*12 2000*12 2001*12 2010*12 2030*12"),
    ("Plain SEED SEED CAIRN", "0040*4 0060*4 1000*2 1030*2 2000*2 2001*2 2010*2 2030*2"),
    ("Plain SPIRE WISP HAVEN", "0010*6 0011*6 0012*6 1010*6 1011*6 2010*6 2011*6 3000*6 3001*6 4000*6"),
    ("Plain SPIRE WISP LENS", "0010*6 0011*6 0012*6 1000*6 1001*6 1002*6 2000*6 2001*6"),
    ("Sacrifice HUSK KILN LOOM", "0020*12"),
    ("Sacrifice PLINTH PEAT HAVEN", "0002*12 1001*12 2000*12"),
    ("Sacrifice SEED HAVEN WITCH", "1000*12 1030*12 2000*12 2001*12 2010*12 2030*12"),
];

/// By spell and direction, for the larger search.
pub const LARGER: &[(&str, &str, u32)] = &[
    ("Convoke", "not listed", 6612),
    ("Plain", "not listed", 5092),
    ("Sacrifice", "not listed", 3900),
];
