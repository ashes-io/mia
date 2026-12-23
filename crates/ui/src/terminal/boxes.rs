//! Box-drawing and block characters as shapes. Drawn by a font they leave gaps between cells;
//! drawn here they fill their cell to the edge, so frames and bars join.

/// A piece of a character, in device pixels from the top left of its cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    /// From `x.0` to `x.1` and from `y.0` to `y.1`.
    Fill {
        x: (i32, i32),
        y: (i32, i32),
        opacity: f32,
    },
    /// A line with the thickness of a light stroke. `bend` is the corner that it rounds off.
    Stroke {
        from: (f32, f32),
        bend: Option<(f32, f32)>,
        to: (f32, f32),
    },
}

/// The strokes from the middle of U+2500 to U+257F to the left, right, up and down, one digit
/// each: 1 is light, 2 is heavy and 3 is double. Dashes, arcs and diagonals are 0.
#[rustfmt::skip]
const ARMS: [u16; 128] = [
    0x1100, 0x2200, 0x0011, 0x0022, 0x0000, 0x0000, 0x0000, 0x0000, // ─━│┃┄┅┆┇
    0x0000, 0x0000, 0x0000, 0x0000, 0x0101, 0x0201, 0x0102, 0x0202, // ┈┉┊┋┌┍┎┏
    0x1001, 0x2001, 0x1002, 0x2002, 0x0110, 0x0210, 0x0120, 0x0220, // ┐┑┒┓└┕┖┗
    0x1010, 0x2010, 0x1020, 0x2020, 0x0111, 0x0211, 0x0121, 0x0112, // ┘┙┚┛├┝┞┟
    0x0122, 0x0221, 0x0212, 0x0222, 0x1011, 0x2011, 0x1021, 0x1012, // ┠┡┢┣┤┥┦┧
    0x1022, 0x2021, 0x2012, 0x2022, 0x1101, 0x2101, 0x1201, 0x2201, // ┨┩┪┫┬┭┮┯
    0x1102, 0x2102, 0x1202, 0x2202, 0x1110, 0x2110, 0x1210, 0x2210, // ┰┱┲┳┴┵┶┷
    0x1120, 0x2120, 0x1220, 0x2220, 0x1111, 0x2111, 0x1211, 0x2211, // ┸┹┺┻┼┽┾┿
    0x1121, 0x1112, 0x1122, 0x2121, 0x1221, 0x2112, 0x1212, 0x2221, // ╀╁╂╃╄╅╆╇
    0x2212, 0x2122, 0x1222, 0x2222, 0x0000, 0x0000, 0x0000, 0x0000, // ╈╉╊╋╌╍╎╏
    0x3300, 0x0033, 0x0301, 0x0103, 0x0303, 0x3001, 0x1003, 0x3003, // ═║╒╓╔╕╖╗
    0x0310, 0x0130, 0x0330, 0x3010, 0x1030, 0x3030, 0x0311, 0x0133, // ╘╙╚╛╜╝╞╟
    0x0333, 0x3011, 0x1033, 0x3033, 0x3301, 0x1103, 0x3303, 0x3310, // ╠╡╢╣╤╥╦╧
    0x1130, 0x3330, 0x3311, 0x1133, 0x3333, 0x0000, 0x0000, 0x0000, // ╨╩╪╫╬╭╮╯
    0x0000, 0x0000, 0x0000, 0x0000, 0x1000, 0x0010, 0x0100, 0x0001, // ╰╱╲╳╴╵╶╷
    0x2000, 0x0020, 0x0200, 0x0002, 0x1200, 0x0012, 0x2100, 0x0021, // ╸╹╺╻╼╽╾╿
];

const DOUBLE: u16 = 3;

/// The size of a cell and of a light stroke in it.
#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub width: i32,
    pub height: i32,
    pub light: i32,
}

