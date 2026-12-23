use std::{collections::HashMap, sync::LazyLock};

use gpui_kit::*;
use mia_terminal::{Cell, Cursor, CursorShape, Position, Rgb, Screen, Style, Underline};

use super::{
    boxes::{self, Part},
    theme::TerminalTheme,
};

/// Where the cells of a terminal are in the window. Everything lies on whole device pixels, so
/// that lines are crisp and neighbours touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geometry {
    pub origin: Point<Pixels>,
    pub cell: Size<Pixels>,
    /// How far below the top of its cell a letter stands.
    pub baseline: Pixels,
    pub columns: usize,
    pub lines: usize,
}

impl Geometry {
    pub fn new(bounds: Bounds<Pixels>, theme: &TerminalTheme, window: &Window) -> Self {
        let text = window.text_system();
        let font = text.resolve_font(&font_of(theme));
        let advance = text.layout_width(font, theme.font_size, 'm');
        let ascent = text.ascent(font, theme.font_size);
        // Its sign depends on the platform.
        let descent = text.descent(font, theme.font_size).abs();
        let pixel = px(1. / window.scale_factor());
        let cell = size(
            window.pixel_snap(advance).max(pixel),
            window.pixel_snap(theme.line_height).max(pixel),
        );
        Self {
            origin: window.pixel_snap_point(bounds.origin),
            cell,
            baseline: window.pixel_snap((cell.height - ascent - descent) / 2. + ascent),
            columns: (bounds.size.width / cell.width) as usize,
            lines: (bounds.size.height / cell.height) as usize,
        }
    }

    /// The area of `width` cells.
    pub fn area(&self, at: Position, width: usize) -> Bounds<Pixels> {
        let offset = point(
            self.cell.width * at.column as f32,
            self.cell.height * at.line as f32,
        );
        let size = size(self.cell.width * width as f32, self.cell.height);
        Bounds::new(self.origin + offset, size)
    }

    /// The cell nearest to a point, and how far across that cell the point is.
    pub fn cell_at(&self, position: Point<Pixels>) -> (Position, f32) {
        let local = position - self.origin;
        let column = (local.x / self.cell.width).clamp(0., self.columns as f32 - 0.01);
        let line = (local.y / self.cell.height).clamp(0., self.lines as f32 - 0.01);
        (
            Position {
                line: line as usize,
                column: column as usize,
            },
            column.fract(),
        )
    }
}

/// The width of characters that take two cells. Fonts draw them narrower than that.
pub(super) type WideCharacters = HashMap<char, Pixels>;

/// Everything there is to paint of a screen, from the back to the front.
pub(super) struct Frame {
    geometry: Geometry,
    backgrounds: Vec<(Bounds<Pixels>, Hsla)>,
    /// Box characters, underlines and the like.
    fills: Vec<(Bounds<Pixels>, Hsla)>,
    strokes: Vec<(Path, Hsla)>,
    texts: Vec<Text>,
    curls: Vec<(Point<Pixels>, Pixels, UnderlineStyle)>,
    /// The cursor, unless it is a block behind its character.
    cursor: Option<PaintQuad>,
    preedit: Option<Preedit>,
}

/// Characters that are drawn together.
struct Text {
    /// The top left corner of the first cell.
    origin: Point<Pixels>,
    /// How far each character is from the one before. As the font has it if `None`.
    step: Option<Pixels>,
    line: ShapedLine,
    color: Hsla,
}

/// Text that an input method is composing, shown over the cells at the cursor.
struct Preedit {
    area: Bounds<Pixels>,
    text: Text,
    background: Hsla,
}

/// What the view adds to the screen.
pub(super) struct Overlay<'a> {
    /// Whether what the user types goes here.
    pub focused: bool,
    /// Whether a blinking cursor is in its visible half.
    pub cursor_on: bool,
    /// Text an input method is still composing.
    pub preedit: &'a str,
    /// The cells of the link the user can open.
    pub link: &'a [Position],
}

/// Neighbouring cells that are shaped together.
struct Run {
    start: Position,
    cells: usize,
    /// How many cells each character takes.
    width: usize,
    /// How far characters are moved to the right to be in the middle of their cells.
    inset: Pixels,
    /// A character with accents stays alone, because its glyphs share one cell.
    alone: bool,
    text: String,
    style: Style,
}

