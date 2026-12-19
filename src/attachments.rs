//! Read-only Quick Look, shared by the library, task editors and file history.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
use std::collections::VecDeque;
use ui::*;
pub(crate) mod content;
mod paste;
#[cfg(test)]
mod tests;
use content::Source;
pub use paste::{ClipboardFiles, clear_staged};

#[derive(Clone)]
enum Content {
    Picture(Arc<RenderImage>, u32, u32, u32),
    Text(SharedString),
    Unavailable(SharedString),
}
#[derive(Clone, Hash, PartialEq, Eq)]
struct Key {
    source: Source,
    page: u32,
    small: bool,
    modified: Option<std::time::SystemTime>,
}
impl Asset for Content {
    type Source = Key;
    type Output = Content;
    fn load(key: Key, _: &mut App) -> impl Future<Output = Content> + Send + 'static {
        // Avoid decoding a screenful of high-resolution images simultaneously.
        static THUMBS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        static FULL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let gate = if key.small { &THUMBS } else { &FULL };
        async move {
            let _guard = gate.lock().unwrap_or_else(|e| e.into_inner());
            content::load(&key.source, key.small, key.page)
                .unwrap_or_else(|err| Content::Unavailable(err.to_string().into()))
        }
    }
}
#[derive(Default)]
struct Recent {
    small: VecDeque<Key>,
    full: VecDeque<Key>,
}
impl Global for Recent {}
fn lookup(source: Source, small: bool, page: u32, w: &mut Window, cx: &mut App) -> Option<Content> {
    let modified = source.path.metadata().and_then(|m| m.modified()).ok();
    let key = Key {
        source,
        small,
        page,
        modified,
    };
    let recent = cx.default_global::<Recent>();
    let list = if small {
        &mut recent.small
    } else {
        &mut recent.full
    };
    if let Some(i) = list.iter().position(|v| v == &key) {
        list.remove(i);
    }
    list.push_back(key.clone());
    if list.len() > if small { 192 } else { 2 }
        && let Some(old) = list.pop_front()
    {
        if let Some(Content::Picture(im, ..)) = w.get_asset::<Content>(&old, cx) {
            cx.drop_image(im, Some(w));
        }
        cx.remove_asset::<Content>(&old);
    }
    w.use_asset::<Content>(&key, cx)
}

#[derive(IntoElement)]
pub struct Thumb(Source, Ink);
impl Thumb {
    pub fn stored(root: &std::path::Path, f: &store::FileRef, p: Ink) -> Self {
        Self(Source::saved(root, f), p)
    }
    pub fn pending(path: &std::path::Path, p: Ink) -> Self {
        Self(Source::pending(path), p)
    }
}
impl RenderOnce for Thumb {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(source, p) = self;
        let ext = source.ext();
        let slot = row().w(px(38.)).h(px(38.)).flex_shrink_0().justify_center();
        let supported = content::picture(&ext) || ext == "pdf";
        let preview = if supported
            || matches!(
                ext.as_str(),
                "txt" | "md" | "csv" | "log" | "json" | "docx" | "xlsx" | "pptx"
            ) && source
                .stored
                .as_ref()
                .is_none_or(|(_, size)| *size <= 8 * 1024 * 1024)
        {
            lookup(source, true, 0, w, cx)
        } else {
            None
        };
        if let Some(Content::Text(lines)) = &preview
            && !lines.is_empty()
        {
            return slot.child(
                col()
                    .w(px(30.))
                    .h(px(37.))
                    .px(px(3.))
                    .py(px(4.))
                    .overflow_hidden()
                    .rounded(px(3.))
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(p.line))
                    .children(lines.lines().filter(|s| !s.is_empty()).take(6).map(|line| {
                        label(line.chars().take(10).collect::<String>(), 3., 0x47474b)
                            .line_height(px(4.))
                            .h(px(4.))
                            .overflow_hidden()
                    })),
            );
        }
        if let Some(Content::Picture(image, width, height, _)) = preview {
            let scale = 38. / width.max(height) as f32;
            let width = (width as f32 * scale).max(1.).round();
            let height = (height as f32 * scale).max(1.).round();
            return slot.child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(4.))
                    .bg(rgb(p.line))
                    .child(
                        img(image)
                            .size_full()
                            .rounded(px(4.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .border_1()
                            .border_color(rgba(if p.dark { 0xffffff22 } else { 0x00000018 }))
                            .rounded(px(4.)),
                    ),
            );
        }
        let color = match ext.as_str() {
            "xlsx" | "xls" | "csv" => 0x17876c,
            "pdf" | "pptx" => 0xd24a40,
            "zip" | "rar" | "7z" => 0xb07418,
            _ if supported => 0x895ac4,
            _ => BLUE,
        };
        slot.child(
            col()
                .w(px(31.))
                .h(px(36.))
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(rgba((color << 8) | 0x1e))
                .child(icon(
                    I::FileText,
                    15.,
                    if p.dark { on_black(color) } else { color },
                ))
                .when(!ext.is_empty(), |d| {
                    d.child(
                        label(
                            ext.chars().take(4).collect::<String>().to_ascii_uppercase(),
                            10.,
                            if p.dark { p.text } else { color },
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                }),
        )
    }
}

