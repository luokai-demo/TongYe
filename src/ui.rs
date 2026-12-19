use super::*;
use gpui_kit::component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{ContextMenuExt, DropdownMenu},
    tooltip::Tooltip,
};
// Logical pixels. Use the same leading edge for the title, lists and board.
pub const CAPTION: f32 = 64.;
pub const DETAIL_CAPTION: f32 = 48.;
pub const INSET: f32 = 16.;
pub(super) const PAGE_KEYS: [(Page, &str); 6] = [
    (Page::Board, "任务"),
    (Page::Files, "附件"),
    (Page::History, "活动"),
    (Page::Trash, "回收站"),
    (Page::Logs, "数据维护"),
    (Page::Settings, "设置"),
];
pub const SURFACE_RADIUS: f32 = 16.;
const RAIL_INSET: f32 = 8.;
pub(super) fn nested(outer: f32, inset: f32) -> f32 {
    tongye_rust::geometry::inset_radius(outer, inset)
}
const LANE_HEADER: f32 = 48.;
const LANE_PAD: f32 = INSET / 2.;
// Each board slot includes the trailing space, even while dragging.
const CARD_GAP: f32 = 8.;
const CARD_RADIUS: f32 = 12.;
const CHECK_TARGET: f32 = 28.;
const TASK_INDENT: f32 = CHECK_TARGET + 8.;
const TOOL_HEIGHT: f32 = 34.;
pub(crate) const BLUE: u32 = 0x0072e5;
pub(crate) const RED: u32 = 0xd52c30;
pub(crate) const PAPER: u32 = 0xf5f5f7;
pub(crate) const QUIET: u32 = 0xaeaeb2;
pub(crate) const ACCENT: u32 = 0x64b5ff;
pub(crate) const CONTROL: u32 = 0x252527;
pub(crate) const HOVER: u32 = 0x39393d;
pub(crate) const SELECTED: u32 = 0x082b4b;
pub(crate) const SUCCESS: u32 = 0x36d975;
pub(crate) const TODAY: u32 = 0xffb340;
pub(crate) const OVERDUE: u32 = 0xff6961;

// Board colors were chosen against a light background. Retain the hue
// and lift the darkest marks and status dots so they're legible here.
pub(crate) fn on_black(color: u32) -> u32 {
    let [_, r, g, b] = color.to_be_bytes();
    let light = (r as u32 * 3 + g as u32 * 6 + b as u32) / 10;
    let lift = 135_u32.saturating_sub(light);
    let channel = |v: u8| v + (((255 - v as u32) * lift) / (255 - light).max(1)) as u8;
    u32::from_be_bytes([0, channel(r), channel(g), channel(b)])
}

pub(crate) fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

// Read the current position before retargeting so reversing mid-slide
// doesn't snap to the previous destination.
pub(super) fn indicator_at(
    target: f32,
    motion: Option<(f32, Instant)>,
    now: Instant,
    duration: f32,
) -> f32 {
    motion.map_or(target, |(from, start)| {
        let fraction = now.saturating_duration_since(start).as_secs_f32() / duration;
        from + (target - from) * ease(fraction)
    })
}
pub(super) const RAIL_SECONDS: f32 = 0.20;
pub(super) const VIEW_SECONDS: f32 = 0.16;

#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub bg: u32,
    pub paper: u32,
    pub text: u32,
    pub dim: u32,
    pub line: u32,
    pub hover: u32,
    pub soft: u32,
    pub accent: u32,
    pub dark: bool,
}
impl Ink {
    pub fn apply(self, w: &mut Window, cx: &mut App) {
        platform::appearance(w, self.dark);
        Theme::change(
            if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(w),
            cx,
        );
        Theme::update(cx, |theme| {
            theme.radius = px(10.);
            theme.radius_lg = px(16.);
            theme.font_family = "Microsoft YaHei UI".into();
            let colors = &mut theme.colors;
            colors.background = rgb(self.paper).into();
            colors.muted = rgb(self.bg).into();
            colors.primary = rgb(BLUE).into();
            colors.primary_foreground = white();
            colors.primary_hover = rgb(0x0067d5).into();
            colors.primary_active = rgb(0x005bbf).into();
            colors.secondary = rgb(self.bg).into();
            colors.secondary_foreground = rgb(self.text).into();
            colors.secondary_hover = rgb(self.hover).into();
            colors.secondary_active = rgb(self.soft).into();
            colors.danger = rgb(self.danger()).into();
            colors.list_active_border = rgb(self.accent).into();
            colors.scrollbar_thumb = rgba(if self.dark { 0xffffff48 } else { 0x17172440 }).into();
            colors.scrollbar_thumb_hover =
                rgba(if self.dark { 0xffffff7a } else { 0x17172470 }).into();
            colors.popover = rgb(self.elevated()).into();
            colors.popover_foreground = rgb(self.text).into();
            colors.foreground = rgb(self.text).into();
            colors.muted_foreground = rgb(self.dim).into();
            colors.border = rgb(self.line).into();
            colors.input = rgb(if self.dark { 0x444448 } else { 0xd9d9df }).into();
            colors.accent = rgb(self.hover).into();
            colors.accent_foreground = rgb(self.text).into();
            colors.list_hover = rgb(self.hover).into();
            colors.list_active = rgb(self.soft).into();
            colors.ring = rgb(self.accent).into();
            colors.selection = rgba(if self.dark { 0x0a84ff70 } else { 0x007aff42 }).into();
        });
    }
    pub fn elevated(self) -> u32 {
        if self.dark { 0x2c2c2f } else { self.paper }
    }
    pub fn danger(self) -> u32 {
        if self.dark { OVERDUE } else { RED }
    }
    pub fn shadow(self, raised: bool) -> Vec<BoxShadow> {
        let shade = |y, blur, alpha| BoxShadow {
            color: rgba(alpha).into(),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        };
        vec![
            shade(2., 5., if self.dark { 0x42 } else { 0x14 }),
            shade(
                if raised { 10. } else { 6. },
                if raised { 30. } else { 18. },
                match (self.dark, raised) {
                    (true, true) => 0x75,
                    (true, false) => 0x54,
                    (false, true) => 0x30,
                    _ => 0x20,
                },
            ),
        ]
    }
    pub fn rail(self) -> u32 {
        if self.dark { 0x242427 } else { 0xe9eaf0 }
    }
    pub fn success(self) -> u32 {
        if self.dark { SUCCESS } else { 0x159747 }
    }
    pub fn mark(self, color: u32) -> u32 {
        if self.dark { on_black(color) } else { color }
    }
    pub fn date(self, t: &Item) -> (String, u32) {
        if t.due.is_empty() {
            return (String::new(), self.dim);
        }
        self.date_at(t, jiff::Zoned::now().date())
    }
    fn date_at(self, t: &Item, today: jiff::civil::Date) -> (String, u32) {
        let Ok(date) = t.due.parse::<jiff::civil::Date>() else {
            return (t.due.clone(), self.dim);
        };
        let color = if t.done {
            self.dim
        } else if date < today {
            if self.dark { OVERDUE } else { RED }
        } else if date == today {
            if self.dark { TODAY } else { 0x9f5800 }
        } else {
            self.dim
        };
        let label = if date == today {
            "今天".into()
        } else if today.tomorrow().ok() == Some(date) {
            "明天".into()
        } else if date.year() == today.year() {
            format!("{}月{}日", date.month(), date.day())
        } else {
            t.due.clone()
        };
        (label, color)
    }
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                bg: 0x171719,
                paper: 0x232326,
                text: PAPER,
                dim: QUIET,
                line: 0x363638,
                hover: 0x323235,
                soft: 0x0e355b,
                accent: ACCENT,
                dark,
            }
        } else {
            Self {
                bg: 0xf6f6f8,
                paper: 0xffffff,
                text: 0x1c1c1e,
                dim: 0x65656c,
                line: 0xe6e6ea,
                hover: 0xededf2,
                soft: 0xdcebff,
                accent: BLUE,
                dark,
            }
        }
    }
}
pub(crate) fn file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1 << 20 {
        format!("{:.1} KB", bytes as f64 / 1024.)
    } else if bytes < 1 << 30 {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    } else {
        format!("{:.1} GB", bytes as f64 / 1073741824.)
    }
}
pub(crate) fn row() -> Div {
    div().flex().items_center()
}
pub(crate) fn col() -> Div {
    div().flex().flex_col()
}
pub(crate) fn gap() -> Div {
    div().flex_1()
}
pub(crate) fn label(s: impl Into<SharedString>, sz: f32, c: u32) -> Div {
    div().text_size(px(sz)).text_color(rgb(c)).child(s.into())
}
// Give clipped secondary text a way to reveal its value without opening the editor.
pub(super) fn full_text(d: Stateful<Div>, text: &str, size: f32, room: f32) -> Stateful<Div> {
    d.when(text_span(text, size) > room, |d| {
        let text = text.to_owned();
        d.tooltip(move |w, cx| Tooltip::new(text.clone()).max_w(px(360.)).build(w, cx))
    })
}
pub(crate) fn icon(i: I, sz: f32, c: u32) -> Svg {
    svg()
        .path(i.path())
        .size(px(sz))
        .flex_shrink_0()
        .text_color(rgb(c))
}
pub(crate) fn brand(sz: f32) -> Div {
    row()
        .size(px(sz))
        .rounded(px(sz * 0.30))
        .justify_center()
        .bg(rgb(0x435ce0))
        .child(
            row()
                .h(px(sz / 2.))
                .items_start()
                .gap(px(sz / 9.))
                .child(
                    div()
                        .w(px(sz / 6.))
                        .h_full()
                        .rounded(px(sz / 18.))
                        .bg(white()),
                )
                .child(
                    div()
                        .w(px(sz / 6.))
                        .h(px(sz / 3.))
                        .rounded(px(sz / 18.))
                        .bg(white()),
                ),
        )
}
pub fn task_heading(title: &'static str, space: &'static str, dirty: bool, p: Ink) -> Div {
    row()
        .gap_2()
        .whitespace_nowrap()
        .child(label(title, 16., p.text).font_weight(FontWeight::SEMIBOLD))
        .when(!space.is_empty(), |d| {
            d.child(div().w(px(1.)).h(px(13.)).bg(rgb(p.line)))
                .child(label(space, 12., p.dim))
        })
        .when(dirty, |r| {
            r.child(dot(if p.dark { TODAY } else { 0xd78113 }).size(px(6.)))
                .child(label("未保存", 12., p.dim))
        })
}
pub fn signal(color: u32) -> Div {
    row().gap(px(2.)).children(
        [6., 14., 10.]
            .into_iter()
            .map(|h| div().w(px(3.)).h(px(h)).rounded_full().bg(rgb(color))),
    )
}
fn has_details(t: &Item) -> bool {
    !t.files.is_empty() || !t.checks.is_empty() || !t.comments.is_empty() || !t.owner.is_empty()
}
pub(super) fn task_height(t: &Item, narrow: bool) -> u8 {
    let labels =
        (narrow && !t.due.is_empty()) || !t.tags.is_empty() || t.mark > 0 || !t.notes.is_empty();
    let base = match (labels, has_details(t)) {
        (true, true) => 88,
        (true, false) | (false, true) => 68,
        _ => 52,
    };
    base + if wrap_title(t, narrow) { 20 } else { 0 }
}
// A cheap estimate for reserving a second line without shaping offscreen tasks.
pub(super) fn text_span(title: &str, size: f32) -> f32 {
    title
        .chars()
        .take(80)
        .map(|ch| if ch.is_ascii() { 0.54 } else { 1. })
        .sum::<f32>()
        * size
}
fn wrap_title(t: &Item, narrow: bool) -> bool {
    text_span(&t.title, 15.)
        > if narrow {
            154.
        } else if !t.due.is_empty() {
            198.
        } else {
            256.
        }
}

pub fn status_menu<V: 'static>(
    columns: &[Column],
    current: &str,
    p: Ink,
    cx: &Context<V>,
    change: fn(&mut V, Id, &mut Window, &mut Context<V>),
) -> AnyElement {
    let choices = columns
        .iter()
        .map(|c| (c.id.clone(), c.name.clone(), Some(c.color)))
        .collect();
    choice_menu(
        "use-status",
        choices,
        &current.to_owned(),
        "选择状态",
        p,
        cx,
        change,
    )
}