/// The parts of a character in a cell, or `None` if it is an ordinary one for the font.
pub(super) fn parts(character: char, grid: Grid) -> Option<Vec<Part>> {
    let Grid {
        width,
        height,
        light,
    } = grid;
    let mut parts = Vec::new();
    let mut fill = |x, y| parts.push(Part::Fill { x, y, opacity: 1. });
    let eighths = |length: i32, count: u32| (length * count as i32 + 4) / 8;
    let code = u32::from(character);
    match character {
        '┄' | '┅' | '┈' | '┉' | '╌' | '╍' => {
            let y = middle(height, light * weight_of_dash(code));
            dashes(code, width).for_each(|x| fill(x, y));
        }
        '┆' | '┇' | '┊' | '┋' | '╎' | '╏' => {
            let x = middle(width, light * weight_of_dash(code));
            dashes(code, height).for_each(|y| fill(x, y));
        }
        '╭' | '╮' | '╯' | '╰' => return Some(arc(character, grid)),
        '╱' | '╲' | '╳' => {
            let (right, bottom) = (width as f32, height as f32);
            let rising = Part::Stroke {
                from: (0., bottom),
                bend: None,
                to: (right, 0.),
            };
            let falling = Part::Stroke {
                from: (0., 0.),
                bend: None,
                to: (right, bottom),
            };
            return Some(match character {
                '╱' => vec![rising],
                '╲' => vec![falling],
                _ => vec![rising, falling],
            });
        }
        '\u{2500}'..='\u{257f}' => {
            let arms = ARMS[(code - 0x2500) as usize];
            let [left, right, up, down] = [12, 8, 4, 0].map(|digit| arms >> digit & 0xf);
            let across = Crossing {
                before: up,
                after: down,
                light,
            };
            across.arms(left, right, width, height, &mut fill);
            let across = Crossing {
                before: left,
                after: right,
                light,
            };
            across.arms(up, down, height, width, |along, side| fill(side, along));
        }
        '▀' => fill((0, width), (0, eighths(height, 4))),
        '▁'..='█' => fill(
            (0, width),
            (height - eighths(height, code - 0x2580), height),
        ),
        '▉'..='▏' => fill((0, eighths(width, 0x2590 - code)), (0, height)),
        '▐' => fill((eighths(width, 4), width), (0, height)),
        '░'..='▓' => {
            let opacity = (code - 0x2590) as f32 / 4.;
            return Some(vec![Part::Fill {
                x: (0, width),
                y: (0, height),
                opacity,
            }]);
        }
        '▔' => fill((0, width), (0, eighths(height, 1))),
        '▕' => fill((width - eighths(width, 1), width), (0, height)),
        '▖'..='▟' => {
            // Upper left, upper right, lower left, lower right.
            let quadrants = [
                0b0010, 0b0001, 0b1000, 0b1011, 0b1001, 0b1110, 0b1101, 0b0100, 0b0110, 0b0111,
            ][(code - 0x2596) as usize];
            let (x, y) = (eighths(width, 4), eighths(height, 4));
            for (quadrant, x, y) in [
                (0b1000, (0, x), (0, y)),
                (0b0100, (x, width), (0, y)),
                (0b0010, (0, x), (y, height)),
                (0b0001, (x, width), (y, height)),
            ] {
                if quadrants & quadrant != 0 {
                    fill(x, y);
                }
            }
        }
        _ => return None,
    }
    Some(parts)
}

/// Where a stroke of a certain thickness lies in the middle of a length.
fn middle(length: i32, thickness: i32) -> (i32, i32) {
    let start = (length - thickness) / 2;
    (start, start + thickness)
}

/// Light and heavy dashes take turns.
fn weight_of_dash(code: u32) -> i32 {
    1 + (code % 2) as i32
}

fn dashes(code: u32, length: i32) -> impl Iterator<Item = (i32, i32)> {
    let count = match code {
        0x2504..=0x2507 => 3,
        0x2508..=0x250b => 4,
        _ => 2,
    };
    let gap = (length / count / 3).max(1);
    (0..count).map(move |dash| {
        (
            length * dash / count + gap / 2,
            length * (dash + 1) / count - (gap - gap / 2),
        )
    })
}

