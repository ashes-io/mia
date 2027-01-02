use gpui_kit::{component::StyledExt as _, prelude::*, *};
pub use mia_language::Called;

use crate::PLAIN;

/// Shows what somebody or something is called.
pub trait Drawn {
    /// On a line, with the position in a softer colour. More can follow there. Where there is no
    /// room, the position gives way first and the name last.
    fn drawn(self, soft: Rgba) -> Div;
}

impl Drawn for Called {
    fn drawn(self, soft: Rgba) -> Div {
        let name = div().flex_none().max_w_full().truncate().child(self.name);
        let position = (!self.position.is_empty()).then(|| {
            let mut position = div().min_w_0().truncate();
            position.style().flex_shrink = Some(1000.);
            let position = position.font_weight(PLAIN).text_color(soft);
            position.child(self.position)
        });
        div().h_flex().min_w_0().child(name).children(position)
    }
}
