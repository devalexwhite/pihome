use cairo::Context;
use std::time::Duration;

type Result = std::result::Result<(), cairo::Error>;

pub fn ink(c: &Context, shade: f64) {
    c.set_source_rgb(shade, shade, shade);
}

fn pixels(c: &Context, x: i32, y: i32, size: i32, rows: &[&str]) -> Result {
    for (row, line) in rows.iter().enumerate() {
        for (col, ch) in line.bytes().enumerate() {
            if ch == b'#' {
                c.rectangle(
                    (x + size * col as i32).into(),
                    (y + size * row as i32).into(),
                    size.into(),
                    size.into(),
                );
            }
        }
    }
    c.fill()
}

pub fn suit(c: &Context, suit: usize, x: i32, y: i32, size: i32) -> Result {
    let rows = match suit {
        0 => [
            "....###....",
            "...#####...",
            "...#####...",
            "....###....",
            ".###.#.###.",
            "###########",
            "###########",
            "###########",
            ".###.#.###.",
            "....###....",
            "...#####...",
        ],
        1 => [
            ".....#.....",
            "....###....",
            "...#####...",
            "..#######..",
            ".#########.",
            "###########",
            ".#########.",
            "..#######..",
            "...#####...",
            "....###....",
            ".....#.....",
        ],
        2 => [
            ".###...###.",
            "#####.#####",
            "###########",
            "###########",
            "###########",
            ".#########.",
            "..#######..",
            "...#####...",
            "....###....",
            ".....#.....",
            "...........",
        ],
        _ => [
            ".....#.....",
            "....###....",
            "...#####...",
            "..#######..",
            ".#########.",
            "###########",
            "###########",
            "####.#.####",
            ".##..#..##.",
            "....###....",
            "...#####...",
        ],
    };
    pixels(c, x - 11 * size / 2, y - 11 * size / 2, size, &rows)
}

// Three little court portraits. The jack wears a feather, the queen a
// pointed diadem and the king a square crown and a handlebar moustache.
#[rustfmt::skip]
pub fn court(c: &Context, rank: u8, x: i32, y: i32) -> Result {
    let rows = match rank {
        11 => [
            "..........###",".........###.","....#####.#..","..##########.",".############",
            ".##.......##.",".##..#..#.##.","..#..#..#..#.","..#.......#..","...##..#.#...",
            "....#...#....","..##.###.##..",".###..#..###.","####.#.#.####"],
        12 => [
            "......#......","..#..###..#..","..#########..","..#..#.#..#..",".###########.",
            ".##.......##.",".##.#...#.##.","##..#...#..##","##.........##","#.#...##..#.#",
            "##.#.....#.##",".##.#####.##.","..##..#..##..",".####...####."],
        _ => [
            ".##..###..##.",".###########.",".#..#####..#.",".###########.",".##.......##.",
            ".##.#...#.##.",".##.#...#.##.",".#...###...#.","#.#########.#","####..#..####",
            "..##.###.##..","...#######...","....#####....","......#......"],
    };
    pixels(c, x - 13, y - 14, 2, &rows)
}

fn block(c: &Context, x: i32, y: i32, w: i32, h: i32) -> Result {
    c.rectangle(x.into(), y.into(), w.into(), h.into());
    c.fill()
}

// Clover watches the picked column, ducks into the hat on a miss and
// bounces out of it when a card lands.
pub fn clover(
    c: &Context,
    now: Duration,
    gaze: i32,
    jump: i32,
    sad: bool,
    happy: bool,
    menu: bool,
) -> Result {
    c.save()?;
    c.translate(188., 4.);
    c.scale(2., 2.);
    c.save()?;
    c.translate(0., (if sad { 3 } else { -jump }).into());
    ink(c, 0.);
    for (x, y) in [
        (9, 2),
        (
            18,
            if (now.as_millis() / 800) % 3 == 0 {
                3
            } else {
                1
            },
        ),
    ] {
        block(c, x + 1, y, 4, 12 - y)?;
        block(c, x, y + 1, 6, 11 - y)?;
        ink(c, 1.);
        block(c, x + 1, y + 1, 4, 11 - y)?;
        ink(c, 0.);
        block(c, x + 3, y + 3, 1, 6)?;
    }
    block(c, 8, 10, 16, 11)?;
    block(c, 6, 12, 20, 8)?;
    block(c, 5, 14, 22, 5)?;
    ink(c, 1.);
    block(c, 9, 11, 14, 10)?;
    block(c, 7, 13, 18, 7)?;
    block(c, 6, 15, 20, 4)?;
    ink(c, 0.);
    for x in [11, 21] {
        if happy || menu {
            block(c, x - 1, 14, 2, 1)?;
            block(c, x - 2, 15, 1, 1)?;
            block(c, x + 1, 15, 1, 1)?;
        } else if now.as_millis() % 3700 < 150 || sad {
            block(c, x - 2, 15, 4, 1)?;
        } else {
            block(c, x - 1 + gaze, 14, 2, 3)?;
        }
    }
    block(c, 15, 16, 2, 2)?;
    block(c, 13, 18, 2, 1)?;
    block(c, 17, 18, 2, 1)?;
    for x in [2, 26] {
        block(c, x, 16, 4, 1)?;
        block(c, x, 18, 4, 1)?;
    }
    c.restore()?;
    ink(c, 0.);
    block(c, 3, 20, 26, 3)?;
    block(c, 7, 23, 18, 7)?;
    block(c, 8, 30, 16, 1)?;
    ink(c, 1.);
    block(c, 7, 24, 18, 1)?;
    for x in [8, 20] {
        ink(c, 0.);
        block(c, x - 1, 19, 6, 4)?;
        ink(c, 1.);
        block(c, x, 20, 4, 2)?;
    }
    pixels(c, 14, 23, 1, &[".##.", "####", "####", ".##."])?;
    ink(c, 0.);
    if happy {
        for (x, y) in [(1, 7), (26, 4)] {
            block(c, x + 2, y, 1, 5)?;
            block(c, x, y + 2, 5, 1)?;
        }
    } else {
        for x in [25, 28, 31] {
            block(c, x, 1, 2, 2)?;
        }
    }
    c.restore()
}

pub fn icon(c: &Context) -> Result {
    c.save()?;
    c.translate(24., 24.);
    for (angle, x, y, s) in [(-0.28, -20, -17, 2), (0.17, -9, -19, 3)] {
        c.save()?;
        c.rotate(angle);
        ink(c, 0.);
        block(c, x, y, 26, 36)?;
        ink(c, 1.);
        block(c, x + 2, y + 2, 22, 32)?;
        ink(c, 0.);
        suit(c, s, x + 13, y + 18, 1)?;
        block(c, x + 4, y + 4, 3, 3)?;
        block(c, x + 19, y + 29, 3, 3)?;
        c.restore()?;
    }
    c.restore()
}