pub fn choice_menu<V: 'static, K: PartialEq + Clone + 'static>(
    key: &'static str,
    choices: Vec<(K, String, Option<u32>)>,
    current: &K,
    fallback: &str,
    p: Ink,
    cx: &Context<V>,
    change: fn(&mut V, K, &mut Window, &mut Context<V>),
) -> AnyElement {
    use gpui_kit::component::menu::PopupMenuItem;
    let current = current.clone();
    let selected = choices.iter().find(|(id, _, _)| *id == current);
    let text = selected.map_or_else(|| fallback.to_owned(), |(_, s, _)| s.clone());
    let view = cx.weak_entity();
    Button::new(key)
        .ghost()
        .rounded(px(16.))
        .pl(px(12.))
        .pr(px(9.))
        .child(
            row()
                .gap(px(6.))
                .when_some(selected.and_then(|(_, _, c)| *c), |d, c| {
                    d.child(dot(p.mark(c)))
                })
                .child(
                    label(
                        text,
                        13.,
                        if selected.is_some() { p.text } else { p.accent },
                    )
                    .max_w(px(174.))
                    .truncate(),
                )
                .child(icon(I::ChevronDown, 14., p.dim)),
        )
        .dropdown_menu(move |mut menu, w, _| {
            menu = menu
                .scrollable(true)
                .min_w(px(184.))
                .max_w(px(320.))
                .max_h(px((f32::from(w.viewport_size().height) * 0.48).min(320.)));
            for (id, title, _) in &choices {
                let view = view.clone();
                let id = id.clone();
                menu = menu.item(
                    PopupMenuItem::new(title.clone())
                        .checked(id == current)
                        .on_click(move |_, w, cx| {
                            let view = view.clone();
                            let id = id.clone();
                            w.defer(cx, move |w, cx| {
                                let _ = view.update(cx, |s, cx| change(s, id, w, cx));
                            });
                        }),
                );
            }
            menu
        })
        .into_any_element()
}
pub fn use_status_menu(columns: &[Column]) -> bool {
    columns.len() > 4
        || columns
            .iter()
            .map(|c| c.name.chars().count())
            .sum::<usize>()
            > 13
}

// Status emblems carry the column color. Only completion controls use an empty ring.
pub fn state_emblem(c: &Column, p: Ink, size: f32) -> Div {
    let color = p.mark(c.color);
    let [_, r, g, b] = color.to_be_bytes();
    let ink = if u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b) > 1600 {
        0x17202a
    } else {
        0xffffff
    };
    row()
        .size(px(size))
        .flex_shrink_0()
        .justify_center()
        .rounded_full()
        .bg(rgb(color))
        .child(icon(
            if c.done { I::CheckCheck } else { I::List },
            even_icon(size * 0.65),
            ink,
        ))
}
pub fn lane_symbol(c: &Column, p: Ink) -> Div {
    state_emblem(c, p, 20.)
}

pub(crate) fn task_circle(done: bool, size: f32, tone: u32, p: Ink) -> Div {
    row()
        .size(px(size))
        .rounded_full()
        .justify_center()
        .when(done, |d| {
            d.bg(rgb(p.success())).child(icon(
                I::Check,
                14.,
                if p.dark { 0x03190b } else { 0xffffff },
            ))
        })
        .when(!done, |d| {
            d.border(px(1.5))
                .border_color(rgb(if p.dark { 0x98989f } else { 0x94949c }))
                .group_hover("task-toggle", move |d| {
                    d.bg(rgba((tone << 8) | 0x22)).border_color(rgb(tone))
                })
                .child(
                    dot(tone)
                        .size(px(8.))
                        .opacity(0.)
                        .group_hover("task-toggle", |d| d.opacity(1.)),
                )
        })
}

pub(crate) fn dot(c: u32) -> Div {
    div().size(px(8.)).rounded_full().bg(rgb(c)).flex_shrink_0()
}

#[derive(IntoElement)]
pub(crate) struct Glyph(pub(crate) I);
impl RenderOnce for Glyph {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        svg()
            .path(self.0.path())
            .size(px(16.))
            .flex_shrink_0()
            .text_color(window.text_style().color)
    }
}
// Keyboard navigation needs a separate highlight that does not resize the hit area.
pub(crate) fn key_stop(d: Stateful<Div>) -> Stateful<Div> {
    d.tab_index(0).focus_visible(|s| {
        s.shadow(vec![BoxShadow {
            color: rgba(0x389affdc).into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(2.),
            inset: false,
        }])
    })
}

pub(crate) fn btn(
    key: impl Into<SharedString>,
    i: Option<I>,
    name: impl Into<SharedString>,
    a: Action,
    cx: &Cx,
) -> Stateful<Div> {
    button_if(key, i, name, a, true, cx)
}

pub(crate) fn button_if(
    key: impl Into<SharedString>,
    i: Option<I>,
    name: impl Into<SharedString>,
    a: Action,
    enabled: bool,
    cx: &Cx,
) -> Stateful<Div> {
    let key: SharedString = key.into();
    let name = name.into();
    let hint = match key.as_ref() {
        "rail-size" => Some("切换紧凑导航"),
        "back-task" => Some("返回任务详情"),
        "primary" if name.is_empty() => Some("新建任务"),
        "up" => Some("上移标识"),
        "down" => Some("下移标识"),
        "drop" => Some("移除标识"),
        "duplicate" => Some("复制任务"),
        "trash" if name.is_empty() => Some("移入回收站"),
        _ if key.starts_with("comment-") => Some("删除这条讨论"),
        "header-minus" => Some("上一行作为表头"),
        "header-plus" => Some("下一行作为表头"),
        "minus" => Some("减少保留天数"),
        "plus" => Some("增加保留天数"),
        "include" => Some("切换是否导入此行"),
        "add-check" => Some("添加检查项"),
        "comment" => Some("发送评论"),
        "rm" => Some("移除"),
        "tick" => Some("切换检查项状态"),
        "done" | "toggle" => Some("切换完成状态"),
        "download" => Some("另存为"),
        "open-history" => Some("打开此版本"),
        "save-history" => Some("另存此版本"),
        "close-panel" => Some("关闭"),
        "space" => Some("空间切换与团队管理"),
        _ => None,
    };
    row()
        .id(key)
        .when(!enabled, |d| d.cursor_default().opacity(0.34))
        .when(enabled, |d| {
            key_stop(d)
                .cursor_pointer()
                .when_some(hint, |d, hint| {
                    d.tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                })
                .hover(|s| s.bg(rgba(0x87879220)))
                .active(|s| s.bg(rgba(0x87879239)).opacity(0.86))
                .on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    s.act(a.clone(), w, cx)
                }))
        })
        .flex_shrink_0()
        .justify_center()
        .h(px(32.))
        // Keep the glyph centered even when callers shrink the target.
        .when(name.is_empty() && i.is_some(), |d| d.w(px(32.)))
        .when(!name.is_empty(), |d| d.px(px(12.)))
        .gap(px(6.))
        .rounded_full()
        .whitespace_nowrap()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .children(i.map(Glyph))
        .when(!name.is_empty(), |d| d.child(name))
}
pub(crate) fn swatch(
    color: u32,
    selected: bool,
    change: Action,
    size: f32,
    cx: &Cx,
) -> Stateful<Div> {
    btn(format!("swatch-{color}"), None, "", change, cx)
        .size(px(size))
        .px_0()
        .child(
            row()
                .size(px(size - 6.))
                .rounded_full()
                .bg(rgb(color))
                .justify_center()
                .when(selected, |d| {
                    d.child(icon(I::Check, even_icon(size * 0.54), 0xffffff))
                }),
        )
        .tooltip(move |w, cx| Tooltip::new(format!("颜色  #{color:06X}")).build(w, cx))
}
pub(crate) fn secondary_button(d: Stateful<Div>, p: Ink) -> Stateful<Div> {
    d.bg(rgb(if p.dark { 0x414144 } else { 0xececf0 }))
        .text_color(rgb(p.text))
        .hover(move |s| s.bg(rgb(if p.dark { 0x4d4d51 } else { 0xe2e2e7 })))
        .active(move |s| {
            s.bg(rgb(if p.dark { 0x59595e } else { 0xd7d7dd }))
                .opacity(1.)
        })
}
pub(crate) fn tinted(d: Stateful<Div>, p: Ink) -> Stateful<Div> {
    d.bg(rgb(p.soft))
        .text_color(rgb(p.accent))
        .hover(move |d| d.bg(rgb(if p.dark { 0x144575 } else { 0xcfe5ff })))
        .active(move |d| {
            d.bg(rgb(if p.dark { 0x185587 } else { 0xbad9fc }))
                .opacity(1.)
        })
}

pub(crate) fn prominent(d: Stateful<Div>, p: Ink, destructive: bool) -> Stateful<Div> {
    let (base, hover, down) = if destructive {
        (RED, 0xc0272c, 0xa62126)
    } else if p.dark {
        (0x0075df, 0x087fec, 0x0068ce)
    } else {
        (BLUE, 0x0068d6, 0x0059b8)
    };
    d.rounded_full()
        .bg(rgb(base))
        .text_color(white())
        .hover(move |d| d.bg(rgb(hover)))
        .active(move |d| d.bg(rgb(down)).opacity(1.))
}
// Keep circular symbols and their hit targets on the same pixel grid.
fn even_icon(size: f32) -> f32 {
    (size * 0.5).round() * 2.
}

// A centered line box includes the side bearings and descender space. For a
// short badge, center the visible glyphs instead, using the actual fallback font.
// A narrow 1 has most of its ink to the right of the measured outline.
// Apply the bearing correction only to numeric runs, never to CJK initials.
fn badge_shift(text: &str, size: f32) -> f32 {
    if text.bytes().all(|b| b == b'1') && !text.is_empty() {
        -size * 0.072
    } else {
        0.
    }
}

fn snapped_center(bounds: Bounds<Pixels>, scale: f32) -> Point<Pixels> {
    let axis = |a: Pixels, b: Pixels| {
        px(((f32::from(a) * scale).round() + (f32::from(a + b) * scale).round()) / (2. * scale))
    };
    point(
        axis(bounds.origin.x, bounds.size.width),
        axis(bounds.origin.y, bounds.size.height),
    )
}

pub(super) fn badge_text(text: String, size: f32, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            let mut font = w.text_style().font();
            font.weight = FontWeight::SEMIBOLD;
            let run = TextRun {
                len: text.len(),
                font,
                color: rgb(color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let center = snapped_center(bounds, w.scale_factor())
                + point(px(badge_shift(&text, size)), px(0.));
            let line = w
                .text_system()
                .shape_line(text.into(), px(size), &[run], None);
            let mut ink: Option<Bounds<Pixels>> = None;
            for run in &line.runs {
                for glyph in run.glyphs.iter() {
                    let Some(ch) = line.text.get(glyph.index..).and_then(|s| s.chars().next())
                    else {
                        continue;
                    };
                    if let Ok(mut rect) =
                        w.text_system()
                            .typographic_bounds(run.font_id, px(size), ch)
                    {
                        rect.origin.x += glyph.position.x;
                        ink = Some(ink.map_or(rect, |all| all.union(&rect)));
                    }
                }
            }
            let height = line.ascent + line.descent;
            // DirectWrite measures up from the baseline, window coordinates point down.
            let offset = ink.map_or(point(line.width * 0.5, height * 0.5), |rect| {
                point(rect.center().x, line.ascent - rect.center().y)
            });
            let _ = line.paint(center - offset, height, TextAlign::Left, None, w, cx);
        },
    )
    .absolute()
    .inset_0()
}

pub(crate) fn remaining_meter(size: f32, count: usize, ratio: f32, finished: bool, p: Ink) -> Div {
    let tint = if finished { p.success() } else { p.accent };
    row()
        .size(px(size))
        .flex_shrink_0()
        .relative()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset_0()
                .child(dial(size, ratio, tint == p.success(), p.dark)),
        )
        .when(finished, |d| {
            d.child(icon(I::Check, even_icon(size * 0.55), tint))
        })
        .when(!finished, |d| {
            let text = if count > 999 {
                "999+".into()
            } else {
                count.to_string()
            };
            let scale = match text.len() {
                1 | 2 => 0.48,
                3 => 0.36,
                _ => 0.28,
            };
            d.child(badge_text(text, (size * scale).round(), p.text))
        })
}

// Both round caps lie inside the completed sector. At 30/31 the remaining
// 11.6 degrees would otherwise disappear under the two ends of a 3 px stroke.
fn progress_angles(progress: f32, radius: f32, weight: f32) -> (f32, f32) {
    let sweep = progress.clamp(0., 1.) * std::f32::consts::TAU;
    let cap = (weight * 0.5 / radius).asin();
    // A very short segment has no room for two round caps.
    if sweep <= 2. * cap {
        (0., sweep)
    } else {
        (cap, sweep - cap)
    }
}

fn dial(size: f32, progress: f32, green: bool, dark: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let center = snapped_center(bounds, w.scale_factor());
            let diameter = f32::from(bounds.size.width.min(bounds.size.height));
            let weight = (diameter * 0.11).clamp(2.5, 3.);
            let radius = (diameter - weight - 1.) * 0.5;
            if radius <= weight {
                return;
            }
            let at = |a: f32| {
                let (sin, cos) = a.sin_cos();
                center + point(px(radius * sin), px(-radius * cos))
            };
            let radii = point(px(radius), px(radius));
            let (track, base, tip) = match (dark, green) {
                (true, false) => (0x487da6, 0x459bff, 0x76e3ff),
                (false, false) => (0x91b2d0, 0x0649d7, 0x008ee9),
                (true, true) => (0x368465, 0x24c66d, 0x78f598),
                (false, true) => (0x83bc9e, 0x087739, 0x21ad62),
            };
            let gradient = linear_gradient(
                345.,
                linear_color_stop(rgb(base), 0.),
                linear_color_stop(rgb(tip), 1.),
            );
            let mut ring = PathBuilder::stroke(px(weight));
            let top = at(0.);
            ring.move_to(top);
            ring.arc_to(radii, px(0.), false, true, at(std::f32::consts::PI));
            ring.arc_to(radii, px(0.), false, true, top);
            ring.close();
            if let Ok(path) = ring.build() {
                w.paint_path(
                    path,
                    if progress >= 1. {
                        gradient
                    } else {
                        rgb(track).into()
                    },
                );
            }
            if progress <= 0. || progress >= 1. {
                return;
            }
            let (start, end) = progress_angles(progress, radius, weight);
            let mut arc = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width: weight,
                line_cap: if start == 0. {
                    LineCap::Butt
                } else {
                    LineCap::Round
                },
                ..Default::default()
            }));
            arc.move_to(at(start));
            arc.arc_to(
                radii,
                px(0.),
                end - start > std::f32::consts::PI,
                true,
                at(end),
            );
            if let Ok(path) = arc.build() {
                w.paint_path(path, gradient);
            }
        },
    )
    .size(px(size))
    .flex_shrink_0()
}

