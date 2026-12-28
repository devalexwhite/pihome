use super::{Color, Mood, Piece};
use cairo::Context;
use std::time::Duration;

type Result = std::result::Result<(), cairo::Error>;

// Each figure sits on the same baseline. # is the silhouette, o the body,
// and + the contrasting face and trim. The two armies share the same cuts.
const PAWN: &[&str] = &[
    "     ####",
    "   ##oooo##",
    "  #oooooooo#",
    "  #oooooooo#",
    " #ooo+oo+ooo#",
    " #ooo+oo+ooo#",
    "  #oooooooo#",
    "   ##oooo##",
    "    #oooo#",
    "   #oooooo#",
    "  #oooooooo#",
    "  #++++++++#",
    " #oooooooooo#",
    " #oooooooooo#",
    " ############",
];
const ROOK: &[&str] = &[
    " ####  ####  ####",
    " #oo#  #oo#  #oo#",
    " #oo####oo####oo#",
    " #oooooooooooooo#",
    " #oooooooooooooo#",
    "  #oo++++++++oo#",
    "   #oooooooooo#",
    "   #oo++oo++oo#",
    "   #oo++oo++oo#",
    "   #oooooooooo#",
    "   #oooooooooo#",
    "   #oooooooooo#",
    "  #oooooooooooo#",
    "  #++++++++++++#",
    " #oooooooooooooo#",
    " #oooooooooooooo#",
    " ################",
];
const KNIGHT: &[&str] = &[
    "      ##",
    "      #o#",
    "     ##oo#####",
    "    #ooooooo++#",
    "   #ooooooooo++#",
    "   #oo++oooooo+#",
    "  #ooo++oooooo++#",
    " #oooooooo+oooo+#",
    "#ooooooooo+oooo+#",
    "#o+oooooo+ooooo+#",
    "#ooooo+++oooooo+#",
    " #ooo# #ooooooo+#",
    "  ### #oooooooo+#",
    "     #oooooooooo#",
    "    #ooooooooooo#",
    "   #++++++++++++#",
    "  #oooooooooooooo#",
    "  #oooooooooooooo#",
    "  ################",
];
const BISHOP: &[&str] = &[
    "      ####",
    "      #oo#",
    "      ####",
    "     #oooo#",
    "    #oooo+o#",
    "   #oooo+ooo#",
    "  #oooo+ooooo#",
    "  #oooooooooo#",
    "  #oo++oo++oo#",
    "  #oo++oo++oo#",
    "   #oooooooo#",
    "    #++++++#",
    "    #oooooo#",
    "   #oooooooo#",
    "  #oooooooooo#",
    "  #++++++++++#",
    " #oooooooooooo#",
    " #oooooooooooo#",
    " ##############",
];
const QUEEN: &[&str] = &[
    "        ##",
    "       #oo#",
    " ##    #oo#    ##",
    "#oo#   #oo#   #oo#",
    " #oo# #oooo# #oo#",
    " #ooo#oooooo#ooo#",
    "  #oooooooooooo#",
    "  #o++++++++++o#",
    "  #oooooooooooo#",
    "  #oo++oooo++oo#",
    "  #ooo+oooo+ooo#",
    "   #oooooooooo#",
    "    #oooooooo#",
    "    #oooooooo#",
    "   #oooooooooo#",
    "  #oooooooooooo#",
    "  #++++++++++++#",
    " #oooooooooooooo#",
    " #oooooooooooooo#",
    " ################",
];
const KING: &[&str] = &[
    "        ##",
    "      ######",
    "      ######",
    "        ##",
    "   #####  #####",
    "  #ooooo##ooooo#",
    " #oooooooooooooo#",
    " #oooooooooooooo#",
    "  #o++++++++++o#",
    "  #oooooooooooo#",
    "  #oo++oooo++oo#",
    "  #oo++oooo++oo#",
    "   #oooo++oooo#",
    "   #oo++oo++oo#",
    "   #o+oooooo+o#",
    "   #oooooooooo#",
    "  #oooooooooooo#",
    "  #++++++++++++#",
    " #oooooooooooooo#",
    " #oooooooooooooo#",
    " ################",
];

pub(super) fn piece(c: &Context, kind: Piece, side: Color, x: f64, y: f64, scale: f64) -> Result {
    let (rows, w) = match kind {
        Piece::Pawn => (PAWN, 14),
        Piece::Rook => (ROOK, 18),
        Piece::Knight => (KNIGHT, 18),
        Piece::Bishop => (BISHOP, 16),
        Piece::Queen => (QUEEN, 18),
        Piece::King => (KING, 18),
    };
    c.save()?;
    c.translate(x.round(), y.round());
    c.scale(scale, scale);
    c.translate(-(w as f64) / 2., 10. - rows.len() as f64);
    c.set_antialias(cairo::Antialias::None);
    for white in [false, true] {
        for (row, line) in rows.iter().enumerate() {
            for (col, pixel) in line.bytes().enumerate() {
                let light = match pixel {
                    b'#' => false,
                    b'o' => side == Color::White,
                    b'+' => side == Color::Black,
                    _ => continue,
                };
                if light == white {
                    // Close the diagonal seams of the white pieces at 1x.
                    let pad = if pixel == b'#' && side == Color::White {
                        0.4
                    } else {
                        0.
                    };
                    c.rectangle(
                        col as f64 - pad,
                        row as f64 - pad,
                        1. + 2. * pad,
                        1. + 2. * pad,
                    );
                }
            }
        }
        let v = if white { 1. } else { 0. };
        c.set_source_rgb(v, v, v);
        c.fill()?;
    }
    c.restore()
}

