use gpui_kit::component::ThemeMode;
use gpui_kit::{Hsla, rgb, rgba};
use vt100::Color as AnsiColor;

/// Terminal color scheme.
///
/// These are data colors: the shell selects them through ANSI sequences, so
/// they live here instead of coming from the application theme. The scheme
/// follows the app's light or dark mode.
#[derive(Clone, Copy, Debug)]
pub struct TerminalPalette {
    pub background: Hsla,
    pub foreground: Hsla,
    pub cursor: Hsla,
    pub cursor_text: Hsla,
    pub selection: Hsla,
    ansi: [Hsla; 16],
}

impl TerminalPalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        if mode.is_dark() {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Windows Terminal's default "Campbell" scheme.
    pub fn dark() -> Self {
        Self {
            background: hex(0x0c0c0c),
            foreground: hex(0xcccccc),
            cursor: hex(0xffffff),
            cursor_text: hex(0x0c0c0c),
            selection: Hsla::from(rgba(0xffffff40)),
            ansi: [
                hex(0x0c0c0c),
                hex(0xc50f1f),
                hex(0x13a10e),
                hex(0xc19c00),
                hex(0x0037da),
                hex(0x881798),
                hex(0x3a96dd),
                hex(0xcccccc),
                hex(0x767676),
                hex(0xe74856),
                hex(0x16c60c),
                hex(0xf9f1a5),
                hex(0x3b78ff),
                hex(0xb4009e),
                hex(0x61d6d6),
                hex(0xf2f2f2),
            ],
        }
    }

    /// The "One Half Light" scheme.
    ///
    /// Its ANSI white and bright white would be invisible on the light
    /// background, and PowerShell's PSReadLine draws typed arguments and
    /// numbers with them, so both are darkened to stay readable.
    pub fn light() -> Self {
        Self {
            background: hex(0xfafafa),
            foreground: hex(0x383a42),
            cursor: hex(0x383a42),
            cursor_text: hex(0xfafafa),
            selection: Hsla::from(rgba(0x383a4240)),
            ansi: [
                hex(0x383a42),
                hex(0xe45649),
                hex(0x50a14f),
                hex(0xc18401),
                hex(0x0184bc),
                hex(0xa626a4),
                hex(0x0997b3),
                hex(0x383a42),
                hex(0x4f525e),
                hex(0xe45649),
                hex(0x50a14f),
                hex(0xc18401),
                hex(0x0184bc),
                hex(0xa626a4),
                hex(0x0997b3),
                hex(0x1f2024),
            ],
        }
    }

    /// Resolves a cell's foreground or background color against `default`.
    pub fn resolve(&self, color: AnsiColor, default: Hsla) -> Hsla {
        match color {
            AnsiColor::Default => default,
            AnsiColor::Idx(index) => self.indexed(index),
            AnsiColor::Rgb(r, g, b) => hex(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)),
        }
    }

    fn indexed(&self, index: u8) -> Hsla {
        match index {
            0..=15 => self.ansi[usize::from(index)],
            16..=231 => {
                let index = usize::from(index - 16);
                let r = cube_level(index / 36);
                let g = cube_level((index / 6) % 6);
                let b = cube_level(index % 6);
                hex(r << 16 | g << 8 | b)
            }
            _ => {
                let gray = 8 + u32::from(index - 232) * 10;
                hex(gray << 16 | gray << 8 | gray)
            }
        }
    }
}

fn hex(value: u32) -> Hsla {
    Hsla::from(rgb(value))
}

fn cube_level(component: usize) -> u32 {
    match component {
        0 => 0,
        1 => 95,
        2 => 135,
        3 => 175,
        4 => 215,
        _ => 255,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_ansi_named_indexed_and_rgb_colors() {
        let palette = TerminalPalette::dark();
        let default = palette.foreground;
        assert_eq!(palette.resolve(AnsiColor::Default, default), default);
        assert_eq!(palette.resolve(AnsiColor::Idx(1), default), hex(0xc50f1f));
        assert_eq!(palette.resolve(AnsiColor::Idx(9), default), hex(0xe74856));
        // 196 is the pure red corner of the 6x6x6 cube.
        assert_eq!(palette.resolve(AnsiColor::Idx(196), default), hex(0xff0000));
        // 232 is the first gray step: 8 + 0 * 10.
        assert_eq!(palette.resolve(AnsiColor::Idx(232), default), hex(0x080808));
        // 255 is the last gray step: 8 + 23 * 10 = 238.
        assert_eq!(palette.resolve(AnsiColor::Idx(255), default), hex(0xeeeeee));
        assert_eq!(
            palette.resolve(AnsiColor::Rgb(0x12, 0x34, 0x56), default),
            hex(0x123456)
        );
    }
}
