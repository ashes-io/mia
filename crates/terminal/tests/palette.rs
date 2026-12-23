//! The colours programs get by default.

mod common;

use mia_terminal::{Command, Palette, Rgb, Size, Terminal};

/// Black on a dark background is the exception: programs use it behind text, not for text.
#[test]
fn text_in_every_colour_is_readable_on_the_background() {
    for (palette, first) in [(Palette::light(), 0), (Palette::dark(), 1)] {
        let colours = palette.ansi[first..].iter().chain([&palette.foreground]);
        for colour in colours {
            let contrast = colour.contrast(palette.background);
            assert!(
                contrast >= 4.5,
                "{colour} on {}: {contrast:.2}",
                palette.background
            );
        }
    }
}

/// Every pair of the 16 colours, as programs combine them for bars and labels.
#[test]
fn text_is_readable_on_every_colour_of_the_palette() {
    let script = concat!(
        r"for b in {40..47} {100..107}; do for f in {30..37} {90..97}; do ",
        r"printf '\e[%s;%smx' $b $f; done; done",
    );
    let command = Command::new("bash").args(["-c", script]);
    for palette in [Palette::light(), Palette::dark()] {
        let terminal = Terminal::spawn(&command, Size::default(), palette).expect("bash starts");
        terminal.wait();
        let cells = terminal.screen().cells;
        assert_eq!(cells.len(), 256);
        for cell in cells {
            let (text, behind) = (cell.style.foreground, cell.background);
            let behind = behind.unwrap_or(palette.background);
            // The better of the two extremes, where neither reaches 4.5.
            let best = palette
                .foreground
                .contrast(behind)
                .max(palette.background.contrast(behind));
            assert!(text.contrast(behind) >= best.min(4.5), "{text} on {behind}");
        }
    }
}

#[test]
fn colours_that_a_program_chose_exactly_are_left_alone() {
    let terminal = common::run(
        r"printf '\e[38;2;20;20;20;48;2;30;30;30ma\e[0;38;5;232;48;5;233mb\e[0;34;44m▀\e[0;2;34;44mc'",
    );
    terminal.wait();
    let screen = terminal.screen();
    let foreground = |index: usize| screen.cells[index].style.foreground;
    assert_eq!(
        foreground(0),
        Rgb {
            r: 20,
            g: 20,
            b: 20
        }
    );
    assert_eq!(foreground(1), Rgb { r: 8, g: 8, b: 8 });
    // Not text but part of a picture, and text that is meant to be faint.
    assert_eq!(foreground(2), Palette::dark().ansi[4]);
    assert_eq!(foreground(3), Palette::dark().ansi[4]);
}