pub fn icon(c: &Context) -> Result {
    // A white keyline keeps the knight visible over the night landscape.
    c.set_source_rgb(1., 1., 1.);
    for (y, row) in KNIGHT.iter().enumerate() {
        let start = row.len() - row.trim_start().len();
        c.rectangle(
            4. + start as f64 * 2.,
            4. + y as f64 * 2.,
            (row.len() - start) as f64 * 2. + 4.,
            6.,
        );
    }
    c.fill()?;
    piece(c, Piece::Knight, Color::Black, 24., 24., 2.)
}

fn pixels(c: &Context, value: f64, rects: &[(i32, i32, i32, i32)]) -> Result {
    c.set_source_rgb(value, value, value);
    for &(x, y, w, h) in rects {
        c.rectangle(x.into(), y.into(), w.into(), h.into());
    }
    c.fill()
}

// Pip, a little black cat with a floating crown. All poses share a three-pixel grid.
pub(super) fn pip(c: &Context, mood: Mood, now: Duration) -> Result {
    use Mood::*;
    let beat = (now.as_millis() / 100) as i32;
    let blink = beat % 37 < 2;
    let bounce = match mood {
        Excited => [0, 1, 2, 3, 2, 1][(beat % 6) as usize],
        Moving => 2,
        _ => i32::from(beat % 28 < 10),
    };
    c.save()?;
    c.scale(3., 3.);
    // Curled tail, body and tucked paws.
    let wave = i32::from(beat % 14 < 7);
    pixels(
        c,
        0.,
        &[
            (21, 24, 7, 3),
            (26, 21, 3, 5),
            (27, 17 + wave, 3, 6),
            (25, 16 + wave, 4, 3),
            (8, 19, 16, 8),
            (7, 23, 18, 5),
            (6, 26, 8, 3),
            (16, 26, 9, 3),
        ],
    )?;
    pixels(
        c,
        1.,
        &[
            (9, 27, 1, 2),
            (11, 27, 1, 2),
            (18, 27, 1, 2),
            (20, 27, 1, 2),
            (13, 22, 4, 2),
            (14, 24, 2, 1),
        ],
    )?;
    c.translate(if mood == Moving { -2. } else { 0. }, -f64::from(bounce));
    pixels(
        c,
        0.,
        &[
            (5, 8, 3, 7),
            (8, 10, 2, 4),
            (10, 12, 2, 2),
            (21, 8, 3, 7),
            (19, 10, 2, 4),
            (5, 13, 19, 8),
            (4, 15, 21, 5),
            (7, 12, 15, 10),
            (9, 21, 11, 2),
            (1, 16, 4, 1),
            (0, 19, 5, 1),
            (24, 16, 4, 1),
            (24, 19, 5, 1),
        ],
    )?;
    pixels(
        c,
        1.,
        &[(6, 10, 1, 3), (7, 12, 1, 1), (22, 10, 1, 3), (21, 12, 1, 1)],
    )?;
    if mood == Excited {
        pixels(
            c,
            1.,
            &[
                (8, 16, 1, 2),
                (9, 15, 2, 1),
                (11, 16, 1, 2),
                (17, 16, 1, 2),
                (18, 15, 2, 1),
                (20, 16, 1, 2),
                (13, 18, 3, 2),
                (14, 20, 1, 1),
            ],
        )?;
        pixels(
            c,
            0.,
            &[(1, 9, 3, 1), (2, 8, 1, 3), (26, 6, 5, 1), (28, 4, 1, 5)],
        )?;
    } else {
        for x in [8, 17] {
            if blink || mood == Focused {
                pixels(
                    c,
                    1.,
                    &[(x, 17, 4, 1), (x + if x == 8 { 0 } else { 3 }, 16, 1, 1)],
                )?;
            } else {
                pixels(c, 1., &[(x, 15, 4, 4)])?;
                let gaze = if mood == Thinking { beat % 3 } else { 0 };
                pixels(
                    c,
                    0.,
                    &[(x + gaze, if mood == Thinking { 15 } else { 16 }, 2, 3)],
                )?;
            }
        }
        if mood == Concerned {
            pixels(
                c,
                1.,
                &[
                    (13, 19, 3, 1),
                    (12, 20, 1, 1),
                    (16, 20, 1, 1),
                    (8, 14, 2, 1),
                    (19, 14, 2, 1),
                ],
            )?;
            pixels(c, 0., &[(27, 10, 1, 2), (26, 12, 3, 3)])?;
        } else {
            pixels(c, 1., &[(14, 18, 1, 1), (12, 19, 2, 1), (15, 19, 2, 1)])?;
        }
    }
    if mood == Moving {
        pixels(c, 0., &[(3, 22, 8, 3), (0, 21, 5, 4)])?;
        pixels(c, 1., &[(1, 22, 1, 2)])?;
    }
    if mood == Thinking {
        for i in 0..=beat % 3 {
            pixels(c, 0., &[(22 + 3 * i, 5 - i, 2, 2)])?;
        }
    }
    c.translate(0., f64::from(wave));
    pixels(
        c,
        0.,
        &[
            (10, 4, 1, 4),
            (11, 5, 1, 3),
            (12, 6, 5, 2),
            (13, 4, 3, 4),
            (14, 3, 1, 2),
            (17, 5, 1, 3),
            (18, 4, 1, 4),
            (10, 9, 9, 1),
        ],
    )?;
    c.restore()
}
