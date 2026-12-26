use gpui_kit::{
    App, Bounds, Font, FontFallbacks, FontStyle, FontWeight, Hsla, Pixels, SharedString, Size,
    TextAlign, TextRun, TextSystem, UnderlineStyle, Window, fill, point, px, rems, size,
};
use vt100::{CursorStyle, Screen};

use super::palette::TerminalPalette;

/// Terminal fonts in order of preference: Windows Terminal's default, then
/// the font every Windows install ships with.
const MONOSPACE_FAMILIES: [&str; 2] = ["Cascadia Mono", "Consolas"];

/// Picks the first installed terminal font, preferring Cascadia Mono.
pub fn preferred_font_family(text_system: &TextSystem) -> SharedString {
    let available = text_system.all_font_names();
    MONOSPACE_FAMILIES
        .iter()
        .find(|family| {
            available
                .iter()
                .any(|name| name.eq_ignore_ascii_case(family))
        })
        .map_or_else(
            || SharedString::from("Consolas"),
            |family| SharedString::from(*family),
        )
}

/// Cell geometry for the terminal grid at the current font and app zoom.
pub struct GridMetrics {
    font: Font,
    font_size: Pixels,
    cell_width: Pixels,
    line_height: Pixels,
    padding: Pixels,
}

impl GridMetrics {
    /// Computes the grid metrics for a terminal font size in pixels and a line
    /// height expressed as a multiple of that font size.
    pub fn new(
        font_family: SharedString,
        font_size: Pixels,
        line_height_factor: f32,
        window: &Window,
    ) -> Self {
        let font = Font {
            family: font_family,
            fallbacks: Some(FontFallbacks::from_fonts(vec!["Consolas".into()])),
            ..Default::default()
        };
        let rem_size = window.rem_size();
        let line_height = (font_size * line_height_factor).round();
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font);
        let cell_width = text_system.layout_width(font_id, font_size, 'M');
        Self {
            font,
            font_size,
            cell_width,
            line_height,
            padding: rems(0.5).to_pixels(rem_size),
        }
    }

    /// The metrics needed to map pointer positions to grid cells.
    pub fn geometry(&self) -> GridGeometry {
        GridGeometry {
            cell_width: self.cell_width,
            line_height: self.line_height,
            padding: self.padding,
        }
    }

    /// The number of columns and rows that fit into a terminal area of `area`.
    pub fn grid_size(&self, area: Size<Pixels>) -> (u16, u16) {
        let width = (area.width - self.padding * 2.).as_f32();
        let height = (area.height - self.padding * 2.).as_f32();
        let cols = (width / self.cell_width.as_f32()).floor();
        let rows = (height / self.line_height.as_f32()).floor();
        (
            cols.clamp(1., f32::from(u16::MAX)) as u16,
            rows.clamp(1., f32::from(u16::MAX)) as u16,
        )
    }
}

/// Cell geometry used to translate pointer positions into grid coordinates.
#[derive(Clone, Copy)]
pub struct GridGeometry {
    pub cell_width: Pixels,
    pub line_height: Pixels,
    pub padding: Pixels,
}

impl Default for GridGeometry {
    fn default() -> Self {
        Self {
            cell_width: px(8.),
            line_height: px(19.),
            padding: px(8.),
        }
    }
}

/// A half-open text selection in visible screen cells: from `start` up to but
/// not including `end`, in reading order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    start: (u16, u16),
    end: (u16, u16),
}

impl Selection {
    /// Selects from `anchor` through `head`, both included, in reading order.
    pub fn between(anchor: (u16, u16), head: (u16, u16)) -> Option<Self> {
        if anchor == head {
            return None;
        }
        let (start, head) = if anchor < head {
            (anchor, head)
        } else {
            (head, anchor)
        };
        Some(Self {
            start,
            end: (head.0, head.1.saturating_add(1)),
        })
    }

    pub fn start(&self) -> (u16, u16) {
        self.start
    }

    pub fn end(&self) -> (u16, u16) {
        self.end
    }

    pub fn contains(&self, row: u16, col: u16) -> bool {
        let cell = (row, col);
        cell >= self.start && cell < self.end
    }
}

/// The shape drawn for the terminal cursor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