#[derive(Clone, Copy)]
pub enum View {
    Open(usize),
    Next(i32),
    Page(i32),
    Zoom,
    Close,
}
pub struct Look {
    files: Vec<Source>,
    index: usize,
    page: u32,
    zoom: bool,
    restore: Option<FocusHandle>,
}
impl Desk {
    fn sources(&self) -> Vec<Source> {
        let root = self.data.blobs(&self.root);
        let stored = |f: &store::FileRef| Source::saved(&root, f);
        match &self.panel {
            Some(Panel::Task(e)) => e
                .task
                .files
                .iter()
                .map(stored)
                .chain(e.paths.iter().map(|p| Source::pending(p)))
                .collect(),
            Some(Panel::Utility(Utility::Version(k))) => {
                let Ok((_, f)) = self.data.file(k) else {
                    return Vec::new();
                };
                std::iter::once(stored(f))
                    .chain(f.history.iter().rev().map(|v| Source {
                        name: f.name.clone(),
                        path: root.join(&v.sha),
                        stored: Some((v.sha.clone(), v.size)),
                    }))
                    .collect()
            }
            None if self.page == Page::Files => self
                .task_view
                .files
                .iter()
                .filter_map(|&(i, j)| self.data.tasks.get(i)?.files.get(j).map(stored))
                .collect(),
            _ => vec![],
        }
    }
    pub fn view_file(&mut self, command: View, w: &mut Window, cx: &mut Cx) {
        match command {
            View::Open(index) => {
                let files = self.sources();
                if index >= files.len() {
                    return;
                }
                self.look = Some(Look {
                    files,
                    index,
                    page: 0,
                    zoom: false,
                    restore: w.focused(cx),
                });
                self.focus.focus(w, cx);
            }
            View::Close => {
                if let Some(look) = self.look.take() {
                    if let Some(handle) = look.restore {
                        handle.focus(w, cx)
                    } else {
                        self.focus.focus(w, cx)
                    }
                }
            }
            _ => {
                let Some(v) = self.look.as_mut() else { return };
                match command {
                    View::Next(n) => {
                        v.index = v
                            .index
                            .saturating_add_signed(n as isize)
                            .min(v.files.len() - 1);
                        v.page = 0;
                        v.zoom = false;
                    }
                    View::Page(n) => v.page = v.page.saturating_add_signed(n),
                    View::Zoom => v.zoom = !v.zoom,
                    _ => {}
                }
            }
        }
        cx.notify();
    }
    pub fn preview_keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) -> bool {
        let key = &e.keystroke;
        if self.look.is_some() {
            if e.is_held && matches!(key.key.as_str(), "space" | "escape") {
                return true;
            }
            let cmd = match key.key.as_str() {
                "escape" | "space" => Some(View::Close),
                "left" | "up" => Some(View::Next(-1)),
                "right" | "down" => Some(View::Next(1)),
                "0" | "=" | "+" | "-" => Some(View::Zoom),
                _ => None,
            };
            if let Some(cmd) = cmd {
                self.view_file(cmd, w, cx)
            }
            return true;
        }
        if !e.is_held
            && key.key == "space"
            && key.modifiers == Modifiers::default()
            && self.page == Page::Files
            && self.panel.is_none()
            && self.focus.is_focused(w)
        {
            self.view_file(View::Open(0), w, cx);
            return true;
        }
        false
    }

    pub fn viewer(&self, w: &mut Window, cx: &mut Cx) -> Div {
        let p = self.ink();
        let v = self.look.as_ref().unwrap();
        let index = v.index;
        let file = &v.files[index];
        let count = v.files.len();
        let content = lookup(file.clone(), false, v.page, w, cx);
        let tool = |id: &'static str, glyph: I, hint: &'static str, command, enabled| {
            button_if(id, Some(glyph), "", Action::Look(command), enabled, cx)
                .size(px(32.))
                .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
        };
        let width = (f32::from(w.viewport_size().width) - 40.).min(1152.);
        let height = (f32::from(w.viewport_size().height) - 48.).min(860.);
        let title = row()
            .h(px(52.))
            .flex_shrink_0()
            .px_3()
            .gap_2()
            .child(tool("look-close", I::X, "关闭预览", View::Close, true))
            .child(
                label(file.name.clone(), 15., p.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .when(count > 1, |d| {
                d.child(tool(
                    "look-prev",
                    I::ChevronLeft,
                    "上一个附件",
                    View::Next(-1),
                    index > 0,
                ))
                .child(label(format!("{} / {}", index + 1, count), 13., p.dim))
                .child(tool(
                    "look-next",
                    I::ChevronRight,
                    "下一个附件",
                    View::Next(1),
                    index + 1 < count,
                ))
            });
        let mut bottom = row().h(px(48.)).flex_shrink_0().px_4().gap_2();
        if let Some((_, size)) = &file.stored {
            bottom = bottom.child(label(file_size(*size), 12., p.dim));
        }
        let stage = col()
            .size_full()
            .items_center()
            .justify_center()
            .overflow_hidden();
        let body = match content {
            Some(Content::Picture(im, iw, ih, pages)) => {
                if file.ext() != "pdf" {
                    bottom = bottom.child(label(format!("{} × {}", iw, ih), 12., p.dim));
                }
                bottom = bottom.child(gap());
                if pages > 1 {
                    bottom = bottom
                        .child(tool(
                            "page-prev",
                            I::ChevronUp,
                            "上一页",
                            View::Page(-1),
                            v.page > 0,
                        ))
                        .child(label(format!("{} / {}", v.page + 1, pages), 13., p.dim))
                        .child(tool(
                            "page-next",
                            I::ChevronDown,
                            "下一页",
                            View::Page(1),
                            v.page + 1 < pages,
                        ));
                }
                bottom = bottom.child(
                    btn(
                        "fit",
                        None,
                        if v.zoom { "适合窗口" } else { "放大" },
                        Action::Look(View::Zoom),
                        cx,
                    )
                    .text_color(rgb(p.accent)),
                );
                let size = im.size(0);
                let (x, y) = (size.width.0 as f32, size.height.0 as f32);
                let fit = ((width - 24.) / x).min((height - 124.) / y).min(1.);
                let scale = if v.zoom { (fit * 2.).max(1.) } else { fit };
                let image = img(im).w(px(x * scale)).h(px(y * scale)).flex_shrink_0();
                div()
                    .id(("look-image", index))
                    .size_full()
                    .overflow_scroll()
                    .child(
                        row()
                            .id("magnify")
                            .min_w_full()
                            .min_h_full()
                            .justify_center()
                            .w(px(x * scale))
                            .h(px(y * scale))
                            .cursor_pointer()
                            .on_click(cx.listener(|s, _, w, cx| s.view_file(View::Zoom, w, cx)))
                            .child(image),
                    )
                    .into_any_element()
            }
            Some(Content::Text(text)) => {
                bottom = bottom.child(gap()).child(label("文本预览", 12., p.dim));
                div()
                    .id(("look-text", index))
                    .size_full()
                    .overflow_y_scroll()
                    .p_5()
                    .text_size(px(15.))
                    .line_height(px(25.))
                    .child(text)
                    .into_any_element()
            }
            Some(Content::Unavailable(reason)) => stage
                .gap_3()
                .child(icon(I::File, 42., p.dim))
                .child(label(reason, 14., p.dim))
                .into_any_element(),
            None => stage
                .child(label("正在读取附件…", 14., p.dim))
                .into_any_element(),
        };
        col()
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000066))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| s.view_file(View::Close, w, cx)),
            )
            .child(
                col()
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(20.))
                    .shadow(p.shadow(true))
                    .bg(rgb(p.paper))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(title)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .bg(rgb(p.bg))
                            .child(body),
                    )
                    .child(bottom),
            )
    }
}