impl Frame {
    pub fn new(
        screen: &Screen,
        geometry: Geometry,
        theme: &TerminalTheme,
        overlay: Overlay,
        wide: &mut WideCharacters,
        window: &Window,
    ) -> Self {
        let mut frame = Self {
            geometry,
            backgrounds: Vec::new(),
            fills: Vec::new(),
            strokes: Vec::new(),
            texts: Vec::new(),
            curls: Vec::new(),
            cursor: None,
            preedit: None,
        };
        let cursor = screen
            .cursor
            .filter(|cursor| cursor.shape != CursorShape::Hidden);
        let block = cursor.filter(|cursor| {
            cursor.shape == CursorShape::Block
                && overlay.focused
                && overlay.cursor_on
                && overlay.preedit.is_empty()
        });

        let mut runs: Vec<Run> = Vec::new();
        let mut decorations = Vec::new();
        for cell in &screen.cells {
            let at = Position {
                line: cell.line,
                column: cell.column,
            };
            if at.line >= geometry.lines || at.column >= geometry.columns {
                continue;
            }
            let background = if cell.selected {
                Some(theme.selection.into())
            } else if cell.found {
                Some(theme.found.into())
            } else {
                cell.background.map(hsla)
            };
            if let Some(background) = background {
                frame.fill_cells(at, cell.width, background);
            }

            let mut style = cell.style;
            if block.is_some_and(|block| (block.line, block.column) == (at.line, at.column)) {
                style.foreground = screen.background;
                style.underline_color = screen.background;
            }
            if overlay.link.contains(&at) {
                style.underline = Some(Underline::Single);
            }
            if style.underline.is_some() || style.strikeout {
                decorations.push((at, cell.width, style));
            }
            if cell.character == ' ' || frame.draw_as_shape(cell, at, style.foreground, window) {
                continue;
            }
            add_to_runs(&mut runs, cell, style, |character| {
                let advance = *wide.entry(character).or_insert_with(|| {
                    shape(character.to_string(), style, true, theme, window).width()
                });
                ((geometry.cell.width * 2. - advance) / 2.).max(px(0.))
            });
        }

        if let Some(block) = block {
            let area = geometry.area(position(block), block.width);
            frame.backgrounds.push((area, hsla(block.color)));
        } else if let Some(cursor) = cursor
            && overlay.preedit.is_empty()
        {
            frame.cursor = frame.outline_cursor(cursor, overlay.focused, overlay.cursor_on);
        }

        for run in runs {
            let step = geometry.cell.width * run.width as f32;
            let origin = geometry.area(run.start, 1).origin + point(run.inset, px(0.));
            frame.texts.push(Text {
                origin,
                step: (!run.alone).then_some(step),
                line: shape(run.text, run.style, run.width == 2, theme, window),
                color: hsla(run.style.foreground),
            });
        }
        for (at, width, style) in decorations {
            frame.decorate(at, width, style, theme, window);
        }
        if let Some(cursor) = screen.cursor
            && !overlay.preedit.is_empty()
        {
            let background = hsla(screen.background);
            frame.preedit = Some(frame.compose(overlay.preedit, cursor, background, theme, window));
        }
        frame
    }

    fn fill_cells(&mut self, at: Position, width: usize, color: Hsla) {
        let area = self.geometry.area(at, width);
        match self.backgrounds.last_mut() {
            Some((last, last_color))
                if *last_color == color
                    && last.origin.y == area.origin.y
                    && (last.right() - area.origin.x).abs() < px(0.01) =>
            {
                last.size.width += area.size.width;
            }
            _ => self.backgrounds.push((area, color)),
        }
    }

    /// Draws a box or block character. Returns `false` if it is one for the font.
    fn draw_as_shape(&mut self, cell: &Cell, at: Position, color: Rgb, window: &Window) -> bool {
        let scale = window.scale_factor();
        let area = self.geometry.area(at, cell.width);
        let device = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let grid = boxes::Grid {
            width: device(area.size.width),
            height: device(area.size.height),
            light: (scale.round() as i32).max(1),
        };
        let Some(parts) = boxes::parts(cell.character, grid) else {
            return false;
        };
        let color = hsla(color);
        let place = |x: f32, y: f32| area.origin + point(px(x / scale), px(y / scale));
        for part in parts {
            match part {
                Part::Fill { x, y, opacity } => {
                    let from = place(x.0 as f32, y.0 as f32);
                    let to = place(x.1 as f32, y.1 as f32);
                    self.fills
                        .push((Bounds::from_corners(from, to), color.opacity(opacity)));
                }
                Part::Stroke { from, bend, to } => {
                    let mut path = PathBuilder::stroke(px(grid.light as f32 / scale));
                    path.move_to(place(from.0, from.1));
                    match bend {
                        Some(bend) => path.curve_to(place(to.0, to.1), place(bend.0, bend.1)),
                        None => path.line_to(place(to.0, to.1)),
                    }
                    self.strokes
                        .extend(path.build().ok().map(|path| (path, color)));
                }
            }
        }
        true
    }