/// Straight up to the bend, so that the ends meet the strokes in the next cells.
fn arc(character: char, grid: Grid) -> Vec<Part> {
    let Grid {
        width,
        height,
        light,
    } = grid;
    let (column, row) = (middle(width, light), middle(height, light));
    let centre = |(start, end): (i32, i32)| (start + end) as f32 / 2.;
    let (x, y) = (centre(column), centre(row));
    let radius = width.min(height) / 2;
    let below = matches!(character, '╭' | '╮');
    let right = matches!(character, '╭' | '╰');
    let (tip, rest) = if below {
        (row.0 + radius, (row.0 + radius, height))
    } else {
        (row.1 - radius, (0, row.1 - radius))
    };
    let side = if right { width } else { 0 };
    vec![
        Part::Fill {
            x: column,
            y: rest,
            opacity: 1.,
        },
        Part::Stroke {
            from: (x, tip as f32),
            bend: Some((x, y)),
            to: (side as f32, y),
        },
    ]
}

/// The strokes that two opposite arms run into: `before` and `after` them.
/// For arms to the left and right these are the ones up and down, and the other way round.
struct Crossing {
    before: u16,
    after: u16,
    light: i32,
}

impl Crossing {
    fn thickness(&self, weight: u16) -> i32 {
        if weight == 2 {
            2 * self.light
        } else {
            self.light
        }
    }

    /// Fills the arms towards the start and the end of `length`, in the middle of `breadth`.
    fn arms(
        &self,
        first: u16,
        second: u16,
        length: i32,
        breadth: i32,
        mut fill: impl FnMut((i32, i32), (i32, i32)),
    ) {
        for (weight, opposite, forward) in [(first, second, false), (second, first, true)] {
            let mut arm = |joint: (i32, i32), side| {
                fill(
                    if forward {
                        (joint.0, length)
                    } else {
                        (0, joint.1)
                    },
                    side,
                );
            };
            match weight {
                0 => {}
                DOUBLE => {
                    let (start, end) = middle(breadth, self.light);
                    let near = self.line_joint(self.before, self.after, length, forward);
                    arm(near, (start - self.light, end - self.light));
                    let near = self.line_joint(self.after, self.before, length, forward);
                    arm(near, (start + self.light, end + self.light));
                }
                _ => {
                    let joint = self.single_joint(opposite > 0, length, forward);
                    arm(joint, middle(breadth, self.thickness(weight)));
                }
            }
        }
    }

    /// Where one line of a double arm meets the crossing: the nearest line on its own side,
    /// or else the farthest one on the other side, around which it turns.
    fn line_joint(&self, own: u16, other: u16, length: i32, forward: bool) -> (i32, i32) {
        let (start, end) = middle(length, self.light);
        let outwards = if forward { self.light } else { -self.light };
        match (own, other) {
            (DOUBLE, _) => (start + outwards, end + outwards),
            (0, DOUBLE) => (start - outwards, end - outwards),
            _ => middle(length, self.thickness(own.max(other))),
        }
    }