impl CursorShape {
    /// The shape a terminal program requested through its cursor style.
    pub fn from_terminal(style: CursorStyle) -> Self {
        match style {
            CursorStyle::BlinkUnderline | CursorStyle::SteadyUnderline => Self::Underline,
            CursorStyle::BlinkVerticalBar | CursorStyle::SteadyVerticalBar => Self::Bar,
            _ => Self::Block,
        }
    }
}

struct CursorState {
    row: u16,
    col: u16,
    shape: CursorShape,
    color: Hsla,
}

#[derive(Clone, Copy, PartialEq)]
struct CellStyle {
    color: Hsla,
    bold: bool,
    italic: bool,
    underline: bool,
}

/// Consecutive cells on one row that share a style and one column each.
struct TextSegment {
    col: u16,
    text: SharedString,
    style: CellStyle,
}

/// Consecutive cells on one row that share a background color.
struct BackgroundSpan {
    start: u16,
    end: u16,
}

struct RowFrame {
    backgrounds: Vec<(BackgroundSpan, Hsla)>,
    segments: Vec<TextSegment>,
}

/// A render-ready snapshot of the terminal screen.
///
/// GPUI's `canvas` paint callback is `FnOnce`, so the view captures one of
/// these per frame and paints from it.
pub struct TerminalFrame {
    rows: Vec<RowFrame>,
    cell_width: Pixels,
    line_height: Pixels,
    padding: Pixels,
    font: Font,
    font_size: Pixels,
    background: Hsla,
    cursor: Option<CursorState>,
}

impl TerminalFrame {
    pub fn capture(
        screen: &Screen,
        palette: &TerminalPalette,
        metrics: &GridMetrics,
        cursor_visible: bool,
        cursor_shape: Option<CursorShape>,
        selection: Option<Selection>,
    ) -> Self {
        let (rows, cols) = screen.size();
        let (rows, cols) = (rows.get(), cols.get());

        let cursor = if cursor_visible && !screen.hide_cursor() && screen.scrollback() == 0 {
            let (row, col) = screen.cursor_position();
            (row < rows && col < cols).then(|| CursorState {
                row,
                col,
                shape: cursor_shape
                    .unwrap_or_else(|| CursorShape::from_terminal(screen.cursor_style())),
                color: palette.cursor,
            })
        } else {
            None
        };

        let mut frame_rows = Vec::with_capacity(usize::from(rows));
        for row in 0..rows {
            let mut backgrounds: Vec<(BackgroundSpan, Hsla)> = Vec::new();
            let mut segments = Vec::new();
            // (start_col, end_col, text, style) of the segment being collected.
            let mut open: Option<(u16, u16, String, CellStyle)> = None;

            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    break;
                };

                let mut background = palette.resolve(cell.bgcolor(), palette.background);
                let mut foreground = palette.resolve(cell.fgcolor(), palette.foreground);
                if cell.inverse() {
                    std::mem::swap(&mut foreground, &mut background);
                }
                if cell.dim() {
                    foreground = foreground.opacity(0.6);
                }
                if let Some(selection) = selection
                    && selection.contains(row, col)
                {
                    background = palette.selection;
                }

                if background != palette.background {
                    match backgrounds.last_mut() {
                        Some((span, color)) if span.end == col && *color == background => {
                            span.end = col + 1;
                        }
                        _ => backgrounds.push((
                            BackgroundSpan {
                                start: col,
                                end: col + 1,
                            },
                            background,
                        )),
                    }
                }

                let block_cursor_here = cursor.as_ref().is_some_and(|cursor| {
                    cursor.row == row && cursor.col == col && cursor.shape == CursorShape::Block
                });
                if block_cursor_here {
                    foreground = palette.cursor_text;
                }

                let contents = cell.contents();
                let visible =
                    !contents.is_empty() && contents != " " && !cell.is_wide_continuation();
                if !visible {
                    flush_segment(&mut segments, &mut open);
                    continue;
                }

                let style = CellStyle {
                    color: foreground,
                    bold: cell.bold(),
                    italic: cell.italic(),
                    underline: cell.underline(),
                };

                if cell.is_wide() {
                    // Wide glyphs come from a fallback font whose advance does not
                    // match two grid cells, so each one is positioned on its own.
                    flush_segment(&mut segments, &mut open);
                    segments.push(TextSegment {
                        col,
                        text: SharedString::from(contents.to_owned()),
                        style,
                    });
                    continue;
                }

                match &mut open {
                    Some((_, end_col, text, open_style))
                        if *open_style == style && *end_col == col =>
                    {
                        text.push_str(contents);
                        *end_col = col + 1;
                    }
                    _ => {
                        flush_segment(&mut segments, &mut open);
                        open = Some((col, col + 1, contents.to_owned(), style));
                    }
                }
            }
            flush_segment(&mut segments, &mut open);

