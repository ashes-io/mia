//! Markdown in mia's type and colours.

use std::sync::LazyLock;

use gpui_kit::{
    component::{
        StyledExt as _,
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
use crate::{
    ActivePalette as _, ActiveZoom as _, Icon, STRONG, TextSize as _, link::open_link, pt, radius,
};

/// Text that is still being written fades in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Streaming,
    Still,
}

/// The text of `state`, in the size and colour of what is around it. Screen readers find it whole
/// and as it is read, without the signs of Markdown.
pub fn prose(state: &Entity<TextViewState>, flow: Flow, cx: &App) -> impl IntoElement + use<> {
    let p = cx.palette();
    let mut code_block = StyleRefinement::default()
        .bg(p.well)
        .rounded(radius::CONTROL)
        .pl(pt(10.))
        .pr(pt(36.))
        .py(pt(7.))
        .code();
    // Lines of code are not broken. What is too wide is scrolled.
    code_block.overflow.x = Some(Overflow::Scroll);
    code_block.text.white_space = Some(WhiteSpace::Nowrap);
    let mut table = StyleRefinement::default()
        .detail()
        .rounded(radius::CONTROL)
        .border_1()
        .border_color(p.line);
    table.overflow.x = Some(Overflow::Scroll);
    let table_cell = StyleRefinement::default()
        .px(pt(12.))
        .py(pt(7.))
        .border_b_1()
        .border_color(p.line);
    let zoom = cx.zoom().factor();
    let style = TextViewStyle::default()
        .paragraph_gap(rems(0.75))
        .heading_font_size(move |level, _| match level {
            1 => px(16. * zoom),
            2 => px(14.5 * zoom),
            _ => px(13. * zoom),
        })
        .code_block(code_block)
        .table(table)
        .table_head(StyleRefinement::default().bg(p.well).font_weight(STRONG))
        .table_cell(table_cell)
        .inline_code(HighlightStyle {
            background_color: Some(p.quiet.into()),
            ..Default::default()
        });
    let view = TextView::new(state)
        .style(style)
        .inline_code_style(StyleRefinement::default().text_size(pt(11.5)))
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
        .code_block_actions(|block, _, cx| {
            div()
                .p(pt(2.))
                .rounded(radius::CONTROL)
                .bg(cx.palette().well)
                .child(copy_button("copy", block.code(), cx))
        });
    let words = state.read(cx).rendered_text();
    div()
        .id("prose")
        .role(Role::Label)
        .aria_label(words.as_str().trim_end().to_owned())
        .test_support()
        .child(view)
}

/// Text in Markdown that stays as it is, such as what a judge has found.
#[derive(IntoElement)]
pub struct Written {
    id: ElementId,
    text: SharedString,
}

/// `id` tells the text from the others beside it.
pub fn written(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Written {
    Written {
        id: id.into(),
        text: text.into(),
    }
}

impl RenderOnce for Written {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, text } = self;
        let state =
            window.use_keyed_state(id.clone(), cx, |_, cx| TextViewState::markdown(&text, cx));
        div().id(id).child(prose(&state, Flow::Still, cx))
    }
}

static EXTENSIONS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
    MarkdownExtensions::default()
        .raw_html(false)
        .plugin(ImagesAsLinks)
        .plugin(NamesInCode)
});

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
            .max_w(pt(340.))
            .gap(pt(4.))
            .text_color(cx.palette().blue.text)
            .cursor_pointer()
            .child(Icon::Image.regular().flex_none())
            .child(div().truncate().child(name))
            .on_click(move |_, _, cx| open_link(&url, cx));
        Some(InlineElement::new(link))
    }
}

/// `__init__` is a name and not bold text, although Markdown says so. Without its underscores a
/// file would have the wrong name.
struct NamesInCode;

impl MarkdownPlugin for NamesInCode {
    fn name(&self) -> &str {
        "name"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Strong(_) = node else {
            return None;
        };
        let source = cx.node_source(node)?;
        let name = source.strip_prefix("__")?.strip_suffix("__")?;
        let is_name = |it: char| it.is_ascii_alphanumeric() || it == '_';
        (name.chars().all(is_name)).then(|| MarkdownNode::new("name", ()).text(source.to_owned()))
    }
}