    fn outline_cursor(&self, cursor: Cursor, focused: bool, on: bool) -> Option<PaintQuad> {
        let area = self.geometry.area(position(cursor), cursor.width);
        let color = hsla(cursor.color);
        let thickness = px(2.);
        match cursor.shape {
            _ if !focused => Some(outline(area, color, BorderStyle::Solid)),
            _ if !on => None,
            CursorShape::Bar => {
                let size = size(thickness, area.size.height);
                Some(fill(Bounds::new(area.origin, size), color))
            }
            CursorShape::Underline => {
                let top = point(area.origin.x, area.bottom() - thickness);
                Some(fill(Bounds::from_corners(top, area.bottom_right()), color))
            }
            CursorShape::Block | CursorShape::Hidden => None,
        }
    }

    fn decorate(
        &mut self,
        at: Position,
        width: usize,
        style: Style,
        theme: &TerminalTheme,
        window: &Window,
    ) {
        let baseline = self.geometry.baseline;
        let area = self.geometry.area(at, width);
        let pixel = px(1. / window.scale_factor());
        let thickness = window.pixel_snap(px(1.)).max(pixel);
        let mut line = |top: Pixels, from: Pixels, to: Pixels, color| {
            let top = window.pixel_snap(area.origin.y + top);
            let start = point(area.origin.x + from, top);
            let end = point(area.origin.x + to, top + thickness);
            self.fills.push((Bounds::from_corners(start, end), color));
        };
        let end = area.size.width;
        if style.strikeout {
            // Halfway up a small letter.
            let middle = baseline - theme.font_size * 0.28;
            line(middle, px(0.), end, hsla(style.foreground));
        }
        let color = hsla(style.underline_color);
        let below = baseline + px(2.);
        match style.underline {
            None => {}
            Some(Underline::Single) => line(below, px(0.), end, color),
            Some(Underline::Double) => {
                line(below, px(0.), end, color);
                line(below + thickness * 2., px(0.), end, color);
            }
            Some(Underline::Dashed) => {
                for cell in 0..width {
                    let start = self.geometry.cell.width * cell as f32;
                    line(below, start, start + self.geometry.cell.width / 2., color);
                }
            }
            Some(Underline::Dotted) => {
                let dots = (end / (thickness * 2.)) as usize;
                for dot in 0..dots {
                    let start = thickness * 2. * dot as f32;
                    line(below, start, start + thickness, color);
                }
            }
            Some(Underline::Curly) => {
                let origin = point(area.origin.x, area.origin.y + below);
                let style = UnderlineStyle {
                    thickness,
                    color: Some(color),
                    wavy: true,
                };
                match self.curls.last_mut() {
                    // One long curl has no seams.
                    Some((last, width, last_style))
                        if last.y == origin.y
                            && (last.x + *width - origin.x).abs() < px(0.01)
                            && *last_style == style =>
                    {
                        *width += end;
                    }
                    _ => self.curls.push((origin, end, style)),
                }
            }
        }
    }

    fn compose(
        &self,
        preedit: &str,
        cursor: Cursor,
        background: Hsla,
        theme: &TerminalTheme,
        window: &Window,
    ) -> Preedit {
        let foreground = theme.palette.foreground;
        let style = Style {
            foreground,
            bold: false,
            italic: false,
            strikeout: false,
            underline: None,
            underline_color: foreground,
        };
        let line = shape(preedit.to_owned(), style, true, theme, window);
        let Geometry {
            origin,
            cell,
            columns,
            ..
        } = self.geometry;
        let mut start = self.geometry.area(position(cursor), 1).origin;
        let end = origin.x + cell.width * columns as f32;
        start.x = start.x.min(end - line.width()).max(origin.x);
        Preedit {
            area: Bounds::new(start, size(line.width(), cell.height)),
            text: Text {
                origin: start,
                step: None,
                line,
                color: hsla(foreground),
            },
            background,
        }
    }