pub fn rule(p: Ink) -> Div {
    div().h(px(1.)).flex_shrink_0().bg(rgb(p.line))
}
pub fn setting_glyph(i: I, color: u32) -> Div {
    row()
        .size(px(26.))
        .rounded(px(7.))
        .bg(rgb(color))
        .justify_center()
        .flex_shrink_0()
        .child(icon(i, 16., 0xffffff))
}
pub fn group(title: &'static str, glyph: I, p: Ink) -> Div {
    col()
        .bg(rgb(p.paper))
        .rounded(px(SURFACE_RADIUS))
        .px_5()
        .py_4()
        .gap_3()
        .child(
            row()
                .gap_2()
                .child(setting_glyph(
                    glyph,
                    match glyph {
                        I::Trash => 0xe55a4f,
                        I::Settings => 0x748192,
                        I::Activity => 0x1baf78,
                        _ => BLUE,
                    },
                ))
                .child(label(title, 15., p.text).font_weight(FontWeight::SEMIBOLD)),
        )
}
pub fn switch(
    key: &'static str,
    title: &'static str,
    on: bool,
    action: Action,
    cx: &Cx,
) -> Stateful<Div> {
    btn(key, None, title, action, cx)
        .px(px(8.))
        .gap_2()
        .when(title.is_empty(), |d| d.hover(|d| d.bg(rgba(0))))
        .group("setting-switch")
        .child(
            row()
                .w(px(38.))
                .h(px(22.))
                .px(px(2.))
                .rounded_full()
                .bg(if on { rgb(0x28b857) } else { rgba(0x82828b72) })
                .group_hover("setting-switch", move |s| {
                    s.bg(if on { rgb(0x1ca64a) } else { rgba(0x82828ba0) })
                })
                .when(on, |d| d.justify_end())
                .child(div().size(px(18.)).bg(white()).rounded_full().shadow_sm()),
        )
}
#[derive(Clone)]
pub(crate) struct Drag {
    pub compact: bool,
    pub card_width: f32,
    pub height: f32,
    pub key: Id,
    pub text: String,
    pub lane: bool,
    pub space: Id,
    pub color: u32,
    pub done: bool,
    pub dark: bool,
    pub source: Id,
    pub grab: std::cell::Cell<(Point<Pixels>, Point<Pixels>)>,
}
// Only animate while the pointer crosses a boundary. GPUI's hover style
// owns the steady state, so recycled virtual rows never retain highlights.
pub(super) struct Highlight {
    at: Instant,
    from: f32,
    over: bool,
}
impl Highlight {
    fn amount(&self) -> f32 {
        let phase = ease(self.at.elapsed().as_secs_f32() / if self.over { 0.10 } else { 0.16 });
        let to = if self.over { 1. } else { 0. };
        self.from + (to - self.from) * phase
    }
}
// Page by whole columns. Width includes the lane's own padding and never
// assumes a fixed sidebar width.
#[derive(Clone, Copy, Debug)]
pub(super) struct Columns {
    start: usize,
    count: usize,
    total: usize,
}
impl Columns {
    fn fit(room: f32, total: usize, offset: usize) -> Self {
        let count = (((room - INSET) / 198.).floor() as usize).max(1).min(total);
        Self {
            start: offset.min(total - count),
            count,
            total,
        }
    }
    fn end(self) -> usize {
        self.start + self.count
    }
    fn overflow(self) -> bool {
        self.total > self.count
    }
    // Find the smallest page shift that brings a match into view.
    // Manual paging remains possible until the next change to the search.
    fn nearest_match(self, matches: impl Iterator<Item = usize>) -> usize {
        matches
            .filter(|&i| i < self.total)
            .map(|i| self.start.clamp((i + 1).saturating_sub(self.count), i))
            .min_by_key(|start| start.abs_diff(self.start))
            .unwrap_or(self.start)
    }
    fn shift(self, amount: isize) -> usize {
        self.start
            .saturating_add_signed(amount)
            .min(self.total - self.count)
    }
}

struct LaneFrame {
    first: bool,
    last: bool,
    viewport: f32,
}

impl LaneFrame {
    // The two outer half-gutters still accept drops and edge paging. Only
    // the painted surface is inset; the cards keep the same coordinates.
    fn edges(&self) -> (f32, f32) {
        (
            if self.first { LANE_PAD } else { 0. },
            if self.last { LANE_PAD } else { 0. },
        )
    }

    fn feedback(
        &self,
        board: &Arc<Board>,
        id: &Id,
        tint: u32,
        p: Ink,
    ) -> impl Iterator<Item = Div> + use<> {
        use std::cmp::Ordering;
        let (left, right) = self.edges();
        let board = board.clone();
        let index = board.settings.columns.iter().position(|c| c.id == *id);
        [Ordering::Equal, Ordering::Less, Ordering::Greater]
            .into_iter()
            .map(move |kind| {
                let data = board.clone();
                div()
                    .absolute()
                    .top_0()
                    .bottom(px(-LANE_PAD))
                    .left(px(left))
                    .right(px(right))
                    .rounded(px(CARD_RADIUS + LANE_PAD))
                    // A separate hitbox lets GPUI apply the parent group's drag
                    // style even when the pointer is in the outer gutter.
                    .group("lane-surface")
                    .can_drop(move |value, _, _| {
                        let Some(d) = value.downcast_ref::<Drag>() else {
                            return kind == Ordering::Equal && value.is::<ExternalPaths>();
                        };
                        if d.space != data.settings.space {
                            return false;
                        }
                        if !d.lane {
                            return kind == Ordering::Equal;
                        }
                        kind != Ordering::Equal
                            && data
                                .settings
                                .columns
                                .iter()
                                .position(|c| c.id == d.key)
                                .zip(index)
                                .is_some_and(|(from, to)| from.cmp(&to) == kind)
                    })
                    .group_drag_over::<ExternalPaths>("lane-drop", |s| {
                        s.bg(rgba((tint << 8) | 0x1a))
                    })
                    .group_drag_over::<Drag>("lane-drop", |s| match kind {
                        Ordering::Equal => {
                            s.bg(rgba((tint << 8) | if p.dark { 0x20 } else { 0x0f }))
                        }
                        Ordering::Less => {
                            s.bg(rgb(p.soft)).border_r_2().border_color(rgb(p.accent))
                        }
                        Ordering::Greater => {
                            s.bg(rgb(p.soft)).border_l_2().border_color(rgb(p.accent))
                        }
                    })
            })
    }
}

pub(super) fn sidebar_width(width: f32, compact: bool) -> f32 {
    if compact {
        58.
    } else {
        ((width - 850.) * 0.14 + 124.).clamp(124., 184.)
    }
}

#[derive(Default)]
struct BoardPosition {
    first: usize,
    lists: std::collections::HashMap<Id, ScrollHandle>,
    table: UniformListScrollHandle,
}

#[derive(Default)]
pub(super) struct BoardView {
    position: BoardPosition,
    before_search: Option<BoardPosition>,
    pub motion: Option<(f32, Instant)>,
    wheel: f32,
    last_wheel: Option<Instant>,
    drag_at: Option<(isize, Instant)>,
    pub(super) reorder: reorder::Reorder,
}

impl BoardView {
    pub(super) fn table(&self) -> &UniformListScrollHandle {
        &self.position.table
    }

    fn filter_changed(&mut self, view: Columns, data: &Board, tasks: &task_view::TaskView) {
        let f = &tasks.filter;
        self.motion = None;
        self.wheel = 0.;
        if f.query.is_empty() {
            if let Some(original) = self.before_search.take() {
                self.position = original;
                return;
            }
            if !f.only_files && !f.hide_done && f.marker.is_none() {
                return;
            }
        } else if self.before_search.is_none() {
            self.before_search = Some(std::mem::take(&mut self.position));
        }
        let matches = data
            .settings
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| !tasks.lanes[&c.id].rows.is_empty())
            .map(|(i, _)| i);
        self.position = BoardPosition {
            first: view.nearest_match(matches),
            ..Default::default()
        };
    }
}

impl Desk {
    pub(crate) fn highlight(
        &self,
        d: Stateful<Div>,
        key: String,
        color: u32,
        cx: &Cx,
    ) -> Stateful<Div> {
        let fade = self.highlights.get(&key).map(|h| h.amount());
        let d = if let Some(level) = fade {
            d.bg(rgba((color << 8) | (level * 255.).round() as u32))
        } else {
            d.hover(move |style| style.bg(rgb(color)))
        };
        d.on_hover(cx.listener(move |s, over: &bool, _, cx| {
            let from = s
                .highlights
                .get(&key)
                .map_or(if *over { 0. } else { 1. }, Highlight::amount);
            s.highlights.insert(
                key.clone(),
                Highlight {
                    at: Instant::now(),
                    from,
                    over: *over,
                },
            );
            cx.notify();
        }))
    }
    fn columns(&self, w: &Window) -> Columns {
        Columns::fit(
            f32::from(w.viewport_size().width) - self.rail_width(w),
            self.data.settings.columns.len(),
            self.board_view.position.first,
        )
    }
    pub(super) fn reveal(&mut self, index: usize, w: &Window, cx: &mut Cx) {
        let view = self.columns(w);
        let start = index.min(view.total - view.count);
        if start != view.start {
            let direction = if start > view.start { 1. } else { -1. };
            self.board_view.motion = Some((direction, Instant::now()));
            self.board_view.position.first = start;
            cx.notify();
        }
    }
    fn wheel_columns(&mut self, ev: &ScrollEvent, header: bool, w: &Window, cx: &mut Cx) {
        let view = self.columns(w);
        if !view.overflow() || self.panel.is_some() {
            return;
        }
        let delta = ev.delta.pixel_delta(px(24.));
        let dx = if delta.x.abs() > delta.y.abs() {
            delta.x
        } else if header || ev.modifiers.shift {
            delta.y
        } else {
            return;
        };
        cx.stop_propagation();
        let state = &mut self.board_view;
        if state
            .last_wheel
            .is_none_or(|at| at.elapsed().as_millis() > 220)
            || state.wheel.signum() != f32::from(dx).signum()
        {
            state.wheel = 0.;
        }
        state.last_wheel = Some(Instant::now());
        state.wheel += f32::from(dx);
        if state.wheel.abs() >= if ev.delta.precise() { 76. } else { 20. } {
            let by = if state.wheel < 0. { 1 } else { -1 };
            state.wheel = 0.;
            self.reveal(view.shift(by), w, cx);
        }
    }
    fn column_nav(&self, view: Columns, tiny: bool, cx: &Cx) -> Stateful<Div> {
        let p = self.ink();
        let arrow = |id: &'static str, icon_name, by, hint: &'static str| {
            let next = view.shift(by);
            row()
                .id(id)
                .size(px(if tiny { 26. } else { 30. }))
                .rounded_full()
                .justify_center()
                .child(icon(icon_name, 16., p.text))
                .when(next == view.start, |d| d.opacity(0.28))
                .when(next != view.start, |d| {
                    key_stop(d)
                        .cursor_pointer()
                        .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                        .hover(move |d| d.bg(rgb(p.paper)))
                        .active(move |d| d.bg(rgb(p.soft)))
                        .on_click(cx.listener(move |s, _, w, cx| s.reveal(next, w, cx)))
                })
        };
        row()
            .id("status-navigation")
            .rounded_full()
            .p(px(2.))
            .flex_shrink_0()
            .bg(rgb(p.line))
            .on_scroll(cx.listener(|s, e, w, cx| s.wheel_columns(e, true, w, cx)))
            .child(arrow("prev-lane", I::ChevronLeft, -1, "上一列"))
            .child(
                Button::new("choose-column")
                    .ghost()
                    .rounded(px(16.))
                    .h(px(if tiny { 26. } else { 30. }))
                    .px(px(4.))
                    .tooltip("跳转到状态")
                    .child(label(
                        if tiny {
                            format!("{}–{}/{}", view.start + 1, view.end(), view.total)
                        } else {
                            format!("{}–{} / {}", view.start + 1, view.end(), view.total)
                        },
                        12.,
                        p.text,
                    ))
                    .dropdown_menu_with_anchor(
                        Anchor::TopLeft,
                        menus::columns(cx, view.start..view.end()),
                    ),
            )
            .child(arrow("next-lane", I::ChevronRight, 1, "下一列"))
    }