    /// Where a single arm meets the crossing: it goes through if there is one opposite, and
    /// stops at a double line otherwise.
    fn single_joint(&self, goes_on: bool, length: i32, forward: bool) -> (i32, i32) {
        let (start, end) = middle(length, self.light);
        let outwards = if forward { self.light } else { -self.light };
        match (self.before, self.after) {
            (DOUBLE, _) | (_, DOUBLE) if goes_on => (start, end),
            (DOUBLE, DOUBLE) => (start + outwards, end + outwards),
            (DOUBLE, _) | (_, DOUBLE) => (start - outwards, end - outwards),
            _ => middle(length, self.thickness(self.before.max(self.after))),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::{Grid, Part, parts};

    const GRID: Grid = Grid {
        width: 7,
        height: 7,
        light: 1,
    };

    /// The filled pixels of a character in a cell of 7 by 7.
    fn picture(character: char) -> String {
        let mut pixels = [[' '; 7]; 7];
        for part in parts(character, GRID).expect("a shape") {
            let Part::Fill { x, y, .. } = part else {
                panic!("{character} has strokes")
            };
            for row in &mut pixels[y.0 as usize..y.1 as usize] {
                row[x.0 as usize..x.1 as usize].fill('#');
            }
        }
        pixels
            .map(|row| row.iter().collect::<String>() + "|")
            .join("\n")
    }

    #[track_caller]
    fn assert_pictures(characters: [char; 3], expected: [&str; 7]) {
        for (index, character) in characters.into_iter().enumerate() {
            let expected =
                expected.map(|row| format!("{}|", &format!("{row:25}")[index * 9..index * 9 + 7]));
            assert_eq!(picture(character), expected.join("\n"), "{character}");
        }
    }

    #[test]
    fn single_strokes_reach_the_edges_and_meet_in_the_middle() {
        assert_pictures(
            ['─', '┼', '┐'],
            [
                "            #           ",
                "            #           ",
                "            #           ",
                "#######  #######  ####   ",
                "            #        #   ",
                "            #        #   ",
                "            #        #   ",
            ],
        );
        assert_pictures(
            ['┃', '┣', '╼'],
            [
                "  ##       ##            ",
                "  ##       ##            ",
                "  ##       #####     ####",
                "  ##       #####  #######",
                "  ##       ##            ",
                "  ##       ##            ",
                "  ##       ##            ",
            ],
        );
    }

    #[test]
    fn double_strokes_turn_around_each_other() {
        assert_pictures(
            ['╔', '╬', '╩'],
            [
                "           # #      # #  ",
                "           # #      # #  ",
                "  #####  ### ###  ### ###",
                "  #                      ",
                "  # ###  ### ###  #######",
                "  # #      # #           ",
                "  # #      # #           ",
            ],
        );
        assert_pictures(
            ['╞', '╫', '╖'],
            [
                "   #       # #           ",
                "   #       # #           ",
                "   ####    # #           ",
                "   #     #######  #####  ",
                "   ####    # #      # #  ",
                "   #       # #      # #  ",
                "   #       # #      # #  ",
            ],
        );
    }

    #[test]
    fn blocks_fill_their_share_of_the_cell() {
        let grid = Grid {
            width: 8,
            height: 16,
            light: 1,
        };
        let one = |character| match parts(character, grid).expect("a shape")[..] {
            [Part::Fill { x, y, opacity }] => (x, y, opacity),
            _ => panic!("{character} has several parts"),
        };
        assert_eq!(one('█'), ((0, 8), (0, 16), 1.));
        assert_eq!(one('▃'), ((0, 8), (10, 16), 1.));
        assert_eq!(one('▍'), ((0, 3), (0, 16), 1.));
        assert_eq!(one('▐'), ((4, 8), (0, 16), 1.));
        assert_eq!(one('▀'), ((0, 8), (0, 8), 1.));
        assert_eq!(one('▒'), ((0, 8), (0, 16), 0.5));
        assert_eq!(one('▗'), ((4, 8), (8, 16), 1.));
        assert_eq!(parts('▟', grid).expect("a shape").len(), 3);
    }

    #[test]
    fn a_rounded_corner_ends_where_straight_strokes_begin() {
        let grid = Grid {
            width: 8,
            height: 20,
            light: 2,
        };
        let expected = [
            Part::Fill {
                x: (3, 5),
                y: (13, 20),
                opacity: 1.,
            },
            Part::Stroke {
                from: (4., 13.),
                bend: Some((4., 10.)),
                to: (8., 10.),
            },
        ];
        assert_eq!(parts('╭', grid).expect("a shape"), expected);
        assert_eq!(
            parts('│', grid).expect("a shape")[0],
            Part::Fill {
                x: (3, 5),
                y: (0, 11),
                opacity: 1.
            }
        );
    }

    #[test]
    fn letters_are_left_to_the_font() {
        assert_eq!(parts('a', GRID), None);
        assert_eq!(parts('中', GRID), None);
        assert_eq!(parts('■', GRID), None);
    }
}
