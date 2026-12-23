//! Markdown in mia's type and colours.

use std::sync::LazyLock;

use gpui_kit::{
    assets::IconName,
    component::{
        Icon, StyledExt as _,
        text::{
            InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode,
            MarkdownParseContext, MarkdownPlugin, TextView, TextViewState, TextViewStyle,
            markdown_ast::Node,
        },
    },
    prelude::*,
    *,
};

use super::copy_button;
use crate::{ActivePalette as _, MONO};

/// Text that is still being written fades in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Streaming,
    Still,
}

/// The text of `state`, in the size and colour of what is around it.
pub fn prose(state: &Entity<TextViewState>, flow: Flow, cx: &App) -> TextView {
    let p = cx.palette();
    let mut code_block = StyleRefinement::default()
        .bg(p.canvas.alpha(0.6))
        .rounded(px(8.))
        .px(px(14.))
        .py(px(10.))
        .font_family(MONO)
        .text_size(px(13.))
        .line_height(px(20.));
    // Lines of code are not broken. What is too wide is scrolled.
    code_block.overflow.x = Some(Overflow::Scroll);
    code_block.text.white_space = Some(WhiteSpace::Nowrap);
    let mut table = StyleRefinement::default()
        .text_size(px(14.))
        .rounded(px(8.));
    table.overflow.x = Some(Overflow::Scroll);
    let style = TextViewStyle::default()
        .paragraph_gap(rems(0.75))
        .heading_font_size(|level, _| match level {
            1 => px(18.),
            2 => px(16.),
            _ => px(15.),
        })
        .code_block(code_block)
        .table(table)
        .table_head(StyleRefinement::default().bg(p.canvas.alpha(0.6)))
        .inline_code(HighlightStyle {
            background_color: Some(p.canvas.into()),
            ..Default::default()
        });
    TextView::new(state)
        .style(style)
        .inline_code_style(StyleRefinement::default().text_size(px(13.5)))
        .list_style(StyleRefinement::default().text_color(p.faint))
        .blockquote_style(
            StyleRefinement::default()
                .border_color(p.line)
                .text_color(p.soft),
        )
        .markdown_extensions(EXTENSIONS.clone())
        .selectable(true)
        .stream_fade(flow == Flow::Streaming)
        .on_link_click(|url, _, _, cx| open_link(url, cx))
        .code_block_actions(|block, _, cx| copy_button("copy", block.code(), cx))
}

static EXTENSIONS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
    MarkdownExtensions::default()
        .raw_html(false)
        .plugin(ImagesAsLinks)
});

/// Opens an address in the user's browser. An agent may write any link, so nothing else is
/// started by one.
fn open_link(url: &str, cx: &App) {
    let known = ["https://", "http://", "mailto:"];
    if known.iter().any(|scheme| url.starts_with(scheme)) {
        cx.open_url(url);
    }
}

/// Showing an image of a message would fetch it, and so tell its server that the message has
/// been read. The user decides on that with a click.
struct ImagesAsLinks;

impl MarkdownPlugin for ImagesAsLinks {
    fn name(&self) -> &str {
        "image"
    }

    fn parse(&self, node: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let (name, url) = match node {
            Node::Image(image) => (&image.alt, image.url.as_str()),
            // Where its address stands is not known here.
            Node::ImageReference(image) => (&image.alt, ""),
            _ => return None,
        };
        let name = [name.trim(), url, "image"]
            .into_iter()
            .find(|name| !name.is_empty())?;
        let url = SharedString::from(url.to_owned());
        Some(MarkdownNode::new("image", url).text(name.to_owned()))
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let url = node.data::<SharedString>()?.clone();
        let name = SharedString::from(node.as_text().to_owned());
        let link = div()
            .id("image")
            .role(Role::Link)
            .aria_label(name.clone())
            .test_support()
            .h_flex()
            .h(context.line_height())
            .max_w(px(420.))
            .gap(px(4.))
            .text_color(cx.palette().jade)
            .cursor_pointer()
            .child(Icon::new(IconName::Image).size(px(14.)).flex_none())
            .child(div().truncate().child(name))
            .on_click(move |_, _, cx| open_link(&url, cx));
        Some(InlineElement::new(link))
    }
}