    pub fn ink(&self) -> Ink {
        Ink::new(self.data.settings.dark)
    }
    pub fn create(&self) -> Action {
        self.data
            .settings
            .columns
            .first()
            .map(|c| Action::New(c.id.clone()))
            .unwrap_or(Action::Lane(String::new()))
    }
    pub fn avatar(&self, size: f32) -> Div {
        let prefs = &self.data.settings.prefs;
        let path = prefs["avatar"]
            .as_str()
            .filter(|s| {
                s.strip_prefix("avatar-")
                    .and_then(|s| s.strip_suffix(".png"))
                    .is_some_and(|key| uuid::Uuid::parse_str(key).is_ok())
            })
            .map(|s| self.personal_root.join(s));
        row()
            .size(px(size))
            .flex_shrink_0()
            .rounded_full()
            .justify_center()
            .relative()
            .bg(rgb(if self.ink().dark { 0x394e78 } else { 0xcddaff }))
            .child(if let Some(path) = path {
                img(path)
                    .size(px(size))
                    .rounded_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            } else {
                badge_text(
                    self.data
                        .settings
                        .name
                        .trim()
                        .chars()
                        .next()
                        .unwrap_or('我')
                        .to_string(),
                    (size * 0.44).round(),
                    if self.ink().dark { 0xe3ebff } else { 0x294789 },
                )
                .into_any_element()
            })
    }
    pub(super) fn rail_width(&self, w: &Window) -> f32 {
        sidebar_width(w.viewport_size().width.into(), self.compact)
    }