    pub fn paint(self, window: &mut Window) {
        let baseline = self.geometry.baseline;
        for (bounds, color) in self.backgrounds.into_iter().chain(self.fills) {
            window.paint_quad(fill(bounds, color));
        }
        for (path, color) in self.strokes {
            window.paint_path(path, color);
        }
        for text in self.texts {
            text.paint(baseline, window);
        }
        for (origin, width, style) in self.curls {
            window.paint_underline(origin, width, &style);
        }
        if let Some(cursor) = self.cursor {
            window.paint_quad(cursor);
        }
        if let Some(Preedit {
            area,
            text,
            background,
        }) = self.preedit
        {
            window.paint_quad(fill(area, background));
            let line = area.bottom() - px(1.);
            let line = Bounds::from_corners(point(area.left(), line), area.bottom_right());
            window.paint_quad(fill(line, text.color));
            text.paint(baseline, window);
        }
    }
}

impl Text {
    fn paint(&self, baseline: Pixels, window: &mut Window) {
        let origin = self.origin + point(px(0.), baseline);
        for run in &self.line.runs {
            for glyph in run.glyphs.iter() {
                // The text system lets characters drift by up to a pixel before it puts them
                // back in step, which shows as uneven gaps.
                let x = self.step.map_or(glyph.position.x, |step| {
                    step * self.line.text[..glyph.index].chars().count() as f32
                });
                let origin = origin + point(x, glyph.position.y);
                let size = self.line.font_size;
                // Fails only for glyphs the font cannot draw.
                let _ = if glyph.is_emoji {
                    window.paint_emoji(origin, run.font_id, glyph.id, size)
                } else {
                    window.paint_glyph(origin, run.font_id, glyph.id, size, self.color)
                };
            }
        }
    }
}

fn position(cursor: Cursor) -> Position {
    Position {
        line: cursor.line,
        column: cursor.column,
    }
}

fn add_to_runs(runs: &mut Vec<Run>, cell: &Cell, style: Style, inset: impl FnOnce(char) -> Pixels) {
    let start = Position {
        line: cell.line,
        column: cell.column,
    };
    let inset = if cell.width == 2 {
        inset(cell.character)
    } else {
        px(0.)
    };
    let alone = !cell.combining.is_empty();
    if let Some(last) = runs.last_mut()
        && !(alone || last.alone)
        && last.start.line == start.line
        && last.start.column + last.cells == start.column
        && last.width == cell.width
        && last.inset == inset
        && last.style == style
    {
        last.text.push(cell.character);
        last.cells += cell.width;
        return;
    }
    let text = std::iter::once(&cell.character)
        .chain(&cell.combining)
        .collect();
    runs.push(Run {
        start,
        cells: cell.width,
        width: cell.width,
        inset,
        alone,
        text,
        style,
    });
}

fn font_of(theme: &TerminalTheme) -> Font {
    // Ligatures would merge characters that belong to different cells.
    Font {
        features: FontFeatures::disable_ligatures(),
        ..font(theme.font_family.clone())
    }
}

/// Fonts for characters that take two cells. Without them some emoji come from a font that has
/// them in black and white, and some Chinese characters in their Japanese shape.
static WIDE_FONTS: LazyLock<FontFallbacks> = LazyLock::new(|| {
    let fonts = [
        "Noto Color Emoji",
        "Noto Sans Mono CJK SC",
        "Noto Sans CJK SC",
    ];
    FontFallbacks::from_fonts(fonts.map(str::to_owned).into())
});

/// Lays out text, with every character starting a `step` after the one before it if given.
/// `wide` text may hold characters that take two cells.
fn shape(
    text: String,
    style: Style,
    wide: bool,
    theme: &TerminalTheme,
    window: &Window,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight: if style.bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            },
            style: if style.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            fallbacks: wide.then(|| WIDE_FONTS.clone()),
            ..font_of(theme)
        },
        color: hsla(style.foreground),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.into(), theme.font_size, &[run], None)
}

pub(super) fn hsla(color: Rgb) -> Hsla {
    rgb(u32::from_be_bytes([0, color.r, color.g, color.b])).into()
}