            frame_rows.push(RowFrame {
                backgrounds,
                segments,
            });
        }

        Self {
            rows: frame_rows,
            cell_width: metrics.cell_width,
            line_height: metrics.line_height,
            padding: metrics.padding,
            font: metrics.font.clone(),
            font_size: metrics.font_size,
            background: palette.background,
            cursor,
        }
    }

    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        window.paint_quad(fill(bounds, self.background));
        let grid_origin = bounds.origin + point(self.padding, self.padding);

        for (row, row_frame) in self.rows.iter().enumerate() {
            let y = grid_origin.y + self.line_height * row as f32;
            for (span, color) in &row_frame.backgrounds {
                let x = grid_origin.x + self.cell_width * span.start as f32;
                let width = self.cell_width * f32::from(span.end - span.start);
                window.paint_quad(fill(
                    Bounds::new(point(x, y), size(width, self.line_height)),
                    *color,
                ));
            }
        }

        if let Some(cursor) = &self.cursor {
            let x = grid_origin.x + self.cell_width * f32::from(cursor.col);
            let y = grid_origin.y + self.line_height * f32::from(cursor.row);
            let cursor_bounds = match cursor.shape {
                CursorShape::Block => {
                    Bounds::new(point(x, y), size(self.cell_width, self.line_height))
                }
                CursorShape::Underline => Bounds::new(
                    point(x, y + self.line_height - px(2.)),
                    size(self.cell_width, px(2.)),
                ),
                CursorShape::Bar => Bounds::new(point(x, y), size(px(2.), self.line_height)),
            };
            window.paint_quad(fill(cursor_bounds, cursor.color));
        }

        let text_system = window.text_system().clone();
        for (row, row_frame) in self.rows.iter().enumerate() {
            let y = grid_origin.y + self.line_height * row as f32;
            for segment in &row_frame.segments {
                let x = grid_origin.x + self.cell_width * f32::from(segment.col);
                let font = Font {
                    weight: if segment.style.bold {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    },
                    style: if segment.style.italic {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    },
                    ..self.font.clone()
                };
                let run = TextRun {
                    len: segment.text.len(),
                    font,
                    color: segment.style.color,
                    background_color: None,
                    underline: segment.style.underline.then(|| UnderlineStyle {
                        thickness: px(1.),
                        color: Some(segment.style.color),
                        wavy: false,
                    }),
                    strikethrough: None,
                };
                let line =
                    text_system.shape_line(segment.text.clone(), self.font_size, &[run], None);
                let _ = line.paint(
                    point(x, y),
                    self.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
    }
}

fn flush_segment(
    segments: &mut Vec<TextSegment>,
    open: &mut Option<(u16, u16, String, CellStyle)>,
) {
    if let Some((col, _, text, style)) = open.take() {
        segments.push(TextSegment {
            col,
            text: SharedString::from(text),
            style,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_orders_endpoints_and_covers_half_open_cells() {
        let selection = Selection::between((2, 5), (0, 3)).unwrap();
        assert_eq!(selection.start(), (0, 3));
        assert_eq!(selection.end(), (2, 6));
        assert!(selection.contains(0, 3));
        assert!(!selection.contains(0, 2));
        assert!(selection.contains(1, 0));
        assert!(selection.contains(2, 5));
        assert!(!selection.contains(2, 6));

        let single_row = Selection::between((1, 2), (1, 4)).unwrap();
        assert!(single_row.contains(1, 2));
        assert!(single_row.contains(1, 4));
        assert!(!single_row.contains(1, 5));
        assert!(Selection::between((1, 2), (1, 2)).is_none());
    }
}