    fn sidebar(&self, w: &Window, cx: &Cx) -> Div {
        let small = self.compact;
        let width = self.rail_width(w);
        let full = width >= 154.;
        let nav = [
            (I::ListChecks, "任务", Page::Board),
            (I::FolderOpen, "附件", Page::Files),
            (I::Activity, "活动", Page::History),
            (I::Trash, "回收站", Page::Trash),
        ];
        let p = self.ink();
        let step = 40.;
        let (done, all) = self.task_view.completion;
        let island = self.island.is_some();
        let rail = p.rail();
        let hover = if p.dark { 0x343438 } else { 0xdddfe4 };
        let selected_bg = if p.dark { 0x164570 } else { 0xd1e6ff };
        let active = if p.dark { 0xb8dcff } else { 0x005fbe };
        let inset = if small { 4. } else { RAIL_INSET };
        let rail_radius = nested(platform::MAIN_RADIUS, RAIL_INSET);
        let selection_radius = nested(rail_radius, inset);
        let indicator = nav.iter().position(|v| v.2 == self.page).map(|index| {
            let to = index as f32;
            let at = indicator_at(to, self.rail_from, Instant::now(), RAIL_SECONDS);
            row()
                .absolute()
                .top(px(step * at + 2.))
                .left_0()
                .right_0()
                .h(px(step - 4.))
                .rounded(px(selection_radius))
                .bg(rgb(selected_bg))
        });
        let resize = btn(
            "rail-size",
            Some(if small {
                I::PanelLeftOpen
            } else {
                I::PanelLeftClose
            }),
            "",
            Action::ToggleMenu,
            cx,
        )
        .text_color(rgb(p.dim))
        .hover(move |d| d.bg(rgb(hover)));
        let account = matches!(self.page, Page::Settings | Page::Logs);
        let name = self.data.settings.name.trim();
        let name = if name.is_empty() { "我" } else { name };
        col()
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .p(px(8.))
            .pr_0()
            .child(
                col()
                    .size_full()
                    .bg(rgb(rail))
                    .rounded(px(rail_radius))
                    .px(px(inset))
                    .pb(px(8.))
                    .child(
                        row()
                            .h(px(CAPTION - 16.))
                            .flex_shrink_0()
                            .when(small, |d| d.justify_center())
                            .when(!small, |d| {
                                d.pl(px(if full { 8. } else { 6. }))
                                    .gap(px(8.))
                                    .child(brand(if full { 26. } else { 20. }).flex_shrink_0())
                                    .child(
                                        label("同页", if full { 16. } else { 14. }, p.text)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(gap())
                            })
                            .child(resize),
                    )
                    .child(
                        col()
                            .relative()
                            .w_full()
                            .mt(px(12.))
                            .children(indicator)
                            .children(nav.into_iter().map(|(i, title, page)| {
                                let selected = page == self.page;
                                let color = if selected { active } else { p.text };
                                row()
                                    .id(title)
                                    .map(key_stop)
                                    .when(small || (page == Page::Board && all > 0), |d| {
                                        d.tooltip(move |w, cx| {
                                            Tooltip::new(if page == Page::Board && all > 0 {
                                                format!("剩余 {} 项 · 已完成 {done} 项", all - done)
                                            } else {
                                                title.to_owned()
                                            })
                                            .build(w, cx)
                                        })
                                    })
                                    .w_full()
                                    .h(px(step - 4.))
                                    .my(px(2.))
                                    .rounded(px(selection_radius))
                                    .gap(px(if full { 12. } else { 8. }))
                                    .cursor_pointer()
                                    .when(small, |d| d.justify_center())
                                    .when(!small, |d| d.px(px(if full { 12. } else { 8. })))
                                    .when(!selected, |d| {
                                        self.highlight(d, title.to_owned(), hover, cx)
                                    })
                                    .active(|d| d.opacity(0.65))
                                    .child(icon(i, 18., if selected { active } else { p.dim }))
                                    .when(!small, |d| {
                                        d.child(label(title, 14., color).font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        }))
                                    })
                                    .when(!small && page == Page::Board && all > 0, |d| {
                                        d.child(gap()).child(remaining_meter(
                                            24.,
                                            all - done,
                                            self.ratio((done, all)),
                                            done == all,
                                            p,
                                        ))
                                    })
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.act(Action::Nav(page), w, cx)
                                    }))
                            })),
                    )
                    .child(gap())
                    .child(
                        row()
                            .id("island")
                            .map(key_stop)
                            .h(px(38.))
                            .rounded(px(selection_radius))
                            .gap(px(if full { 12. } else { 8. }))
                            .cursor_pointer()
                            .when(small, |d| d.justify_center())
                            .when(!small, |d| d.px(px(if full { 12. } else { 8. })))
                            .tooltip(move |w, cx| {
                                Tooltip::new(if island {
                                    "隐藏灵动岛"
                                } else {
                                    "显示灵动岛"
                                })
                                .build(w, cx)
                            })
                            .map(|d| self.highlight(d, "island".into(), hover, cx))
                            .active(|d| d.opacity(0.72))
                            .child(row().w(px(18.)).justify_center().child(signal(if island {
                                p.accent
                            } else {
                                p.dim
                            })))
                            .when(!small, |d| d.child(label("灵动岛", 14., p.text)))
                            .when(island && full, |d| {
                                d.child(gap()).child(dot(p.accent).size(px(6.)))
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.act(Action::Island, w, cx))),
                    )
                    .child(div().mx(px(8.)).my(px(8.)).h(px(1.)).bg(rgba(0x80808832)))
                    .child(
                        row()
                            .id("me")
                            .map(key_stop)
                            .when(small, |d| {
                                d.tooltip(|w, cx| Tooltip::new("设置").build(w, cx))
                            })
                            .h(px(if small { 42. } else { 54. }))
                            .gap(px(if full { 8. } else { 6. }))
                            .rounded(px(selection_radius))
                            .cursor_pointer()
                            .when(small, |d| d.justify_center())
                            .when(!small, |d| d.px(px(if full { 4. } else { 2. })))
                            .when(account, |d| d.bg(rgb(selected_bg)))
                            .when(!account, |d| self.highlight(d, "me".into(), hover, cx))
                            .active(|d| d.opacity(0.72))
                            .child(self.avatar(if full { 34. } else { 30. }))
                            .when(!small, |d| {
                                d.child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            label(
                                                name.to_owned(),
                                                14.,
                                                if account { active } else { p.text },
                                            )
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate(),
                                        )
                                        .child(label(
                                            "设置",
                                            12.,
                                            if account { active } else { p.dim },
                                        )),
                                )
                            })
                            .on_click(
                                cx.listener(|s, _, w, cx| {
                                    s.act(Action::Nav(Page::Settings), w, cx)
                                }),
                            ),
                    ),
            )
    }
    fn window_controls(&self, w: &Window, cx: &Cx) -> Div {
        let p = self.ink();
        let control = |i: I, key: &'static str| {
            row()
                .id(key)
                .justify_center()
                .w(px(if w.viewport_size().width < px(1000.) {
                    36.
                } else {
                    42.
                }))
                .h(px(32.))
                .rounded_full()
                .text_color(rgb(p.dim))
                .cursor_pointer()
                .tooltip(move |w, cx| {
                    Tooltip::new(match key {
                        "close" => "关闭",
                        "min" => "最小化",
                        _ if w.is_maximized() => "还原",
                        _ => "最大化",
                    })
                    .build(w, cx)
                })
                .when(key == "close", |d| {
                    d.hover(|s| s.bg(rgb(RED)).text_color(white()))
                        .active(|s| s.bg(rgb(0xad202a)).text_color(white()))
                })
                .when(key != "close", |d| {
                    self.highlight(d, key.to_owned(), p.line, cx)
                        .active(|d| d.opacity(0.64))
                })
                .child(Glyph(i))
                .on_click(cx.listener(move |s, _, w, cx| match key {
                    "close" => {
                        if s.can_close(w, cx) {
                            w.remove_window()
                        }
                    }
                    "zoom" => platform::maximize(w, !w.is_maximized()),
                    _ => w.minimize_window(),
                }))
        };
        row()
            .pr(px(8.))
            .flex_shrink_0()
            .child(control(I::Minus, "min"))
            .child(control(
                if w.is_maximized() { I::Copy } else { I::Square },
                "zoom",
            ))
            .child(control(I::X, "close"))
    }
    fn bar(&self, w: &Window, cx: &Cx) -> Div {
        let p = self.ink();
        let room = f32::from(w.viewport_size().width) - self.rail_width(w);
        let columns = self.columns(w);
        // Reserve the same sizes in both views, even when the paging control is hidden.
        let paged = self.page == Page::Board && columns.overflow();
        let slim = room < if paged { 960. } else { 868. };
        let tiny = paged && room < 858.;
        let drag_zone = || {
            gap()
                .h_full()
                .min_w(px(12.))
                .window_control_area(WindowControlArea::Drag)
        };
        if self.secondary.is_some() {
            let versions = matches!(self.panel, Some(Panel::Utility(Utility::Version(..))));
            return row()
                .w_full()
                .h(px(DETAIL_CAPTION))
                .rounded_t(px(platform::frame_radius(w)))
                .bg(rgb(p.paper))
                .pl(px(if versions { 8. } else { 20. }))
                .gap_2()
                .when(versions, |r| {
                    r.child(
                        btn("back-task", Some(I::ChevronLeft), "", Action::Cancel, cx)
                            .text_color(rgb(p.accent)),
                    )
                })
                .child(
                    task_heading(
                        if versions {
                            "附件版本"
                        } else {
                            "任务详情"
                        },
                        self.space_label(),
                        self.dirty(cx),
                        p,
                    )
                    .h_full()
                    .flex_1()
                    .window_control_area(WindowControlArea::Drag),
                )
                .child(self.window_controls(w, cx));
        }
        let search = matches!(
            self.page,
            Page::Board | Page::Files | Page::Trash | Page::History
        );
        let update = self.team["updates"]["version"].is_string()
            && self.team["updates"]["acknowledged"] != true;
        let lan = self.team["enabled"] == true;
        let members = self.team["members"]
            .as_array()
            .map_or(0, |m| m.iter().filter(|m| m["online"] == true).count());
        let board = self.page == Page::Board;
        let wide = room >= if paged { 1160. } else { 1040. } && !update;
        let segment = if wide { 68. } else { 36. };
        let slide = indicator_at(
            if self.list { 1. } else { 0. },
            self.list_motion,
            Instant::now(),
            VIEW_SECONDS,
        );
        let filtered = self.marker_filter.is_some() || self.hide_done || self.only_files;
        let view = |id: &'static str, i, yes| {
            btn(
                id,
                Some(i),
                if wide { id } else { "" },
                Action::List(id == "列表"),
                cx,
            )
            .w(px(segment))
            .rounded_full()
            .h(px(28.))
            .px_0()
            .when(!wide, |d| {
                d.tooltip(move |w, cx| Tooltip::new(id).build(w, cx))
            })
            .text_color(rgb(if yes { p.text } else { p.dim }))
            .when(yes, |d| {
                d.font_weight(FontWeight::SEMIBOLD)
                    .hover(|d| d.bg(rgba(0)))
                    .cursor_default()
            })
        };
        let muted = if p.dark { 0x28282a } else { 0xe6e6eb };
        let summary = match self.page {
            Page::Board => String::new(),
            Page::Files => format!("{} 份附件", self.task_view.file_count),
            Page::Trash => format!(
                "{} 条已回收任务",
                self.data.tasks.len() - self.task_view.completion.1
            ),
            Page::History => format!("最近 {} 条活动", self.data.log.len()),
            Page::Settings => format!("同页  {}  ·  Windows x64", env!("CARGO_PKG_VERSION")),
            Page::Logs => format!(
                "{} 条任务   {} 份附件内容",
                self.data.tasks.len(),
                self.task_view.blob_count
            ),
        };
        let space_hint = if !lan {
            "切换空间 · 团队与设备".to_string()
        } else {
            format!("切换空间 · 局域网已开启，{members} 位成员在线")
        };
        row()
            .h(px(CAPTION))
            .flex_shrink_0()
            .pl(px(if tiny { 4. } else { INSET - 8. }))
            .gap(px(if tiny {
                4.
            } else if slim {
                6.
            } else {
                8.
            }))
            .whitespace_nowrap()
            .child(
                btn("space", None, self.space_label(), action(Op::Team), cx)
                    .tooltip(move |w, cx| Tooltip::new(space_hint.clone()).build(w, cx))
                    .pl(px(8.))
                    .pr(px(5.))
                    .gap(px(4.))
                    .rounded(px(10.))
                    .text_size(px(if tiny {
                        15.
                    } else if board {
                        19.
                    } else {
                        13.
                    }))
                    .font_weight(if board {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(rgb(if board { p.text } else { p.dim }))
                    .when(lan, |d| d.child(dot(0x18aa81)))
                    .child(icon(I::ChevronDown, 14., p.dim))
                    .hover(move |d| d.bg(rgb(p.hover))),
            )
            .when(self.page == Page::Logs, |d| {
                d.child(icon(I::ChevronRight, 14., p.dim)).child(
                    btn(
                        "settings-back",
                        None,
                        "设置",
                        Action::Nav(Page::Settings),
                        cx,
                    )
                    .px_2()
                    .text_color(rgb(p.accent))
                    .tooltip(|w, cx| Tooltip::new("返回设置").build(w, cx)),
                )
            })
            .when(!board, |d| {
                d.child(icon(I::ChevronRight, 14., p.dim)).child(
                    label(
                        if self.page == Page::Logs {
                            "数据维护"
                        } else {
                            self.title()
                        },
                        17.,
                        p.text,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
            })
            .when(!board && !slim, |d| d.child(label(summary, 12., p.dim)))
            .when(board, |d| {
                d.child(
                    row()
                        .relative()
                        .rounded_full()
                        .p(px(3.))
                        .flex_shrink_0()
                        .bg(rgb(muted))
                        .child(
                            div()
                                .absolute()
                                .left(px(3. + segment * slide))
                                .top(px(3.))
                                .w(px(segment))
                                .h(px(28.))
                                .rounded_full()
                                .bg(rgb(if p.dark { 0x505055 } else { p.paper }))
                                .shadow_sm(),
                        )
                        .child(view("看板", I::Columns3, !self.list))
                        .child(view("列表", I::List, self.list)),
                )
            })
            .when(paged && !self.list, |d| {
                d.child(self.column_nav(columns, tiny, cx))
            })
            .child(drag_zone())
            .when(update, |d| {
                d.child(
                    btn(
                        "update",
                        Some(I::Download),
                        if wide { "新版本" } else { "" },
                        action(Op::Team),
                        cx,
                    )
                    .text_color(rgb(p.accent)),
                )
            })
            .when(self.pending && !search, |d| {
                d.child(gpui_kit::component::spinner::Spinner::new().color(rgb(p.accent).into()))
            })
            .when(search, |d| {
                let focus = self.search.focus_handle(cx).is_focused(w);
                d.child(
                    row()
                        .id("search-frame")
                        .w(px(if tiny {
                            165.
                        } else if slim {
                            188.
                        } else {
                            (room * 0.22).clamp(208., 288.)
                        }))
                        .h(px(TOOL_HEIGHT))
                        .rounded_full()
                        .bg(rgb(if focus { p.paper } else { muted }))
                        .border_1()
                        .border_color(rgb(if focus { p.accent } else { muted }))
                        .when(!focus, |d| {
                            d.hover(move |d| d.border_color(rgba(0x85858b66)))
                        })
                        .pl(px(11.))
                        .pr(px(if board { 1. } else { 10. }))
                        .child(
                            row()
                                .id("search-hint")
                                .tooltip(|w, cx| Tooltip::new("搜索").build(w, cx))
                                .size(px(16.))
                                .justify_center()
                                .when(!self.pending, |d| d.child(icon(I::Search, 16., p.dim)))
                                .when(self.pending, |d| {
                                    d.child(
                                        gpui_kit::component::spinner::Spinner::new()
                                            .small()
                                            .color(rgb(p.accent).into()),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(Input::new(&self.search).appearance(false).cleanable(true)),
                        )
                        .when(board, |d| {
                            d.child(
                                Button::new("query-options")
                                    .ghost()
                                    .rounded(px(15.))
                                    .size(px(30.))
                                    .p_0()
                                    .tooltip(if filtered {
                                        "筛选已启用"
                                    } else {
                                        "筛选任务"
                                    })
                                    .child(
                                        row()
                                            .size(px(26.))
                                            .justify_center()
                                            .rounded_full()
                                            .when(filtered, |d| d.bg(rgb(BLUE)))
                                            .child(icon(
                                                I::SlidersHorizontal,
                                                16.,
                                                if filtered { 0xffffff } else { p.dim },
                                            )),
                                    )
                                    .dropdown_menu_with_anchor(
                                        Anchor::TopRight,
                                        menus::filters(cx),
                                    ),
                            )
                        }),
                )
            })
            .map(|d| match self.page {
                Page::Trash => d.child(
                    btn(
                        "trash-attachments",
                        Some(I::Paperclip),
                        "已回收附件",
                        action(Op::TrashFiles),
                        cx,
                    )
                    .text_color(rgb(p.accent)),
                ),
                Page::Files => d
                    .child(
                        btn(
                            "paste-files",
                            Some(I::Clipboard),
                            "粘贴",
                            Action::PasteFiles,
                            cx,
                        )
                        .text_color(rgb(p.accent)),
                    )
                    .child(
                        btn(
                            "open-root",
                            Some(I::FolderOpen),
                            "资料目录",
                            Action::ShowData,
                            cx,
                        )
                        .text_color(rgb(p.dim)),
                    ),
                Page::Board => d
                    .child(
                        Button::new("board-actions")
                            .ghost()
                            .size(px(TOOL_HEIGHT))
                            .p_0()
                            .rounded(px(16.))
                            .tooltip("新建状态或导入表格")
                            .child(icon(I::Ellipsis, 16., p.dim))
                            .dropdown_menu_with_anchor(Anchor::TopRight, menus::more(cx)),
                    )
                    .child(prominent(
                        btn(
                            "primary",
                            Some(I::Plus),
                            if slim {
                                ""
                            } else if self.data.settings.columns.is_empty() {
                                "新建状态"
                            } else {
                                "新建任务"
                            },
                            self.create(),
                            cx,
                        )
                        .h(px(TOOL_HEIGHT))
                        .when(slim, |d| d.w(px(TOOL_HEIGHT)))
                        .when(!slim, |d| d.px(px(14.))),
                        p,
                        false,
                    )),
                _ => d,
            })
            .child(self.window_controls(w, cx))
    }
    pub fn title(&self) -> &'static str {
        match self.page {
            Page::Board => "任务大厅",
            Page::Files => "附件库",
            Page::History => "活动记录",
            Page::Trash => "回收站",
            Page::Settings => "设置",
            Page::Logs => "日志维护",
        }
    }
    pub fn ratio(&self, (done, all): (usize, usize)) -> f32 {
        let goal = done as f32 / all.max(1) as f32;
        if let Some((from, at)) = self.progress {
            let t = (at.elapsed().as_secs_f32() / 0.36).min(1.);
            goal + (from - goal) * (1. - t).powi(3)
        } else {
            goal
        }
    }
    pub(crate) fn task_toggle(&self, t: &Item, cx: &Cx) -> Stateful<Div> {
        let p = self.ink();
        let tone = self.data.column(&t.col).map_or(p.dim, |c| p.mark(c.color));
        let done = t.done;
        let size = self
            .pulse
            .as_ref()
            .filter(|(id, _)| *id == t.id)
            .map_or(18., |(_, at)| {
                let phase = (at.elapsed().as_secs_f32() / 0.25).min(1.);
                18. + 3. * (phase * std::f32::consts::PI).sin()
            });
        btn(
            "check",
            None,
            "",
            Action::Run(Command::Toggle(t.id.clone())),
            cx,
        )
        .group("task-toggle")
        .size(px(CHECK_TARGET))
        .px_0()
        .rounded_full()
        .hover(|s| s.bg(rgba(0)))
        .tooltip(move |w, cx| {
            Tooltip::new(if done {
                "标为未完成"
            } else {
                "标记完成"
            })
            .build(w, cx)
        })
        .child(task_circle(done, size, tone, p))
    }

    pub(crate) fn caption(&self, t: &Item, width: f32) -> Option<Div> {
        let p = self.ink();
        let idx = t.mark.wrapping_sub(1);
        let mark = self
            .data
            .settings
            .marks
            .get(idx)
            .zip(self.data.settings.colors.get(idx));
        if mark.is_none() && t.tags.is_empty() && t.notes.is_empty() {
            return None;
        }
        let text = if t.tags.is_empty() {
            t.notes.lines().next().unwrap_or("").to_owned()
        } else {
            t.tags
                .iter()
                .map(|tag| format!("#{}", tag.trim_start_matches('#')))
                .collect::<Vec<_>>()
                .join("  ")
        };
        let available = width - mark.map_or(0., |(name, _)| 26. + text_span(name, 12.).min(68.));
        Some(
            row()
                .gap(px(8.))
                .overflow_hidden()
                .children(mark.map(|(name, &color)| {
                    row()
                        .gap(px(5.))
                        .flex_shrink_0()
                        .child(icon(I::Flag, 13., p.mark(color)))
                        .child(full_text(
                            label(name.clone(), 12., p.dim)
                                .max_w(px(68.))
                                .truncate()
                                .id("marker-name"),
                            name,
                            12.,
                            68.,
                        ))
                }))
                .child(
                    label(
                        text.clone(),
                        12.,
                        if !t.done && !t.tags.is_empty() {
                            p.accent
                        } else {
                            p.dim
                        },
                    )
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .id("task-caption")
                    .map(|d| full_text(d, &text, 12., available)),
                ),
        )
    }
    pub(super) fn file_target(&self, row: Stateful<Div>, key: Id, cx: &Cx) -> Stateful<Div> {
        if self.pending || self.panel.is_some() {
            return row;
        }
        let p = self.ink();
        row.drag_over::<ExternalPaths>(move |style, _, _, _| {
            style.bg(rgb(p.soft)).border_color(rgb(p.accent)).border_1()
        })
        .on_drop(cx.listener(move |s, paths: &ExternalPaths, _, cx| {
            if !s.pending
                && s.panel.is_none()
                && let Ok(task) = s.data.item(&key)
            {
                s.run(Command::Save(
                    Box::new(task.clone()),
                    paths.paths().to_vec(),
                ));
                cx.notify();
            }
        }))
    }

    fn card(&self, t: &Item, height: f32, width: f32, cx: &Cx) -> Div {
        let tight = width < 300.;
        let stacked = width < 238. && !t.due.is_empty();
        let wrap = wrap_title(t, width < 238.);
        let span = text_span(&t.title, 15.);
        let text_room = width
            - if tight { 52. } else { 60. }
            - if !stacked && !t.due.is_empty() {
                76.
            } else {
                0.
            };
        let clipped = span > text_room * if wrap { 1.92 } else { 1. };
        // Avoid a lone final ideograph on a second line in a narrow column.
        let balance = if wrap
            && span > text_room
            && span < text_room * 1.32
            && t.title.chars().all(|ch| !ch.is_ascii())
        {
            (text_room - span * 0.62).max(0.)
        } else {
            0.
        };
        let p = self.ink();
        let id = t.id.clone();
        let key = t.id.clone();
        let landing = self.board_view.reorder.landing(&t.id);
        let selected = matches!(&self.panel, Some(Panel::Task(e)) if e.task.id==t.id);
        let (due, tint) = p.date(t);
        let title = t.title.clone();
        let date = t.due.clone();
        let details = has_details(t);
        let inset = if tight { 8. } else { 12. };
        let caption = self.caption(
            t,
            width
                - 2. * inset
                - TASK_INDENT
                - if stacked {
                    text_span(&due, 12.) + 7.
                } else {
                    0.
                },
        );
        let date_label = || {
            let date = date.clone();
            label(due.clone(), 12., tint)
                .id("due")
                .tooltip(move |w, cx| Tooltip::new(date.clone()).build(w, cx))
                .flex_shrink_0()
                .whitespace_nowrap()
                .mr(px(3.))
        };
        div()
            .h(px(height - CARD_GAP))
            .w_full()
            .rounded(px(CARD_RADIUS))
            .bg(rgb(p.paper))
            .child(
                col()
                    .id(SharedString::from(id.clone()))
                    .tab_index(0)
                    .focus_visible(move |s| s.bg(rgb(p.soft)))
                    .size_full()
                    .relative()
                    .cursor_pointer()
                    .px(px(inset))
                    .justify_center()
                    .rounded(px(CARD_RADIUS))
                    .when(selected, |d| d.bg(rgb(p.soft)))
                    .when(!selected, |d| self.highlight(d, t.id.clone(), p.hover, cx))
                    .map(|d| self.file_target(d, key.clone(), cx))
                    .active(move |s| s.bg(rgb(p.soft)))
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.act(Action::Edit(id.clone()), w, cx)),
                    )
                    .on_drag(
                        Drag {
                            compact: self.compact,
                            card_width: width,
                            key: key.clone(),
                            height,
                            text: t.title.clone(),
                            lane: false,
                            space: self.data.settings.space.clone(),
                            grab: Default::default(),
                            source: t.col.clone(),
                            done: t.done,
                            dark: p.dark,
                            color: self.data.column(&t.col).map_or(p.accent, |c| c.color),
                        },
                        reorder::lift,
                    )
                    .when(landing > 0., |d| {
                        d.bg(rgba((p.accent << 8) | (landing * 48.) as u32))
                            .rounded(px(CARD_RADIUS))
                            .opacity(1. - 0.28 * landing)
                    })
                    .child(
                        row()
                            .gap(px(TASK_INDENT - CHECK_TARGET))
                            .when(wrap, |r| r.items_start())
                            .child(self.task_toggle(t, cx))
                            .child(
                                label(t.title.clone(), 15., if t.done { p.dim } else { p.text })
                                    .font_weight(if t.done {
                                        FontWeight::NORMAL
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .when(!wrap, |d| d.truncate())
                                    .when(wrap, |d| {
                                        d.line_height(px(21.))
                                            .pt(px(3.))
                                            .pr(px(balance))
                                            .line_clamp(2)
                                    })
                                    .min_w_0()
                                    .flex_1()
                                    .when(t.done, |d| d.line_through())
                                    .id("task-title")
                                    .when(clipped, |d| {
                                        d.tooltip(move |w, cx| {
                                            Tooltip::new(title.clone()).max_w(px(360.)).build(w, cx)
                                        })
                                    }),
                            )
                            .when(!stacked && !t.due.is_empty(), |d| {
                                d.child(date_label().when(wrap, |d| d.mt(px(5.))))
                            }),
                    )
                    .when(stacked || caption.is_some(), |d| {
                        d.child(
                            row()
                                .ml(px(TASK_INDENT))
                                .h(px(21.))
                                .gap(px(4.))
                                .child(caption.unwrap_or_else(row).flex_1().min_w_0())
                                .when(stacked, |d| d.child(date_label())),
                        )
                    })
                    .when(details, |d| {
                        d.child(
                            row()
                                .gap(px(if tight { 3. } else { 6. }))
                                .ml(px(TASK_INDENT))
                                .mr(px(3.))
                                .mt(px(2.))
                                .h(px(22.))
                                .text_color(rgb(p.dim))
                                .text_size(px(12.))
                                .overflow_hidden()
                                .when(!t.checks.is_empty(), |d| {
                                    d.child(icon(I::ListChecks, 14., p.dim)).child(format!(
                                        "{}/{}",
                                        t.checks.iter().filter(|x| x.1).count(),
                                        t.checks.len()
                                    ))
                                })
                                .when(!t.files.is_empty(), |d| {
                                    d.child(icon(I::Paperclip, 14., p.dim))
                                        .child(t.files.len().to_string())
                                })
                                .when(!t.comments.is_empty(), |d| {
                                    d.child(icon(I::MessageSquare, 14., p.dim))
                                        .child(t.comments.len().to_string())
                                })
                                .child(gap())
                                .when(!t.owner.is_empty(), |d| {
                                    let palette = if p.dark {
                                        [0x3b446a, 0x4a344c, 0x2c4a4e, 0x554431]
                                    } else {
                                        [0xe4eafe, 0xf5e3f0, 0xdff2ec, 0xffefdb]
                                    };
                                    let hue = t.owner.chars().map(|c| c as usize).sum::<usize>()
                                        % palette.len();
                                    let owner = self.data.owner_label(&t.owner);
                                    d.child(
                                        row()
                                            .id("owner-badge")
                                            .flex_shrink_0()
                                            .tooltip(move |w, cx| {
                                                Tooltip::new(owner.clone())
                                                    .max_w(px(360.))
                                                    .build(w, cx)
                                            })
                                            .size(px(22.))
                                            .justify_center()
                                            .rounded_full()
                                            .bg(rgb(palette[hue]))
                                            .child(label(
                                                self.data
                                                    .owner_label(&t.owner)
                                                    .chars()
                                                    .take(1)
                                                    .collect::<String>(),
                                                11.,
                                                p.text,
                                            )),
                                    )
                                    .when(!tight, |d| {
                                        d.child(
                                            label(self.data.owner_label(&t.owner), 12., p.dim)
                                                .max_w(px(66.))
                                                .truncate(),
                                        )
                                    })
                                }),
                        )
                    })
                    .context_menu(menus::task(t.id.clone(), cx)),
            )
    }
    fn lane_target(&self, id: &Id, lane: &task_view::Lane, width: f32) -> reorder::Target {
        reorder::Target {
            column: id.clone(),
            rows: lane.rows.clone(),
            height: 52.,
            bottoms: Some(lane.bottoms[usize::from(width < 238.)].clone()),
            header: LANE_HEADER,
            scroll: self
                .board_view
                .position
                .lists
                .get(id)
                .cloned()
                .unwrap_or_default(),
        }
    }

    fn lane(
        &self,
        c: &Column,
        lane: &task_view::Lane,
        blank: bool,
        width: f32,
        frame: LaneFrame,
        cx: &Cx,
    ) -> Stateful<Div> {
        let p = self.ink();
        let id = c.id.clone();
        let k = id.clone();
        let rows = lane.rows.clone();
        let board = self.data.clone();
        let placement = self.board_view.reorder.layout(&id);
        let n = placement.len(rows.len());
        let filtered = self.hide_done
            || self.only_files
            || self.marker_filter.is_some()
            || !self.task_view.filter.query.is_empty();
        let target = self.lane_target(&id, lane, width);
        let ends = &lane.bottoms[usize::from(width < 238.)];
        let scroll = target.scroll.clone();
        let tint = p.mark(c.color);
        let files_column = id.clone();
        let can_accept = self.can_gesture() && self.panel.is_none();
        let (left, right) = frame.edges();
        col()
            .id(SharedString::from(id.clone()))
            .relative()
            .group("lane-drop")
            .min_w_0()
            .flex_1()
            .h_full()
            .min_h_0()
            .pl(px(left + LANE_PAD))
            .pr(px(right + LANE_PAD))
            .when(can_accept && cx.has_active_drag(), |d| {
                d.children(frame.feedback(&board, &id, tint, p))
            })
            .when(can_accept, |d| {
                d.on_drop(cx.listener(move |s, paths: &ExternalPaths, w, cx| {
                    if !s.pending && s.panel.is_none() {
                        s.act(
                            action(Op::Table(
                                paths.paths().to_vec(),
                                0,
                                Some(files_column.clone()),
                            )),
                            w,
                            cx,
                        );
                    }
                }))
            })
            .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<Drag>, _, cx| {
                if !s.can_gesture() || s.panel.is_some() {
                    return;
                }
                let d = e.drag(cx);
                s.board_view.reorder.hover(&s.data, &target, e, d, || {
                    let lane = s.task_view.lanes.get(&d.source)?;
                    let at = lane
                        .rows
                        .iter()
                        .position(|i| s.data.tasks[*i].id == d.key)?;
                    Some(reorder::Slot {
                        column: d.source.clone(),
                        at,
                    })
                });
            }))
            .on_drop(cx.listener(move |s, d: &Drag, w, cx| {
                if d.space != s.data.settings.space
                    || !s.can_gesture()
                    || (d.lane && s.pending)
                    || s.panel.is_some()
                {
                    return;
                }
                if d.lane {
                    if d.key != k {
                        s.run(Command::Reorder(d.key.clone(), k.clone()));
                    }
                } else if let Some(command) = s.board_view.reorder.drop_task(&s.data, d, &k, w) {
                    s.run(command);
                }
                cx.notify();
            }))
            .child(
                row()
                    .id("lane-toolbar")
                    .gap(px(4.))
                    .on_scroll(cx.listener(|s, e, w, cx| s.wheel_columns(e, true, w, cx)))
                    .flex_shrink_0()
                    .h(px(LANE_HEADER - 8.))
                    .mb(px(8.))
                    .child(
                        row()
                            .id("handle")
                            .h(px(36.))
                            .rounded(px(12.))
                            .map(|d| self.highlight(d, c.id.clone(), p.hover, cx))
                            .active(|s| s.opacity(0.80))
                            .pl(px(if width < 300. { 8. } else { 12. }))
                            .when(text_span(&c.name, 18.) > width - 124., |d| {
                                let name = c.name.clone();
                                d.tooltip(move |w, cx| {
                                    Tooltip::new(name.clone()).max_w(px(360.)).build(w, cx)
                                })
                            })
                            .flex_1()
                            .gap(px(8.))
                            .cursor_grab()
                            .on_drag(
                                Drag {
                                    compact: self.compact,
                                    card_width: width,
                                    key: id.clone(),
                                    height: 0.,
                                    text: c.name.clone(),
                                    color: c.color,
                                    grab: Default::default(),
                                    source: id.clone(),
                                    dark: p.dark,
                                    done: false,
                                    lane: true,
                                    space: self.data.settings.space.clone(),
                                },
                                reorder::lift,
                            )
                            .min_w_0()
                            .child(
                                row()
                                    .justify_center()
                                    .w(px(CHECK_TARGET))
                                    .flex_shrink_0()
                                    .child(state_emblem(
                                        c,
                                        p,
                                        if width < 238. { 20. } else { 22. },
                                    )),
                            )
                            .child(
                                label(c.name.clone(), if width < 238. { 16. } else { 18. }, p.text)
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                label(rows.len().to_string(), 13., p.dim)
                                    .flex_shrink_0()
                                    .font_weight(FontWeight::MEDIUM)
                                    .mr_1(),
                            ),
                    )
                    .child(
                        Button::new("lane-actions")
                            .ghost()
                            .size(px(32.))
                            .p_0()
                            .rounded(px(16.))
                            .tooltip("此状态的操作")
                            .child(icon(I::Ellipsis, 16., p.dim))
                            .dropdown_menu_with_anchor(Anchor::TopRight, menus::lane(cx, id)),
                    ),
            )
            .when(n > 0, |d| {
                let total = placement.top(ends, n);
                let viewport = (frame.viewport - CAPTION - LANE_HEADER - 4. - INSET).max(1.);
                let offset = (-f32::from(scroll.offset().y)).clamp(0., (total - viewport).max(0.));
                // lower_bound already includes the partial bottom row. Only a
                // moving insertion gap needs additional rows beyond the viewport.
                let extra = if cx.has_active_drag() { 2 } else { 0 };
                let first = placement
                    .lower_bound(ends, offset, false)
                    .saturating_sub(extra);
                let end =
                    (placement.lower_bound(ends, offset + viewport, false) + 1 + extra).min(n);
                let visible = (first..end).map(|i| {
                    let top = placement.top(ends, i);
                    let height = placement.top(ends, i + 1) - top;
                    let (item, shift) = match placement.row(i) {
                        Some((index, shift)) => (
                            self.card(&board.tasks[rows[index]], height, width, cx),
                            shift * placement.gap_height,
                        ),
                        None => (reorder::gap(height - CARD_GAP, p, tint), 0.),
                    };
                    item.absolute().top(px(top + shift)).left_0().right_0()
                });
                d.child(
                    div()
                        .id("tasks")
                        .min_h_0()
                        .flex_1()
                        .max_h(px(total))
                        .overflow_y_scroll()
                        .overflow_x_hidden()
                        .track_scroll(&scroll)
                        .w_full()
                        .child(div().relative().w_full().h(px(total)).children(visible)),
                )
            })
            .when(n == 0 && !blank, |d| {
                d.child(
                    row()
                        .h(px(52. - CARD_GAP))
                        .rounded(px(CARD_RADIUS))
                        .bg(rgba(if p.dark { 0xffffff08 } else { 0x22223206 }))
                        .justify_center()
                        .child(label(
                            if filtered {
                                "没有匹配项"
                            } else {
                                "暂无任务"
                            },
                            13.,
                            p.dim,
                        )),
                )
            })
    }
    pub fn empty_tasks(&self) -> Div {
        let p = self.ink();
        self.empty(I::ListChecks, "还没有任务").child(label(
            "按 Ctrl + N 新建，或拖入表格导入",
            13.,
            p.dim,
        ))
    }
    fn lane_width(&self, w: &Window, count: usize) -> f32 {
        (f32::from(w.viewport_size().width) - self.rail_width(w) - INSET) / count as f32
            - 2. * LANE_PAD
    }
    fn page_on_drag(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some((by, since)) = self.board_view.drag_at else {
            return;
        };
        let view = self.columns(w);
        let next = view.shift(by);
        if !cx.has_active_drag() || !self.can_gesture() || view.start == next {
            self.board_view.drag_at = None;
            return;
        }
        if since.elapsed().as_millis() >= 380 {
            self.reveal(next, w, cx);
            self.board_view.motion = None;
            self.board_view.drag_at = Some((by, Instant::now()));
            let edge = if by < 0 { next } else { next + view.count - 1 };
            let id = &self.data.settings.columns[edge].id;
            let target = self.lane_target(
                id,
                &self.task_view.lanes[id],
                self.lane_width(w, view.count),
            );
            self.board_view.reorder.retarget(target, w);
        }
        w.request_animation_frame();
    }

    pub fn board(&self, w: &Window, cx: &Cx) -> Div {
        let q = &self.task_view.filter.query;
        let rows = &self.task_view.rows;
        let lanes = &self.task_view.lanes;
        let blank = rows.is_empty();
        let mut view = col().flex_1().min_h_0();
        if self.list {
            view = view.child(self.rows(rows.clone(), cx));
        } else if self.data.settings.columns.is_empty() {
            view = view.child(self.empty(I::Columns3, "先新增一个状态，再添加任务"));
        } else {
            let visible = self.columns(w);
            let width = self.lane_width(w, visible.count);
            let offset = self.board_view.motion.map_or(0., |(sign, at)| {
                sign * 20. * (1. - ease(at.elapsed().as_secs_f32() / 0.18))
            });
            view = view.child(
                row()
                    .id("board")
                    .relative()
                    .left(px(if cx.has_active_drag() { 0. } else { offset }))
                    .min_w_0()
                    .overflow_hidden()
                    .on_scroll(cx.listener(move |s, e, w, cx| s.wheel_columns(e, blank, w, cx)))
                    .on_drag_move(cx.listener(|s, e: &DragMoveEvent<Drag>, _, cx| {
                        let bounds = e.bounds;
                        let cursor = e.event.position;
                        let by = if !bounds.contains(&cursor)
                            || e.drag(cx).space != s.data.settings.space
                        {
                            0
                        } else if cursor.x < bounds.left() + px(36.) {
                            -1
                        } else if cursor.x > bounds.right() - px(36.) {
                            1
                        } else {
                            0
                        };
                        if by == 0 {
                            s.board_view.drag_at = None;
                        } else if s.board_view.drag_at.is_none_or(|(dir, _)| dir != by) {
                            s.board_view.drag_at = Some((by, Instant::now()));
                            cx.notify();
                        }
                    }))
                    .items_start()
                    .when(blank, |d| d.h(px(68.)).flex_shrink_0())
                    .when(!blank, |d| d.flex_1().min_h_0())
                    .pt(px(4.))
                    .pb(px(INSET))
                    .children(
                        self.data.settings.columns[visible.start..visible.end()]
                            .iter()
                            .enumerate()
                            .map(|(i, c)| {
                                self.lane(
                                    c,
                                    &lanes[&c.id],
                                    blank,
                                    width,
                                    LaneFrame {
                                        first: i == 0,
                                        last: i + 1 == visible.count,
                                        viewport: f32::from(w.viewport_size().height),
                                    },
                                    cx,
                                )
                            }),
                    ),
            );
            let shown = &self.data.settings.columns[visible.start..visible.end()];
            if visible.overflow()
                && !blank
                && !shown.iter().any(|c| !lanes[&c.id].rows.is_empty())
                && (self.hide_done
                    || self.only_files
                    || self.marker_filter.is_some()
                    || !q.is_empty())
                && let Some(target) = self
                    .data
                    .settings
                    .columns
                    .iter()
                    .find(|c| !lanes[&c.id].rows.is_empty())
            {
                view = view.child(
                    row().justify_center().pb_4().child(
                        btn(
                            "offscreen-match",
                            Some(I::Search),
                            format!("查看「{}」中的匹配任务", target.name),
                            Action::ShowColumn(target.id.clone()),
                            cx,
                        )
                        .bg(rgb(self.ink().soft))
                        .text_color(rgb(self.ink().accent))
                        .rounded_full(),
                    ),
                );
            }
            if blank {
                let filtered = self.hide_done
                    || self.only_files
                    || self.marker_filter.is_some()
                    || !q.is_empty();
                let p = self.ink();
                view = view.child(if filtered {
                    self.empty(I::Search, "没有匹配的任务").child(
                        btn("clear-results", None, "清除筛选", Action::ClearFilters, cx)
                            .text_color(rgb(p.accent)),
                    )
                } else {
                    self.empty_tasks()
                });
            }
        }
        view
    }
    pub fn empty(&self, i: I, s: &'static str) -> Div {
        let p = self.ink();
        // A still section of the launch wave behind the two sheets of the app mark.
        let wave = canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                for x in -18..=18 {
                    let dx = x as f32;
                    let envelope = (1. - (dx.abs() / 19.).powi(2)).max(0.);
                    for y in -3..=3 {
                        let dy = y as f32;
                        let wave = (dx * 0.38 + dy * 0.27).sin() * 12. * envelope;
                        let origin =
                            bounds.origin + point(px(224. + dx * 12.), px(63. + dy * 11. + wave));
                        let alpha = envelope * (1. - dy.abs() / 4.);
                        let area = Bounds::new(origin, size(px(3.), px(3.)));
                        w.paint_quad(
                            fill(area, rgba((p.accent << 8) | (alpha * 110.) as u32))
                                .corner_radii(px(1.5)),
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0();
        let glyph = row()
            .relative()
            .w(px(448.))
            .h(px(124.))
            .justify_center()
            .child(wave)
            .child(
                div()
                    .absolute()
                    .left(px(158.))
                    .top(px(16.))
                    .w(px(108.))
                    .h(px(72.))
                    .bg(rgb(if p.dark { 0x364980 } else { 0xc5d5ff }))
                    .rounded(px(13.)),
            )
            .child(
                col()
                    .absolute()
                    .left(px(178.))
                    .top(px(31.))
                    .w(px(110.))
                    .h(px(73.))
                    .rounded(px(13.))
                    .bg(rgb(p.paper))
                    .p_3()
                    .gap_2()
                    .shadow_md()
                    .child(
                        row()
                            .gap_2()
                            .child(icon(i, 21., p.accent))
                            .child(div().w(px(48.)).h(px(6.)).rounded_full().bg(rgb(p.accent))),
                    )
                    .child(div().h(px(5.)).w_full().rounded_full().bg(rgb(p.line)))
                    .child(div().h(px(5.)).w(px(56.)).rounded_full().bg(rgb(p.line))),
            );
        col()
            .flex_1()
            .items_center()
            .justify_center()
            .pb_8()
            .gap_2()
            .child(glyph)
            .child(label(s, 15., p.text).font_weight(FontWeight::MEDIUM))
    }
}

impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let p = self.ink();
        let radius = platform::frame_radius(w);
        let mut root = div()
            .id("desk")
            .rounded(px(radius))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if s.look.is_some() {
                    return;
                }
                if let Some(Panel::Task(edit)) = &mut s.panel {
                    edit.paths.extend_from_slice(paths.paths());
                    s.schedule_draft(cx);
                    cx.notify();
                } else if s.panel.is_none() {
                    s.act(action(Op::Table(paths.paths().to_vec(), 0, None)), w, cx);
                }
            }))
            .track_focus(&self.focus)
            .tab_group()
            .size_full()
            .relative()
            .overflow_hidden()
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .text_color(rgb(p.text))
            .bg(rgb(p.bg))
            .capture_action(cx.listener(|s, _: &gpui_kit::base::input::Paste, w, cx| {
                if s.paste_files(false, w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.record_shortcut(e, w, cx) || s.preview_keys(e, w, cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.splash.is_some() {
                    if !s.ready && !s.error.is_empty() && e.keystroke.key == "enter" {
                        s.act(Action::Retry, w, cx);
                    }
                    return;
                }
                let k = &e.keystroke;
                if k.key == "escape"
                    && let Some(Panel::Task(edit)) = &mut s.panel
                    && edit.calendar_open
                {
                    edit.calendar_open = false;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if k.key == "escape"
                    && s.panel.is_none()
                    && !cx.has_active_drag()
                    && s.search.focus_handle(cx).is_focused(w)
                {
                    if s.search.read(cx).is_composing() {
                        return;
                    }
                    if s.search.read(cx).value().is_empty() {
                        s.focus.focus(w, cx);
                    } else {
                        s.search.update(cx, |input, cx| input.set_value("", w, cx));
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if k.key == "escape"
                    && s.panel.is_none()
                    && (!s.error.is_empty() || s.notice.is_some())
                    && !cx.has_active_drag()
                {
                    s.act(Action::ClearError, w, cx);
                    cx.stop_propagation();
                    return;
                }
                if k.key == "escape" && cx.has_active_drag() {
                    platform::dragging(false);
                    s.board_view.reorder.abort(w);
                    cx.stop_active_drag(w);
                    cx.notify();
                    return;
                }
                if s.page == Page::Board
                    && !s.list
                    && s.panel.is_none()
                    && !s.search.focus_handle(cx).is_focused(w)
                    && k.modifiers == Modifiers::default()
                    && s.columns(w).overflow()
                {
                    let view = s.columns(w);
                    let index = match k.key.as_str() {
                        "left" => Some(view.shift(-1)),
                        "right" => Some(view.shift(1)),
                        "home" => Some(0),
                        "end" => Some(view.total - view.count),
                        _ => None,
                    };
                    if let Some(index) = index {
                        s.reveal(index, w, cx);
                        cx.stop_propagation();
                        return;
                    }
                }
                if k.modifiers.control {
                    match k.key.as_str() {
                        "v" if !k.modifiers.shift && !k.modifiers.alt => {
                            if s.paste_files(false, w, cx) {
                                cx.stop_propagation();
                            }
                        }
                        "s" if matches!(
                            s.panel,
                            Some(Panel::Task(_) | Panel::Lane(..) | Panel::Import(..))
                        ) =>
                        {
                            s.act(Action::Save, w, cx)
                        }
                        "k" if s.panel.is_none()
                            && !matches!(s.page, Page::Logs | Page::Settings) =>
                        {
                            s.search.update(cx, |v, cx| {
                                v.focus(w, cx);
                                if !v.is_composing() && !v.value().is_empty() {
                                    v.select_all(w, cx);
                                }
                            })
                        }
                        "1" | "2" | "3" | "4" | "5" | "6" if s.panel.is_none() => s.act(
                            Action::Nav(PAGE_KEYS[k.key.as_bytes()[0] as usize - 49].0),
                            w,
                            cx,
                        ),
                        "n" if s.panel.is_none() => s.act(s.create(), w, cx),
                        _ => {}
                    }
                } else if k.key == "escape" {
                    if s.panel.is_some() {
                        s.act(Action::Cancel, w, cx);
                    } else if s.page == Page::Logs {
                        s.act(Action::Nav(Page::Settings), w, cx);
                    } else {
                        s.focus.focus(w, cx);
                    }
                }
            }));
        if self.hidden_since.is_some() && self.splash.is_none() && !platform::visible(w) {
            return root;
        }
        let elapsed = self.start.elapsed();
        let opacity = self
            .splash
            .as_ref()
            .map(|s| s.opacity(elapsed))
            .unwrap_or(0.);
        if opacity <= 0. {
            self.splash = None;
        }
        if self.secondary.is_some() {
            root = root.child(self.bar(w, cx));
        } else if opacity < 1. && self.ready {
            let previous_rows = self.task_view.rows.clone();
            let filter = task_view::Filter {
                page: self.page,
                query: read(&self.search, cx).to_lowercase(),
                only_files: self.only_files,
                hide_done: self.hide_done,
                marker: self.marker_filter.clone(),
            };
            let changed = self.page == Page::Board && self.task_view.filter != filter;
            self.task_view.rebuild(&self.data, filter);
            if changed {
                self.board_view
                    .filter_changed(self.columns(w), &self.data, &self.task_view);
            }
            if !std::rc::Rc::ptr_eq(&previous_rows, &self.task_view.rows) {
                self.board_view.reorder.clear_flight();
                self.board_view.drag_at = None;
            }
            if let Some((_, at)) = &self.pulse {
                if at.elapsed().as_millis() < 250 {
                    w.request_animation_frame()
                } else {
                    self.pulse = None;
                }
            }
            if let Some((_, at)) = self.progress {
                if at.elapsed().as_millis() < 360 {
                    w.request_animation_frame()
                } else {
                    self.progress = None;
                }
            }
            if let Some((_, at)) = self.rail_from {
                if at.elapsed().as_secs_f32() < RAIL_SECONDS {
                    w.request_animation_frame()
                } else {
                    self.rail_from = None
                }
            }
            let mut appear = 1.;
            if self
                .list_motion
                .is_some_and(|(_, at)| at.elapsed().as_secs_f32() >= VIEW_SECONDS)
            {
                self.list_motion = None;
            }
            if let Some(at) = self.switch_at {
                let t = (at.elapsed().as_secs_f32() / 0.16).min(1.);
                appear = ease(t);
                if t < 1. {
                    w.request_animation_frame()
                } else {
                    self.switch_at = None;
                }
            }
            self.highlights
                .retain(|_, h| h.at.elapsed().as_millis() < if h.over { 100 } else { 160 });
            if !self.highlights.is_empty() {
                w.request_animation_frame();
            }
            if self.page == Page::Board && !self.list && self.panel.is_none() {
                self.board_view
                    .position
                    .lists
                    .retain(|id, _| self.task_view.lanes.contains_key(id));
                for c in &self.data.settings.columns {
                    if !self.board_view.position.lists.contains_key(&c.id) {
                        self.board_view
                            .position
                            .lists
                            .insert(c.id.clone(), ScrollHandle::new());
                    }
                }
                self.page_on_drag(w, cx);
                self.board_view
                    .reorder
                    .update(&self.data, w, cx.has_active_drag(), self.pending);
            } else {
                self.board_view.drag_at = None;
                self.board_view.reorder.cancel();
            }
            self.board_view.position.first = self.columns(w).start;
            if let Some((_, at)) = self.board_view.motion {
                if at.elapsed().as_millis() < 180 {
                    w.request_animation_frame()
                } else {
                    self.board_view.motion = None;
                }
            }
            root = root.child(
                row()
                    .size_full()
                    .items_start()
                    .child(self.sidebar(w, cx))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.bar(w, cx))
                            .child(
                                self.page_view(w, cx)
                                    .opacity(appear)
                                    .mt(px(6. * (1. - appear))),
                            ),
                    ),
            );
        }
        root = root.children(self.board_view.reorder.overlay(w));
        if opacity < 1.
            && let Some(panel) = &self.panel
        {
            if let Some(previous) = &self.previous {
                root = root.child(self.drawer(previous, w, cx, true));
            }
            root = root.child(self.drawer(panel, w, cx, false));
        }
        if self.look.is_some() {
            root = root.child(self.viewer(w, cx));
        }
        if opacity > 0. {
            if self.error.is_empty() {
                w.request_animation_frame();
            }
            let phase = (elapsed.as_secs_f32() / 3.) % 1.;
            let status = if !self.error.is_empty() {
                "无法打开工作区"
            } else if opacity < 1. {
                "欢迎使用同页"
            } else if self.ready {
                "准备就绪，即将进入…"
            } else {
                "正在准备本机工作区…"
            };
            root = root.child(
                col()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgb(if p.dark { 0x101821 } else { 0xf7faff }))
                    .rounded(px(radius))
                    .items_center()
                    .justify_center()
                    .opacity(opacity)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, w, _| {
                                launch::dots(
                                    bounds.size.width.into(),
                                    bounds.size.height.into(),
                                    phase,
                                    |x, y, r, a| {
                                        let area = Bounds::new(
                                            bounds.origin + point(px(x - r), px(y - r)),
                                            size(px(r * 2.), px(r * 2.)),
                                        );
                                        w.paint_quad(
                                            fill(
                                                area,
                                                rgba(
                                                    if p.dark { 0x8ba9d400 } else { 0x5579c000 }
                                                        | (a * 255.) as u32,
                                                ),
                                            )
                                            .corner_radii(px(r)),
                                        );
                                    },
                                )
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        col()
                            .w(px(216.))
                            .h(px(196.))
                            .justify_center()
                            .items_center()
                            .gap(px(32.))
                            .bg(rgb(if p.dark { 0x101821 } else { 0xf7faff }))
                            .child(brand(80.).shadow(vec![BoxShadow {
                                color: rgba(if p.dark { 0x00000022 } else { 0x4772dc24 }).into(),
                                offset: point(px(0.), px(10.)),
                                blur_radius: px(16.),
                                spread_radius: px(0.),
                                inset: false,
                            }]))
                            .child(label(status, 13., if p.dark { 0xb8c9ea } else { 0x3c557d })),
                    )
                    .child(
                        row()
                            .id("start-close")
                            .hover(|d| d.bg(rgb(RED)).text_color(white()))
                            .active(|d| d.opacity(0.75))
                            .text_color(rgb(p.dim))
                            .rounded_full()
                            .absolute()
                            .right_2()
                            .top_2()
                            .size_8()
                            .justify_center()
                            .cursor_pointer()
                            .child(Glyph(I::X))
                            .on_click(|_, w, _| w.remove_window()),
                    ),
            );
        }
        if (self.error.is_empty()
            && self
                .notice
                .as_ref()
                .is_some_and(|notice| self.panel.is_none() || notice.1 >= self.panel_at))
            || (!self.error.is_empty() && self.panel.is_none())
        {
            let err = !self.error.is_empty();
            let msg = if err {
                self.error.clone()
            } else {
                self.notice.as_ref().unwrap().0.clone()
            };
            let alpha = if err {
                1.
            } else {
                self.notice.as_ref().map_or(1., |(_, at, _, duration)| {
                    let hold = duration.as_secs_f32();
                    let t = at.elapsed().as_secs_f32();
                    if t < 0.16 || (hold..hold + 0.2).contains(&t) {
                        w.request_animation_frame();
                    }
                    1. - (1. - (t / 0.16).min((hold + 0.2 - t) / 0.2).clamp(0., 1.)).powi(3)
                })
            };
            let success = !err && self.notice.as_ref().is_some_and(|v| v.2);
            let (glyph, tint) = if err {
                (I::CircleAlert, p.danger())
            } else if success {
                (I::Check, p.success())
            } else {
                (I::Info, p.accent)
            };
            let width = (f32::from(w.viewport_size().width) - 52.).min(500.);
            root = root.child(
                row()
                    .absolute()
                    .left_0()
                    .right_0()
                    .opacity(alpha)
                    .bottom(px(if self.panel.is_some() { 88. } else { 16. } + 8. * alpha))
                    .justify_center()
                    .child(
                        row()
                            .id("notice")
                            .occlude()
                            .bg(rgb(p.elevated()))
                            .border_1()
                            .border_color(rgba(if p.dark { 0xffffff21 } else { 0x00000012 }))
                            .rounded(px(if err || msg.chars().count() > 25 {
                                16.
                            } else {
                                24.
                            }))
                            .shadow(p.shadow(false))
                            .max_w(px(width))
                            .pl_3()
                            .pr(px(if err { 8. } else { 16. }))
                            .py(px(10.))
                            .gap(px(10.))
                            .child(
                                row()
                                    .size(px(24.))
                                    .flex_shrink_0()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(rgba((tint << 8) | 0x22))
                                    .child(icon(glyph, 16., tint)),
                            )
                            .when(!err, |d| {
                                d.child(
                                    div()
                                        .id("text")
                                        .min_w_0()
                                        .max_w(px(width - 72.))
                                        .max_h(px(132.))
                                        .overflow_y_scroll()
                                        .child(
                                            label(msg.clone(), 13., p.text)
                                                .font_weight(FontWeight::MEDIUM),
                                        ),
                                )
                            })
                            .when(err, |d| {
                                d.occlude()
                                    .child(
                                        div()
                                            .id("reason")
                                            .min_w_0()
                                            .max_h(px(120.))
                                            .overflow_y_scroll()
                                            .child(label(msg, 13., p.text)),
                                    )
                                    .when(!self.ready, |d| {
                                        d.child(
                                            btn(
                                                "retry",
                                                Some(I::Undo),
                                                "重新加载",
                                                Action::Retry,
                                                cx,
                                            )
                                            .text_color(rgb(p.accent))
                                            .bg(rgb(p.soft)),
                                        )
                                    })
                                    .when(self.ready, |d| {
                                        d.child(
                                            btn("dismiss", Some(I::X), "", Action::ClearError, cx)
                                                .text_color(rgb(p.dim))
                                                .tooltip(|w, cx| {
                                                    Tooltip::new("关闭提示").build(w, cx)
                                                }),
                                        )
                                    })
                            }),
                    ),
            );
        }
        if radius > 0. {
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .border_1()
                    .border_color(rgba(if p.dark { 0xffffff25 } else { 0x0000001c })),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::{Columns, Ink, Item, OVERDUE, RED, TODAY, task_height};
    #[test]
    fn progress_caps_leave_the_remaining_sector_visible() {
        use std::f32::consts::TAU;
        for size in [24_f32, 26., 28.] {
            let weight = (size * 0.11).clamp(2.5, 3.);
            let radius = (size - weight - 1.) * 0.5;
            let cap = (weight * 0.5 / radius).asin();
            assert_eq!(
                super::progress_angles(0.01, radius, weight),
                (0., 0.01 * TAU)
            );
            for ratio in [0.25, 0.5, 0.75, 30. / 31.] {
                let (start, end) = super::progress_angles(ratio, radius, weight);
                assert!(start >= cap && end > start);
                let remaining = TAU - (end + cap);
                assert!((remaining - (1. - ratio) * TAU).abs() < 1e-5);
                assert!(remaining * radius > 2.);
            }
        }
    }
    #[test]
    fn badges_center_on_physical_edges_and_correct_only_narrow_ones() {
        use crate::gpui::{Bounds, point, px, size};
        for text in ["1", "11"] {
            assert!((super::badge_shift(text, 11.) + 0.792).abs() < 0.001);
        }
        for text in ["", "我", "8", "12"] {
            assert_eq!(super::badge_shift(text, 11.), 0.);
        }
        let bounds = Bounds::new(point(px(1.3), px(3.1)), size(px(23.), px(23.)));
        for scale in [1., 1.25, 1.5, 2.] {
            let mid = super::snapped_center(bounds, scale);
            for (value, start) in [(mid.x, 1.3_f32), (mid.y, 3.1_f32)] {
                let edges = (start * scale).round() + ((start + 23.) * scale).round();
                assert!((f32::from(value) * scale * 2. - edges).abs() < 0.001);
            }
        }
    }
    #[test]
    fn attachment_size_matches_the_library_at_unit_boundaries() {
        for (n, display) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (1572864, "1.5 MB"),
            (1 << 30, "1.0 GB"),
        ] {
            assert_eq!(super::file_size(n), display)
        }
    }

    #[test]
    fn compact_status_picker_handles_many_or_long_names() {
        use super::{Column, use_status_menu};
        let mut columns: Vec<_> = ["待处理", "进行中", "已完成"]
            .iter()
            .map(|s| Column::new(s, 0, false))
            .collect();
        assert!(!use_status_menu(&columns));
        columns.push(Column::new("复核", 0, false));
        assert!(!use_status_menu(&columns));
        columns.push(Column::new("发布", 0, false));
        assert!(use_status_menu(&columns));
        columns.truncate(2);
        columns[0].name = "需要多位协作成员一起复核的阶段".into();
        assert!(use_status_menu(&columns));
    }
    #[test]
    fn outer_drop_surfaces_split_the_gutter_without_moving_cards() {
        use super::{INSET, LANE_PAD, LaneFrame};
        for count in 1..=6 {
            for i in 0..count {
                let (left, right) = LaneFrame {
                    first: i == 0,
                    last: i + 1 == count,
                    viewport: 768.,
                }
                .edges();
                assert_eq!(left + LANE_PAD, if i == 0 { INSET } else { 8. });
                assert_eq!(right + LANE_PAD, if i + 1 == count { INSET } else { 8. });
            }
        }
    }

    #[test]
    fn reversed_slide_starts_at_the_current_position() {
        use super::{VIEW_SECONDS, indicator_at};
        let start = std::time::Instant::now();
        let reverse = start + std::time::Duration::from_millis(50);
        let x = indicator_at(1., Some((0., start)), reverse, VIEW_SECONDS);
        assert!(x > 0. && x < 1.);
        assert_eq!(
            indicator_at(0., Some((x, reverse)), reverse, VIEW_SECONDS),
            x
        );
        assert_eq!(
            indicator_at(
                0.,
                Some((x, reverse)),
                reverse + std::time::Duration::from_millis(160),
                VIEW_SECONDS
            ),
            0.
        );
    }

    #[test]
    fn searches_move_only_as_far_as_needed() {
        let page = Columns {
            start: 3,
            count: 3,
            total: 10,
        };
        for (hits, expected) in [
            (vec![], 3),
            (vec![0, 4, 8], 3),
            (vec![1, 6], 4),
            (vec![2, 8], 2),
            (vec![9], 7),
            (vec![0], 0),
        ] {
            assert_eq!(page.nearest_match(hits.into_iter()), expected);
        }
        assert_eq!(Columns::fit(800., 0, 0).nearest_match([0].into_iter()), 0);
    }
    #[test]
    fn columns_fit_and_every_state_is_reachable() {
        assert_eq!(Columns::fit(1027., 5, 0).count, 5);
        for width in [726., 852., 1027., 1050., 1450.] {
            for total in 0..=64 {
                let first = Columns::fit(width, total, 0);
                assert_eq!(first.shift(-1), 0);
                assert!(first.count as f32 * 198. + super::INSET <= width);
                let last = Columns::fit(width, total, usize::MAX);
                assert_eq!(last.end(), total);
                assert_eq!(last.shift(1), last.start);
                for index in 0..total {
                    let view = Columns::fit(width, total, index);
                    assert!((view.start..view.end()).contains(&index));
                }
            }
        }
    }

    #[test]
    fn dates_share_island_meaning_and_mute_completed_tasks() {
        let today = jiff::civil::date(2026, 12, 31);
        let mut t = Item {
            due: "2026-12-31".into(),
            ..Item::default()
        };
        let dark = Ink::new(true);
        assert_eq!(dark.date_at(&t, today), ("今天".into(), TODAY));
        t.due = "2027-01-01".into();
        assert_eq!(dark.date_at(&t, today), ("明天".into(), dark.dim));
        t.due = "2026-12-30".into();
        assert_eq!(dark.date_at(&t, today).1, OVERDUE);
        assert_eq!(Ink::new(false).date_at(&t, today).1, RED);
        t.done = true;
        assert_eq!(dark.date_at(&t, today).1, dark.dim);
    }
    #[test]
    fn board_only_reserves_extra_lines_for_visible_metadata() {
        let mut t = Item {
            due: "2026-12-31".into(),
            ..Item::default()
        };
        assert_eq!(task_height(&t, false), 52);
        assert_eq!(task_height(&t, true), 68);
        t.mark = 1;
        assert_eq!(task_height(&t, false), 68);
        t.owner = "abc".into();
        assert_eq!(task_height(&t, false), 88);
        t.mark = 0;
        assert_eq!(task_height(&t, false), 68);
    }
}
