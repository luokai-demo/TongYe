use super::*;
use gpui_kit::component::scroll::{ScrollableElement, Scrollbar};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use ui::{
    ACCENT, CONTROL, HOVER, OVERDUE, PAPER, QUIET, SELECTED, SUCCESS, TODAY, col, dot, icon, label,
    on_black, row,
};
const WIDTH: f32 = 412.;
const HEIGHT: f32 = 312.;
const TOP_INSET: f32 = 26.;
const SIDE_INSET: f32 = 20.;
// Reserve the leading counter and shoulder insets, then fit both lines.
fn summary_width(text: &str, size: f32, bold: bool, w: &Window) -> f32 {
    let mut font = font("Microsoft YaHei UI");
    if bold {
        font.weight = FontWeight::SEMIBOLD;
    }
    let run = TextRun {
        len: text.len(),
        font,
        color: white(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        w.text_system()
            .shape_line(text.to_owned().into(), px(size), &[run], None)
            .width,
    )
    .ceil()
}

// Symmetric insets around the badge and the longer of the two lines.
fn compact_layout(line: f32, detail: f32) -> (f32, f32) {
    let text = line.max(detail).min(144.);
    let width = (94. + text).ceil().clamp(146., 238.);
    (width, ((width - text - 35.) * 0.5).round() + 13.)
}

pub(super) fn column_for<'a>(board: &'a Board, saved: Option<&str>) -> Option<&'a Column> {
    saved
        .and_then(|id| board.column(id).ok())
        .or_else(|| board.settings.columns.first())
}

impl Desk {
    pub(super) fn island_state(&self) -> Option<&Column> {
        column_for(
            self.space_board(self.island_team),
            self.island_col.as_deref(),
        )
    }
}

fn state_color(column: &Column) -> u32 {
    // Lift subdued labels on black while preserving the user's chosen hue.
    let [_, r, g, b] = on_black(column.color).to_be_bytes();
    let lift = |v: u8| v + (255 - v) / 4;
    u32::from_be_bytes([0, lift(r), lift(g), lift(b)])
}
const COMPACT_H: f32 = 50.;
const TAB_W: f32 = 50.;
const TAB_H: f32 = 104.;
const TAB_RING_Y: f32 = 41.;

// Keep the saved native host in place. Side docks extend along the display edge.
const SIDE_WIDTH: f32 = 208.;
fn island_width(host: f32, side: i8) -> f32 {
    if side == 0 {
        host
    } else {
        host.min(SIDE_WIDTH)
    }
}

fn shoulder_base(side: i8, phase: f32) -> f32 {
    if side == 0 {
        17. + (TOP_INSET - 17.) * phase
    } else {
        16. + (SIDE_INSET - 16.) * phase
    }
}

// The control points nearest each endpoint lie along the adjacent straight edge.
// This gives the quintic zero curvature where it meets that edge.
type Vertex = (f32, f32);
fn contour(width: f32, height: f32, dock: Option<i8>, phase: f32) -> Vec<Vertex> {
    let side = dock.unwrap_or(0);
    let (span, depth) = if side == 0 {
        (width, height)
    } else {
        (height, width)
    };
    let p = phase.clamp(0., 1.);
    // A little extra reach mid-flight makes the attachment flex. Only the
    // shoulder relaxes back, never the whole window or the screen contact.
    let stretch = 4. * p * (1. - p);
    let (flex, neck, radius) = if side == 0 {
        (
            7.5,
            16. + 13. * p + 10. * stretch,
            19. + 16. * p + 6. * stretch,
        )
    } else {
        (
            5.,
            15. + 11. * p + 7. * stretch,
            21. + 11. * p + 4. * stretch,
        )
    };
    let shoulder = (shoulder_base(side, p) + flex * stretch).min(span * 0.22);
    let neck = neck.min(depth * 0.43);
    let r = radius.min(depth * 0.5).min(span * 0.24);
    let mut path = Vec::with_capacity(100);
    let mut curve = |(x, y): Vertex, (cx, cy): Vertex, (tx, ty): Vertex| {
        let concave = dock.is_some() && (y == 0. || ty == 0.);
        // Preserve the inward quintic shoulders. The exposed corners use the shared fillet.
        for i in 0..=24 {
            let t = i as f32 / 24.;
            let u = 1. - t;
            let (m, n) = if concave {
                let blend = |a: f32, b: f32| a.powi(3) * (a * a + 3.9 * a * b + 4.6 * b * b);
                (blend(u, t), blend(t, u))
            } else {
                tongye_rust::geometry::fillet(t)
            };
            let a = cx + (x - cx) * m + (tx - cx) * n;
            let b = cy + (y - cy) * m + (ty - cy) * n;
            path.push(match side {
                -1 => (b, a),
                1 => (depth - b, a),
                _ => (a, b),
            });
        }
    };
    if dock.is_some() {
        let s = shoulder;
        curve((0., 0.), (s, 0.), (s, neck));
        curve((s, depth - r), (s, depth), (s + r, depth));
        curve(
            (span - s - r, depth),
            (span - s, depth),
            (span - s, depth - r),
        );
        curve((span - s, neck), (span - s, 0.), (span, 0.));
    } else {
        curve((r, 0.), (0., 0.), (0., r));
        curve((0., depth - r), (0., depth), (r, depth));
        curve((span - r, depth), (span, depth), (span, depth - r));
        curve((span, r), (span, 0.), (span - r, 0.));
    }
    path
}

fn surface(path: Vec<Vertex>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let mut fill = PathBuilder::fill();
            for (i, &(x, y)) in path.iter().enumerate() {
                let pt = bounds.origin + point(px(x), px(y));
                if i == 0 {
                    fill.move_to(pt)
                } else {
                    fill.line_to(pt)
                }
            }
            fill.close();
            if let Ok(shape) = fill.build() {
                w.paint_path(shape, rgb(0x000000));
            }
        },
    )
    .absolute()
    .inset_0()
}
// One HWND follows the work area. Clip its visible and interactive area to the moving outline.
fn clip(w: &Window, path: &[Vertex], left: f32, top: f32, pin: Option<bool>) {
    use windows_sys::Win32::Foundation::POINT;
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreatePolyPolygonRgn(
            points: *const POINT,
            counts: *const i32,
            polygons: i32,
            mode: i32,
        ) -> isize;
        fn DeleteObject(obj: isize) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowRect(hwnd: isize, rect: *mut i32) -> i32;
        fn ClientToScreen(hwnd: isize, pt: *mut i32) -> i32;
        fn SetWindowRgn(hwnd: isize, region: isize, redraw: i32) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            after: isize,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            flags: u32,
        ) -> i32;
    }
    let Ok(handle) = HasWindowHandle::window_handle(w) else {
        return;
    };
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return;
    };
    let h = raw.hwnd.get();
    let dp = |v: f32| (v * w.scale_factor()).round() as i32;
    // Win32 takes ownership of the region on success only. Never activate this window here.
    unsafe {
        if let Some(pin) = pin {
            SetWindowPos(h, if pin { -1 } else { -2 }, 0, 0, 0, 0, 0x13);
        }
        // On Windows the invisible resize border is part of the HWND but not the client area.
        let mut rect = [0i32; 4];
        let mut origin = [0i32; 2];
        if GetWindowRect(h, rect.as_mut_ptr()) == 0 || ClientToScreen(h, origin.as_mut_ptr()) == 0 {
            return;
        }
        let x = origin[0] - rect[0];
        let y = origin[1] - rect[1];
        // Preserve the 1-device-pixel fringe of the GPU's antialiased edge.
        // The integer region only excludes the rest of the transparent host.
        let offsets = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
        let mut points = Vec::with_capacity(path.len() * offsets.len());
        for (dx, dy) in offsets {
            points.extend(path.iter().map(|&(a, b)| POINT {
                x: x + dp(left + a) + dx,
                y: y + dp(top + b) + dy,
            }));
        }
        let counts = [path.len() as i32; 4];
        let rgn = CreatePolyPolygonRgn(points.as_ptr(), counts.as_ptr(), counts.len() as i32, 2);
        if rgn != 0 && SetWindowRgn(h, rgn, 0) == 0 {
            DeleteObject(rgn);
        }
    }
}
struct Meter {
    from: f32,
    goal: f32,
    at: Instant,
}
impl Meter {
    fn value(&self) -> f32 {
        self.from + (self.goal - self.from) * ui::ease(self.at.elapsed().as_secs_f32() / 0.36)
    }
    fn follow(&mut self, goal: f32, w: &mut Window) -> f32 {
        if goal != self.goal {
            self.from = self.value();
            self.goal = goal;
            self.at = Instant::now();
        }
        if self.at.elapsed().as_millis() < 360 {
            w.request_animation_frame();
        }
        self.value()
    }
}

struct Status {
    count: usize,
    ratio: f32,
    today: usize,
    late: usize,
    total: usize,
    acknowledged: bool,
}
impl Status {
    fn alert(&self, current: Option<&Column>) -> (String, u32) {
        if self.late > 0 {
            (format!("逾期 {}", self.late), OVERDUE)
        } else if self.today > 0 {
            (format!("今天 {}", self.today), TODAY)
        } else if self.count == 0 {
            (
                if self.total == 0 {
                    "暂无任务"
                } else {
                    "已完成"
                }
                .into(),
                if self.total == 0 { QUIET } else { SUCCESS },
            )
        } else {
            current.map_or_else(
                || ("暂无状态".into(), PAPER),
                |c| (c.name.clone(), on_black(c.color)),
            )
        }
    }
    fn meter(&self, size: f32) -> Div {
        let finished = self.total > 0 && self.count == 0;
        let mut ink = ui::Ink::new(true);
        if self.acknowledged {
            ink.accent = SUCCESS;
            ink.text = SUCCESS;
        }
        ui::remaining_meter(size, self.count, self.ratio, finished, ink)
    }
}

// The transparent host is much larger than a docked island. Keep the tip
// inside the painted surface, including when Windows mirrors the right dock.
struct IslandTip {
    text: SharedString,
    island: WeakEntity<Island>,
    cursor: Point<Pixels>,
}
impl Render for IslandTip {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(host) = self.island.upgrade() else {
            return div().into_any_element();
        };
        let island = host.read(cx);
        let Some([x, y, width, height, _, phase]) = island.last else {
            return div().into_any_element();
        };
        if phase < 960 || !island.motion.open() {
            return div().into_any_element();
        }
        let side = island.side != 0;
        let (x, y, width, height) = (
            x as f32 / 1000.,
            y as f32 / 1000.,
            width as f32 / 1000.,
            height as f32 / 1000.,
        );
        let pad_x = if side { 12. } else { TOP_INSET + 10. };
        let pad_y = if side { SIDE_INSET + 7. } else { 7. };
        let above = f32::from(self.cursor.y) > y + height * 0.5;
        let safe = Edges {
            left: px(x + pad_x),
            right: w.viewport_size().width - px(x + width - pad_x),
            top: px(y + pad_y),
            bottom: w.viewport_size().height - px(y + height - pad_y),
        };
        anchored()
            .position(self.cursor + point(px(8.), px(if above { -10. } else { 14. })))
            .anchor(if above {
                Anchor::BottomLeft
            } else {
                Anchor::TopLeft
            })
            .snap_to_window_with_margin(safe)
            .child(
                div()
                    .font_family("Microsoft YaHei UI")
                    .bg(rgb(0x29292c))
                    .border_1()
                    .border_color(rgb(0x424245))
                    .rounded(px(9.))
                    .px(px(9.))
                    .py(px(5.))
                    .max_w(px((width - 2. * pad_x).clamp(80., 244.)))
                    .child(
                        label(self.text.clone(), 12., PAPER)
                            .line_height(px(17.))
                            .line_clamp(2),
                    ),
            )
            .into_any_element()
    }
}
fn island_tip<T: Into<SharedString>>(
    text: T,
    cx: &Context<Island>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<T> {
    let text = text.into();
    let island = cx.weak_entity();
    move |w, cx| {
        cx.new(|_| IslandTip {
            text: text.clone(),
            island: island.clone(),
            cursor: w.mouse_position(),
        })
        .into()
    }
}

fn tool(id: &'static str, glyph: I, small: bool, amount: f32) -> Stateful<Div> {
    let size = if id == "add" { 18. } else { 16. };
    let foreground = if id == "add" { 0xb3b3b9 } else { 0x99999f };
    row()
        .id(id)
        .occlude()
        .group(id)
        .size(px(IslandGrid::new(small).tool))
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .justify_center()
        .bg(rgba(0xffffff00 | (amount * 36.) as u32))
        .hover(move |d| d.bg(rgba(0xffffff00 | (amount.max(0.55) * 36.) as u32)))
        .active(|d| d.bg(rgb(HOVER)))
        .child(icon(glyph, size, foreground).group_hover(id, |i| i.text_color(white())))
}

// Both axes arrive together. Their derivatives stay nonzero until the spring settles,
// so the rim leads the body without the old sudden stop at 76% of the animation.
fn outline(full: f32, high: f32, side: i8, phase: f32, compact: f32) -> [f32; 4] {
    let v = phase.clamp(0., 1.);
    let lead = v * (1. - v);
    let along = v + 0.55 * lead;
    let away = v - 0.46 * lead;
    let (narrow, short, x, y) = if side == 0 {
        (compact, COMPACT_H, along, away)
    } else {
        (TAB_W, TAB_H, away, along)
    };
    let target_w = island_width(full, side);
    let width = narrow.min(target_w) + (target_w - narrow).max(0.) * x;
    let height = short.min(high) + (high - short).max(0.) * y;
    let left = (full - width) * (1. + side as f32) * 0.5;
    let top = if side == 0 { 0. } else { (high - height) * 0.5 };
    [left, top, width, height]
}

// Exact critically damped solution. Sample the old trajectory before retargeting
// so reversing a click preserves velocity even when frames are skipped.
struct Spring {
    from: f32,
    velocity: f32,
    goal: f32,
    rate: f32,
    at: Instant,
}
impl Spring {
    fn new(from: f32, goal: f32, rate: f32) -> Self {
        Self {
            from,
            velocity: 0.,
            goal,
            rate,
            at: Instant::now(),
        }
    }
    fn sample(&self, now: Instant) -> (f32, f32) {
        let t = now.duration_since(self.at).as_secs_f32();
        let k = self.rate;
        if k * t >= 11. {
            return (self.goal, 0.);
        }
        let x = self.from - self.goal;
        let b = self.velocity + k * x;
        let decay = (-k * t).exp();
        (
            self.goal + (x + b * t) * decay,
            (self.velocity - k * b * t) * decay,
        )
    }
    fn target(&mut self, goal: f32, rate: f32, now: Instant) {
        if goal != self.goal {
            (self.from, self.velocity) = self.sample(now);
            self.at = now;
            self.goal = goal;
            self.rate = rate;
        }
    }
    fn value(&self, now: Instant, w: &mut Window) -> f32 {
        let (value, velocity) = self.sample(now);
        if value != self.goal || velocity != 0. {
            w.request_animation_frame();
        }
        value
    }
    fn open(&self) -> bool {
        self.goal == 1.
    }
    fn change(&mut self, open: bool) {
        if open {
            self.target(1., 22., Instant::now());
        } else {
            self.target(0., 28., Instant::now());
        }
    }
}

const HEADER_H: f32 = 46.;
const HEADER_TOP: f32 = 4.;
const BADGE_HALO: f32 = 3.;
const ROW_H: f32 = 40.;
const VISIBLE_ROWS: usize = 3;
const BOTTOM: f32 = 12.;

const SIDE_ROWS: usize = 5;

// One set of guides for the badge, the task circles, and both text columns.
#[derive(Clone, Copy)]
struct IslandGrid {
    inset: f32,
    diameter: f32,
    gap: f32,
    title_pad: f32,
    title_gap: f32,
    tool: f32,
    drag: f32,
    title_max: f32,
}

impl IslandGrid {
    const ROW_PAD: f32 = 2.;
    const TOOL_GAP: f32 = 2.;
    const CHEVRON: f32 = 14.;
    const ICON_INSET: f32 = 3.;
    fn new(small: bool) -> Self {
        if small {
            Self {
                inset: 10.,
                diameter: 26.,
                gap: 3.,
                title_pad: 6.,
                title_gap: 2.,
                tool: 26.,
                drag: 12.,
                title_max: 112.,
            }
        } else {
            Self {
                inset: 12.,
                diameter: 28.,
                gap: 4.,
                title_pad: 8.,
                title_gap: 4.,
                tool: 30.,
                drag: 32.,
                title_max: 188.,
            }
        }
    }
    fn text_start(self) -> f32 {
        Self::ROW_PAD + self.diameter + self.gap + self.title_pad
    }
    fn title_width(self, width: f32, team_icon: bool) -> f32 {
        let tools = self.tool * 2. + Self::TOOL_GAP;
        let team = if team_icon { 14. + self.title_gap } else { 0. };
        let padding = self.title_pad * 2. - Self::ICON_INSET;
        let reserved = self.inset * 2.
            + self.diameter
            + self.gap * 3.
            + tools
            + self.drag
            + padding
            + self.title_gap
            + Self::CHEVRON
            + team;
        (width - reserved).clamp(1., self.title_max)
    }
}

// Center the spare pixels on short hosts so both views end on a full row.
fn side_padding(high: f32) -> f32 {
    let room = high - 2. * SIDE_INSET - HEADER_H - BOTTOM;
    let row = ROW_H;
    if room < row || room >= row * SIDE_ROWS as f32 {
        return SIDE_INSET;
    }
    // Reclaim up to four points from each inset before dropping a whole row.
    let spare = room % row;
    let adjustment = if row - spare <= 8. {
        spare - row
    } else {
        spare
    };
    SIDE_INSET + adjustment * 0.5
}

// The team picker reserves one space switch above the status rows.
// Side docks keep enough height to stay vertical even with one task.
fn panel_height(rows: usize, space_switch: bool, side: i8, limit: f32) -> f32 {
    let base = HEADER_H + BOTTOM;
    let top_max = base + ROW_H * VISIBLE_ROWS as f32;
    let (min, max) = if side == 0 {
        (96., top_max)
    } else {
        (top_max, base + ROW_H * SIDE_ROWS as f32)
    };
    let extra = if space_switch { 34. } else { 0. };
    (base + ROW_H * rows as f32 + extra)
        .clamp(min, max)
        .min(limit)
}

fn fade(v: f32, start: f32, end: f32) -> f32 {
    let t = ((v - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Default)]
struct IslandRows {
    source: std::sync::Weak<Board>,
    day: Option<jiff::civil::Date>,
    column: Option<Id>,
    items: std::rc::Rc<Vec<usize>>,
    preview: Option<usize>,
    total: usize,
    done: usize,
    today: usize,
    late: usize,
}

impl IslandRows {
    fn refresh(&mut self, board: &Arc<Board>, column: Option<&Id>, day: jiff::civil::Date) {
        if self.source.as_ptr() == Arc::as_ptr(board)
            && self.column.as_ref() == column
            && self.day == Some(day)
        {
            return;
        }
        let mut next = Self {
            source: Arc::downgrade(board),
            column: column.cloned(),
            day: Some(day),
            ..Self::default()
        };
        let today = day.to_string();
        let mut items = Vec::new();

        let mut best = 0;
        for (i, t) in board.tasks.iter().enumerate() {
            if t.deleted || column != Some(&t.col) {
                continue;
            }
            next.total += 1;
            next.done += usize::from(t.done);
            if !t.done {
                // One pass through the snapshot. Keep the user's order for ties.
                let priority = if !t.due.is_empty() && t.due < today {
                    next.late += 1;
                    3
                } else if t.due == today {
                    next.today += 1;
                    2
                } else {
                    1
                };
                if priority > best {
                    best = priority;
                    next.preview = Some(i);
                }
            }
            items.push(i);
        }

        // Keep a real title in the folded preview even when every task is complete.
        next.preview = next.preview.or_else(|| items.first().copied());
        next.items = std::rc::Rc::new(items);
        *self = next;
    }
}

struct Island {
    reorder: reorder::Reorder,
    rows: IslandRows,
    desk: Entity<Desk>,
    meter: Meter,
    just_checked: Option<(Id, Instant)>,
    selection: Option<(bool, Option<Id>)>,
    task_scroll: UniformListScrollHandle,
    changed: Instant,
    picking: bool,
    drag_picker: bool,
    picker_focus: FocusHandle,
    over: Option<bool>,
    highlight: usize,
    scroll: ScrollHandle,
    motion: Spring,
    feedback: [Spring; 2],
    more: bool,
    content: Option<Spring>,
    last: Option<[i32; 6]>,
    bounds: V,
    epoch: u64,
    auto: bool,
    side: i8,
    moves: u64,
    edge: Option<bool>,
    pin: Option<bool>,
}
impl Island {
    fn realign(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.moves += 1;
        let seq = self.moves;
        cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(160))
                    .await;
                if this
                    .update_in(cx, |s, w, cx| {
                        if s.moves != seq {
                            return true;
                        }
                        let Some((side, bounds)) = platform::dock(w, s.edge.unwrap_or(true)) else {
                            return false;
                        };
                        s.side = side;
                        s.last = None;
                        s.desk.update(cx, |d, _| {
                            if d.data.settings.prefs["bounds"] != bounds && !d.pending {
                                d.run(Command::Pref(json!({"bounds":bounds})));
                            }
                        });
                        cx.notify();
                        true
                    })
                    .unwrap_or(true)
                {
                    break;
                }
            }
        })
        .detach();
    }
    // The native hover flag follows the clipped window, even across occluding
    // controls, scrollbars and native caption areas.
    fn track_pointer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let over = w.is_window_hovered();
        if (self.over == Some(true) && !over) || !self.motion.open() {
            for fade in &mut self.feedback {
                if fade.open() {
                    fade.target(0., 42., Instant::now());
                }
            }
        }
        if self.over == Some(over) || (!over && self.busy(cx)) {
            return;
        }
        let initial = self.over.is_none();
        self.over = Some(over);
        self.epoch += 1;
        let epoch = self.epoch;
        if !self.auto || self.motion.open() == over {
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(if over {
                    180
                } else if initial {
                    1600
                } else {
                    600
                }))
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                if !s.auto || epoch != s.epoch || w.is_window_hovered() != over {
                    return;
                }
                if !over {
                    if s.busy(cx) {
                        // Re-evaluate on the first render after a drag or editor closes.
                        s.over = None;
                        return;
                    }
                    if s.picking || s.more {
                        s.close_picker(w, cx);
                    }
                }
                s.motion.change(over);
                cx.notify()
            });
        })
        .detach();
    }
    fn busy(&self, cx: &Context<Self>) -> bool {
        cx.has_active_drag()
            || self
                .desk
                .read(cx)
                .detail
                .as_ref()
                .is_some_and(|(_, weak)| weak.upgrade().is_some())
    }
    fn fold(&mut self, cx: &mut Context<Self>) {
        self.epoch += 1;
        self.motion.change(!self.motion.open());
        cx.notify()
    }

    fn folded(
        &self,
        status: &Status,
        badge_x: f32,
        current: Option<&Column>,
        board: &Board,
        cx: &Context<Self>,
    ) -> Div {
        let preview = self.rows.preview.map(|i| &board.tasks[i]);
        let (alert, color) = status.alert(current);
        let urgent = status.late + status.today > 0;
        if self.side != 0 {
            // The caption stays upright even on the left and right edges.
            let name = current.map_or(
                if status.count == 0 && status.total > 0 {
                    "完成"
                } else {
                    "待办"
                },
                |c| c.name.as_str(),
            );
            return col()
                .size_full()
                .items_center()
                .pt(px(TAB_RING_Y + 17.))
                .child(
                    label(name.to_owned(), 12., current.map_or(QUIET, state_color))
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(px(17.))
                        .max_w(px(TAB_W - 10.))
                        .truncate(),
                )
                .when(urgent, |d| d.child(dot(color).size(px(6.)).mt(px(3.))));
        }
        let title = preview.map_or_else(|| alert.clone(), |t| t.title.clone());
        let name = current.map_or("暂无状态", |c| c.name.as_str()).to_owned();
        let tint = current.map_or(QUIET, state_color);
        row().size_full().pl(px(badge_x + 22.)).pr(px(26.)).child(
            col()
                .flex_1()
                .min_w_0()
                .justify_center()
                .gap(px(1.))
                .child(
                    label(title, 14., if preview.is_some() { PAPER } else { color })
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(19.))
                        .truncate()
                        .id("summary")
                        .occlude()
                        .cursor_pointer()
                        .active(|d| d.opacity(0.7))
                        .on_click(cx.listener(|s, _, _, cx| s.fold(cx))),
                )
                .child(
                    row()
                        .min_w_0()
                        .h(px(16.))
                        .gap(px(6.))
                        .child(label(name, 12., tint).min_w_0().truncate())
                        .when(urgent, |d| {
                            d.child(label(alert, 12., color).flex_shrink_0())
                        }),
                ),
        )
    }

    fn heading(
        &self,
        current: Option<&Column>,
        width: f32,
        small: bool,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let name = current.map_or("暂无状态", |c| c.name.as_str()).to_owned();
        let team = self.desk.read(cx).island_team;
        let space = if team { "团队" } else { "个人" };
        let hint = format!("{space}空间 · {name} · 切换状态");
        let tint = current.map_or(0x9dcfff, state_color);
        let grid = IslandGrid::new(small);
        let title_width = grid.title_width(width, team && !small);
        let title_size = if small { 15. } else { 17. };
        row()
            .when(self.side > 0, |d| d.flex_row_reverse())
            .h(px(HEADER_H))
            .flex_shrink_0()
            .px(px(grid.inset))
            .pt(px(HEADER_TOP))
            .gap(px(grid.gap))
            .child(
                row()
                    .id("fold")
                    .occlude()
                    .h_full()
                    .cursor_pointer()
                    .justify_center()
                    .flex_shrink_0()
                    .child(div().size(px(grid.diameter)))
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.close_picker(w, cx);
                        s.fold(cx)
                    })),
            )
            .child(
                row()
                    .id("select-state")
                    .occlude()
                    .group("select-state")
                    .h(px(32.))
                    // The chevron already carries an inset inside its view box.
                    .pl(px(grid.title_pad))
                    .pr(px(grid.title_pad - IslandGrid::ICON_INSET))
                    .gap(px(grid.title_gap))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .when(
                        !self.picking && (team || ui::text_span(&name, title_size) > title_width),
                        |d| d.tooltip(island_tip(hint, cx)),
                    )
                    .when(self.picking, |d| {
                        d.bg(rgb(0x19191b)).hover(|d| d.bg(rgb(0x2c2c2e)))
                    })
                    .when(!self.picking, |d| d.hover(|d| d.bg(rgba(0xffffff18))))
                    .active(|d| d.bg(rgb(CONTROL)))
                    .when(team && !small, |d| d.child(icon(I::Layers, 14., ACCENT)))
                    .child(
                        label(name, title_size, if self.picking { ACCENT } else { tint })
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .max_w(px(title_width)),
                    )
                    .child(
                        icon(
                            if self.picking {
                                I::ChevronUp
                            } else {
                                I::ChevronDown
                            },
                            IslandGrid::CHEVRON,
                            if self.picking { ACCENT } else { QUIET },
                        )
                        .group_hover("select-state", |d| d.text_color(white())),
                    )
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.picking {
                            s.close_picker(w, cx)
                        } else {
                            s.open_picker(false, w, cx)
                        }
                    })),
            )
            .on_drag_move(cx.listener(|s, e: &DragMoveEvent<ui::Drag>, w, cx| {
                if !s.picking && e.bounds.contains(&e.event.position) && !e.drag(cx).lane {
                    s.open_picker(true, w, cx);
                }
            }))
            .child(div().flex_1().min_w(px(grid.drag)))
            .child(self.actions(small, w, cx))
    }

    fn actions(&self, small: bool, w: &mut Window, cx: &Context<Self>) -> Div {
        let now = Instant::now();
        let mut button = |index: usize, id, glyph| {
            let amount = self.feedback[index].value(now, w).clamp(0., 1.);
            tool(id, glyph, small, amount)
                .when(id == "add", |d| d.tooltip(island_tip("快速添加", cx)))
                .on_hover(cx.listener(move |s, entered: &bool, _, cx| {
                    s.feedback[index].target(
                        if *entered { 1. } else { 0. },
                        if *entered { 52. } else { 40. },
                        Instant::now(),
                    );
                    cx.notify();
                }))
        };
        row()
            .flex_shrink_0()
            .gap(px(IslandGrid::TOOL_GAP))
            .when(self.side > 0, |d| d.flex_row_reverse())
            .child(
                button(0, "add", I::Plus).on_click(cx.listener(|s, _, w, cx| {
                    s.close_picker(w, cx);
                    s.desk
                        .update(cx, |d, cx| d.quick_add_for(d.island_team, cx))
                })),
            )
            .child(
                button(1, "more", I::Ellipsis)
                    .when(self.more, |d| d.bg(rgb(CONTROL)))
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.close_picker(w, cx);
                        s.more = true;
                        s.picker_focus.focus(w, cx);
                        cx.notify();
                    })),
            )
    }

    fn more_menu(&self, cx: &Context<Self>) -> Div {
        let entry = |id: &'static str, glyph, title: &'static str| {
            row()
                .id(id)
                .occlude()
                .h(px(32.))
                .px(px(9.))
                .gap(px(9.))
                .rounded(px(ui::nested(14., 4.)))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(HOVER)))
                .active(|d| d.bg(rgb(SELECTED)))
                .child(icon(glyph, 16., QUIET))
                .child(label(title, 13., PAPER))
        };
        div()
            .absolute()
            .inset_0()
            .track_focus(&self.picker_focus)
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.close_picker(w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("dismiss-options")
                    .occlude()
                    .on_click(cx.listener(|s, _, w, cx| s.close_picker(w, cx))),
            )
            .child(
                col()
                    .absolute()
                    .top(px(43.))
                    .w(px(155.))
                    .p(px(4.))
                    .when(self.side > 0, |d| d.left(px(10.)))
                    .when(self.side <= 0, |d| d.right(px(10.)))
                    .bg(rgb(0x1e1e20))
                    .border_1()
                    .border_color(rgb(0x39393d))
                    .rounded(px(14.))
                    .shadow_lg()
                    .child(
                        entry("pin", I::Pin, "保持展开")
                            .child(div().flex_1())
                            .when(!self.auto, |d| d.child(icon(I::Check, 16., ACCENT)))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.epoch += 1;
                                s.close_picker(w, cx);
                                s.desk.update(cx, |d, cx| {
                                    d.run(Command::Pref(json!({"autoFold":!s.auto})));
                                    cx.notify()
                                })
                            })),
                    )
                    .child(entry("hide", I::X, "隐藏灵动岛").on_click(cx.listener(
                        |s, _, w, cx| {
                            s.desk.update(cx, |d, cx| {
                                d.island = None;
                                d.run(Command::Pref(json!({"islandVisible":false})));
                                cx.notify();
                            });
                            w.remove_window();
                        },
                    ))),
            )
    }

    fn options(&self, cx: &Context<Self>) -> Vec<(Id, String, u32)> {
        let desk = self.desk.read(cx);
        desk.space_board(desk.island_team)
            .settings
            .columns
            .iter()
            .map(|c| (c.id.clone(), c.name.clone(), c.color))
            .collect()
    }

    fn close_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picker_focus.is_focused(w) {
            w.blur(cx);
        }
        self.more = false;
        self.picking = false;
        self.drag_picker = false;
        cx.notify()
    }
    fn open_picker(&mut self, drag: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.more = false;
        self.picking = true;
        self.drag_picker = drag;
        if !drag {
            self.picker_focus.focus(w, cx);
        }
        let selected = self.desk.read(cx).island_state().map(|c| &c.id);
        self.highlight = self
            .options(cx)
            .iter()
            .position(|(id, _, _)| Some(id) == selected)
            .unwrap_or(0);
        self.scroll
            .scroll_to_item(self.highlight / self.picker_columns());
        cx.notify()
    }
    fn picker_columns(&self) -> usize {
        if self.side == 0 { 2 } else { 1 }
    }
    fn select(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.desk.read(cx).pending {
            return;
        }
        self.close_picker(w, cx);
        self.desk.update(cx, |d, cx| {
            if d.island_col.as_ref() == Some(&id) {
                return;
            }
            d.island_col = Some(id.clone());
            let key = if d.island_team {
                "islandTeamColumn"
            } else {
                "islandColumn"
            };
            d.run(Command::Pref(json!({(key):id})));
            cx.notify();
        });
    }
    fn choice(&self, option: (Id, String, u32), i: usize, cx: &Context<Self>) -> Stateful<Div> {
        let (id, name, color) = option;
        let target = id.clone();
        let hint = name.clone();
        let selected = self
            .desk
            .read(cx)
            .island_state()
            .is_some_and(|c| c.id == id);
        row()
            .id(SharedString::from(format!("state-{id:?}")))
            .flex_1()
            .min_w_0()
            .when(name.chars().count() > 8, |d| {
                d.tooltip(island_tip(hint, cx))
            })
            .h(px(ROW_H))
            .flex_shrink_0()
            .rounded(px(12.))
            .px(px(8.))
            .gap(px(6.))
            .cursor_pointer()
            .when(i == self.highlight, |d| {
                d.bg(rgb(if selected { 0x102a42 } else { CONTROL }))
            })
            .hover(move |d| d.bg(rgb(if selected { 0x163956 } else { 0x272729 })))
            .active(|d| d.bg(rgb(0x103f68)))
            .child(
                row()
                    .w(px(16.))
                    .flex_shrink_0()
                    .justify_center()
                    .child(dot(on_black(color)).size(px(10.))),
            )
            .child(
                label(name, 13., if selected { ACCENT } else { PAPER })
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .when(selected, |d| d.child(icon(I::Check, 16., ACCENT)))
            .on_click(cx.listener(move |s, _, w, cx| s.select(id.clone(), w, cx)))
            .map(|d| {
                d.drag_over::<ui::Drag>(
                    |d, drag, _, _| if drag.lane { d } else { d.bg(rgb(0x124675)) },
                )
                .on_drop(cx.listener(move |s, drag: &ui::Drag, w, cx| {
                    s.close_picker(w, cx);
                    if drag.lane {
                        return;
                    }
                    s.desk.update(cx, |d, cx| {
                        if drag.space == d.space_board(d.island_team).settings.space
                            && !d.editing_task(&drag.key)
                            && drag.source != target
                            && d.can_gesture()
                        {
                            d.island_command(
                                Command::Move(drag.key.clone(), target.clone(), None),
                                cx,
                            );
                        }
                    });
                }))
            })
    }
    fn picker(&self, cx: &Context<Self>) -> Div {
        let options = self.options(cx);
        let desk = self.desk.read(cx);
        let team = desk.island_team;
        let columns = self.picker_columns();
        col()
            .track_focus(&self.picker_focus)
            .flex_1()
            .min_h_0()
            .mx_3()
            .pb(px(BOTTOM))
            .gap_1()
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let options = s.options(cx);
                let count = options.len();
                match e.keystroke.key.as_str() {
                    "escape" => s.close_picker(w, cx),
                    "enter" => {
                        if let Some((id, _, _)) = options.get(s.highlight) {
                            s.select(id.clone(), w, cx);
                        }
                    }
                    "up" | "down" if count > 0 => {
                        s.highlight = if e.keystroke.key == "up" {
                            (s.highlight + count - 1) % count
                        } else {
                            (s.highlight + 1) % count
                        };
                        s.scroll.scroll_to_item(s.highlight / s.picker_columns());
                        cx.notify();
                    }
                    _ => return,
                }
                cx.stop_propagation();
                w.prevent_default();
            }))
            .when(desk.team_cache.is_some(), |d| {
                d.child(
                    row()
                        .flex_shrink_0()
                        .justify_center()
                        .id("space")
                        .occlude()
                        .h(px(30.))
                        .px_2()
                        .gap_1()
                        .rounded_full()
                        .cursor_pointer()
                        .bg(rgb(CONTROL))
                        .hover(|d| d.bg(rgb(HOVER)))
                        .child(label(if team { "团队" } else { "个人" }, 12., ACCENT))
                        .child(icon(I::ChevronsUpDown, 12., ACCENT))
                        .on_click(cx.listener(|s, _, w, cx| {
                            if s.desk.read(cx).pending {
                                return;
                            }
                            s.desk.update(cx, |d, cx| {
                                d.island_team = !d.island_team;
                                let key = if d.island_team {
                                    "islandTeamColumn"
                                } else {
                                    "islandColumn"
                                };
                                d.island_col = d.data.settings.prefs[key].as_str().map(Into::into);
                                d.run(Command::Pref(json!({"islandTeam":d.island_team})));
                                cx.notify();
                            });
                            s.open_picker(false, w, cx)
                        })),
                )
            })
            .child(
                col()
                    .id("status-options")
                    .occlude()
                    .max_h(px(options.len().div_ceil(columns) as f32 * ROW_H))
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(options.chunks(columns).enumerate().map(|(i, pair)| {
                        row()
                            .h(px(ROW_H))
                            .flex_shrink_0()
                            .gap_1()
                            .children(
                                pair.iter()
                                    .cloned()
                                    .enumerate()
                                    .map(|(j, o)| self.choice(o, i * columns + j, cx)),
                            )
                            .when(pair.len() < columns && options.len() > 1, |r| {
                                r.child(div().flex_1())
                            })
                    }))
                    .vertical_scrollbar(&self.scroll),
            )
    }
    fn toggle(&mut self, key: Id, done: bool, cx: &mut Context<Self>) {
        self.desk
            .update(cx, |d, cx| d.toggle_from_island(key.clone(), cx));
        if !done {
            let at = Instant::now();
            self.just_checked = Some((key, at));
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1200))
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.just_checked
                        .as_ref()
                        .is_some_and(|(_, start)| *start == at)
                    {
                        s.just_checked = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn task(&self, board: &Board, t: &Item, small: bool, cx: &Context<Self>) -> Stateful<Div> {
        let lane = board.column(&t.col).ok();
        let tone = lane.map_or(QUIET, |c| on_black(c.color));
        let (due, due_color) = ui::Ink::new(true).date(t);
        let mark = t.mark.wrapping_sub(1);
        let marker = board
            .settings
            .marks
            .get(mark)
            .zip(board.settings.colors.get(mark));
        let done = t.done;
        let key = t.id.clone();
        let detail = t.id.clone();
        let title = match marker {
            Some((mark, _)) => format!("{} · {}", t.title, mark),
            None => t.title.clone(),
        };
        let desk = self.desk.clone();
        let grid = IslandGrid::new(small);
        let check = row()
            .id("check")
            .group("task-toggle")
            .size(px(grid.diameter))
            .flex_shrink_0()
            .justify_center()
            .cursor_pointer()
            .rounded_full()
            .tooltip(island_tip(
                if done {
                    "标为未完成"
                } else {
                    "标记完成"
                },
                cx,
            ))
            .active(|d| d.bg(rgb(CONTROL)))
            .child(ui::task_circle(done, 18., tone, ui::Ink::new(true)))
            .on_click(cx.listener(move |s, _, _, cx| s.toggle(key.clone(), done, cx)));

        let meta = row()
            .flex_shrink_0()
            .gap(px(if small { 4. } else { 8. }))
            .min_w_0()
            .overflow_hidden()
            .when_some(marker, |d, (name, &color)| {
                d.child(
                    row()
                        .gap(px(5.))
                        .min_w_0()
                        .child(dot(on_black(color)).size(px(6.)).flex_shrink_0())
                        .when(
                            !small
                                && t.due.is_empty()
                                && t.files.is_empty()
                                && ui::text_span(&t.title, 15.) < 140.,
                            |d| d.child(label(name.clone(), 12., QUIET).truncate().max_w(px(70.))),
                        ),
                )
            })
            .when(!t.files.is_empty(), |d| {
                d.child(
                    row()
                        .gap(px(2.))
                        .flex_shrink_0()
                        .child(icon(I::Paperclip, 13., QUIET))
                        .when(t.files.len() > 1, |d| {
                            d.child(label(t.files.len().to_string(), 12., QUIET))
                        }),
                )
            })
            .when(!due.is_empty(), |d| {
                d.child(
                    label(due, if small { 12. } else { 13. }, due_color)
                        .whitespace_nowrap()
                        .flex_shrink_0(),
                )
            });
        let text = row()
            .id("task")
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(6.))
            .pr(px(if small { 10. } else { 14. }))
            .cursor_grab()
            .when(
                marker.is_some() || ui::text_span(&title, 14.) > if small { 94. } else { 190. },
                |d| d.tooltip(island_tip(title, cx)),
            )
            .child(
                label(
                    t.title.clone(),
                    if small { 14. } else { 15. },
                    if done { QUIET } else { PAPER },
                )
                .flex_1()
                .min_w_0()
                .truncate()
                .when(done, |d| d.line_through()),
            )
            .child(meta)
            .on_click(move |_, _, cx| desk.update(cx, |d, cx| d.island_detail(detail.clone(), cx)))
            .on_drag(
                ui::Drag {
                    compact: self.desk.read(cx).compact,
                    card_width: 232.,
                    height: ui::task_height(t, false) as f32,
                    key: t.id.clone(),
                    text: t.title.clone(),
                    color: tone,
                    grab: Default::default(),
                    source: t.col.clone(),
                    dark: true,
                    done: t.done,
                    lane: false,
                    space: board.settings.space.clone(),
                },
                reorder::lift,
            );
        let file_key = t.id.clone();
        row()
            .id(SharedString::from(t.id.clone()))
            .drag_over::<ExternalPaths>(|d, _, _, _| d.bg(rgb(SELECTED)))
            .on_drop(cx.listener(move |s, paths: &ExternalPaths, _, cx| {
                s.desk.update(cx, |desk, cx| {
                    if desk.pending || desk.editing_task(&file_key) {
                        desk.toast("请先完成当前操作，再添加附件".into(), cx);
                        return;
                    }
                    if let Ok(task) = desk.space_board(desk.island_team).item(&file_key) {
                        desk.island_command(
                            Command::Save(Box::new(task.clone()), paths.paths().to_vec()),
                            cx,
                        );
                    }
                });
            }))
            .w_full()
            .h(px(ROW_H))
            .px(px(IslandGrid::ROW_PAD))
            .gap(px(grid.gap + grid.title_pad))
            .rounded(px(11.))
            .hover(|d| d.bg(rgb(0x19191b)))
            .active(|d| d.bg(rgb(0x232327)))
            .child(check)
            .child(text)
    }

    fn tasks(
        &self,
        board: Arc<Board>,
        items: std::rc::Rc<Vec<usize>>,
        placement: reorder::Layout,
        small: bool,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let count = placement.len(items.len());
        let scroll = self.task_scroll.clone();
        let item_h = ROW_H;
        let list = uniform_list(
            "island-tasks",
            count,
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                let offset = f32::from(scroll.0.borrow().base_handle.offset().y);
                range
                    .map(|i| {
                        let bottom = HEADER_H + (i + 1) as f32 * item_h + offset;
                        let alpha = if height >= HEADER_H + VISIBLE_ROWS as f32 * item_h {
                            1.
                        } else {
                            fade(height - bottom, -5., 6.)
                        };
                        let Some((index, shift)) = placement.row(i) else {
                            return reorder::gap(item_h, ui::Ink::new(true), ACCENT);
                        };
                        let task = &board.tasks[items[index]];
                        let landing = s.reorder.landing(&task.id);
                        div().h(px(item_h)).w_full().child(
                            s.task(&board, task, small, cx)
                                .relative()
                                .top(px(shift * item_h))
                                .when(landing > 0., |d| {
                                    d.bg(rgba((ACCENT << 8) | (landing * 42.) as u32))
                                        .rounded(px(9.))
                                })
                                .when(i > 0, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left(px(IslandGrid::new(small).text_start()))
                                            .right(px(if small { 12. } else { 16. }))
                                            .h(px(1.))
                                            .bg(rgb(0x202022)),
                                    )
                                })
                                .opacity(alpha),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.task_scroll)
        .size_full();
        col()
            .relative()
            .occlude()
            .flex_1()
            .min_h_0()
            .child(list)
            .when(count as f32 * item_h > height - HEADER_H - BOTTOM, |d| {
                d.child(
                    Scrollbar::vertical(&self.task_scroll)
                        .viewport_from_layout()
                        .styles(|style| {
                            style
                                .thumb(|thumb| thumb.width(px(4.)).bg(rgb(0x5c5c61)))
                                .thumb_hover(|thumb| thumb.bg(rgb(QUIET)))
                        }),
                )
            })
    }
}

impl Render for Island {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if (self.picking || self.more)
            && (!self.motion.open() || self.drag_picker && !cx.has_active_drag())
        {
            self.close_picker(w, cx);
        }
        let frame = Instant::now();
        let v = self.motion.value(frame, w).clamp(0., 1.);
        let desk = self.desk.clone();
        let s = desk.read(cx);
        let prefs = &s.data.settings.prefs;
        let edge = prefs["edgeIsland"] != false;
        let pin = prefs["pinned"] != false;
        let auto = prefs["autoFold"] != false;
        if self.auto != auto {
            self.epoch += 1;
            self.over = None;
            self.auto = auto;
        }
        if self.edge != Some(edge) || self.bounds != prefs["bounds"] {
            self.last = None;
            self.bounds = prefs["bounds"].clone();
            self.edge = Some(edge);
            self.realign(w, cx);
        }
        self.track_pointer(w, cx);
        let full = f32::from(w.viewport_size().width).max(1.);
        let high = f32::from(w.viewport_size().height).max(1.);
        let s = desk.read(cx);
        let board = s.space_board(s.island_team);
        let current = s.island_state();
        let selected = (s.island_team, current.map(|c| c.id.clone()));
        if self.selection.as_ref() != Some(&selected) {
            self.reorder.cancel();
            self.selection = Some(selected);
            self.task_scroll = UniformListScrollHandle::default();
            self.changed = Instant::now();
            self.just_checked = None;
        }
        self.rows
            .refresh(board, current.map(|c| &c.id), jiff::Zoned::now().date());
        let IslandRows {
            today,
            late,
            done,
            total,
            ..
        } = self.rows;
        let items = self.rows.items.clone();
        if self.picking || v <= 0.57 {
            self.reorder.cancel();
        }
        self.reorder
            .update(board, w, cx.has_active_drag(), s.pending);
        let lane = self.rows.column.clone().unwrap_or_default();
        let placement = self.reorder.layout(&lane);
        let target = reorder::Target {
            column: lane.clone(),
            rows: items.clone(),
            header: 0.,
            height: ROW_H,
            scroll: self.task_scroll.0.borrow().base_handle.clone(),
            bottoms: None,
        };
        // Preserve the saved HWND. The queue never increases the visible height.
        let pad_x = if edge && self.side == 0 {
            TOP_INSET
        } else {
            0.
        };
        let pad_y = if self.side != 0 {
            side_padding(high)
        } else {
            0.
        };
        let inner_w = (island_width(full, self.side) - 2. * pad_x).max(1.);
        let capacity = (high - 2. * pad_y).max(1.);
        let goal = if self.picking {
            let rows = board
                .settings
                .columns
                .len()
                .div_ceil(self.picker_columns())
                .max(1);
            panel_height(rows, s.team_cache.is_some(), self.side, capacity)
        } else {
            panel_height(placement.len(items.len()), false, self.side, capacity)
        }
        .max(if self.more { 130_f32.min(capacity) } else { 0. });
        let content = self
            .content
            .get_or_insert_with(|| Spring::new(goal, goal, 26.));
        content.target(goal, 26., frame);
        let inner_h = content.value(frame, w).clamp(1., capacity);
        let expanded = inner_h + 2. * pad_y;
        let ratio = self.meter.follow(done as f32 / total.max(1) as f32, w);
        let status = Status {
            count: total - done,
            ratio,
            today,
            late,
            total,
            acknowledged: self
                .just_checked
                .as_ref()
                .is_some_and(|(id, _)| board.item(id).is_ok_and(|t| t.done && !t.deleted)),
        };
        let (compact, badge_x) = if self.side == 0 && v < 1. {
            let task = self.rows.preview.map(|i| &board.tasks[i]);
            let (alert, _) = status.alert(current);
            let title = task.map_or(alert.as_str(), |t| t.title.as_str());
            let state = current.map_or("暂无状态", |c| c.name.as_str());
            let extra = if late + today > 0 {
                6. + summary_width(&alert, 12., false, w)
            } else {
                0.
            };
            compact_layout(
                summary_width(title, 14., true, w),
                summary_width(state, 12., false, w) + extra,
            )
        } else {
            (TAB_W, TAB_W * 0.5)
        };
        let [left, mut top, width, height] = outline(full, expanded, self.side, v, compact);
        if self.side != 0 {
            top += (high - expanded) * 0.5;
        }
        let path = contour(width, height, edge.then_some(self.side), v);
        let shoulder = match self.side {
            0 if edge => path[24].0,
            0 => 0.,
            _ => path[24].1,
        };
        let inset_x = if self.side == 0 { shoulder } else { 0. };
        let inset_y = if self.side == 0 {
            0.
        } else {
            shoulder + (pad_y - SIDE_INSET) * v
        };
        let key =
            [left, top, width, height, w.scale_factor(), v].map(|f| (f * 1000.).round() as i32);
        if self.last != Some(key) || self.pin != Some(pin) {
            clip(w, &path, left, top, (self.pin != Some(pin)).then_some(pin));
            self.pin = Some(pin);
            self.last = Some(key);
        }
        let mut body = col()
            .id("island-body")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .child(surface(path))
            // Windows handles movement on exposed pixels. Interactive controls
            // occlude this sibling, keeping their clicks, scroll and drag gestures.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .cursor_grab()
                    .window_control_area(WindowControlArea::Drag),
            );
        // A single persistent control travels from the compact badge to the
        // header. The surrounding labels can change without ghosting the count.
        let small = inner_w < 290.;
        let (start_x, start_y, size) = if self.side == 0 {
            (badge_x, COMPACT_H * 0.5, 26.)
        } else {
            (TAB_W * 0.5, TAB_RING_Y, 26.)
        };
        let grid = IslandGrid::new(small);
        let end_size = grid.diameter;
        let end_x = pad_x + grid.inset + end_size * 0.5;
        let size = size + (end_size - size) * v;
        let flex = shoulder - shoulder_base(self.side, v);
        let x = start_x + (end_x - start_x) * v + if pad_x > 0. { flex } else { 0. };
        // Mirror the badge and heading on the right, never the task text.
        let x = if self.side > 0 { width - x } else { x };
        let y = start_y
            + (pad_y + (HEADER_H + HEADER_TOP) * 0.5 - start_y) * v
            + if pad_y > 0. { flex } else { 0. };
        if v < 0.48 {
            body = body.child(
                div()
                    .absolute()
                    .left(px(x - start_x))
                    .top(px(y - start_y))
                    .w(px(compact))
                    .h(px(if self.side == 0 { COMPACT_H } else { TAB_H }))
                    .opacity(1. - fade(v, 0., 0.48))
                    .child(self.folded(&status, badge_x, current, board, cx)),
            );
        }
        if v > 0.57 {
            let elapsed = self.changed.elapsed().as_secs_f32();
            if elapsed < 0.18 {
                w.request_animation_frame();
            }
            let enter = ui::ease(elapsed / 0.18);
            let visible_w = (width - 2. * inset_x).max(1.);
            body = body.child(
                col()
                    .absolute()
                    .left(px(inset_x))
                    .top(px(inset_y))
                    .w(px(visible_w))
                    .h(px(inner_h))
                    .opacity(fade(v, 0.63, 0.93))
                    .child(self.heading(current, visible_w, small, w, cx))
                    .when(self.picking, |d| d.child(self.picker(cx)))
                    .when(!self.picking, |d| {
                        let available = height - 2. * inset_y;
                        let body = col()
                            .id("island-drop")
                            .on_drag_move(cx.listener(
                                move |s, e: &DragMoveEvent<ui::Drag>, _, cx| {
                                    let desk = s.desk.read(cx);
                                    let board = desk.space_board(desk.island_team);
                                    let drag = e.drag(cx);
                                    if !desk.can_gesture() || drag.lane {
                                        return;
                                    }
                                    s.reorder.hover(board, &target, e, drag, || {
                                        let at = target
                                            .rows
                                            .iter()
                                            .position(|i| board.tasks[*i].id == drag.key)?;
                                        Some(reorder::Slot {
                                            column: target.column.clone(),
                                            at,
                                        })
                                    });
                                },
                            ))
                            .on_drop(cx.listener(move |s, d: &ui::Drag, w, cx| {
                                s.desk.update(cx, |desk, cx| {
                                    if desk.can_gesture()
                                        && !desk.editing_task(&d.key)
                                        && !d.lane
                                        && let Some(command) = s.reorder.drop_task(
                                            desk.space_board(desk.island_team),
                                            d,
                                            &lane,
                                            w,
                                        )
                                    {
                                        desk.island_command(command, cx);
                                    }
                                });
                                cx.notify();
                            }))
                            .flex_1()
                            .min_h_0()
                            .mx(px(grid.inset - IslandGrid::ROW_PAD))
                            .pb(px(BOTTOM))
                            .relative()
                            .top(px(4. * (1. - enter * fade(v, 0.68, 0.94))))
                            .opacity(enter * fade(v, 0.68, 0.94));
                        if items.is_empty() && !placement.has_gap() {
                            d.child(
                                body.child(
                                    row()
                                        .flex_1()
                                        .justify_center()
                                        .gap_2()
                                        .child(icon(I::List, 18., QUIET))
                                        .child(label("暂无任务", 13., QUIET)),
                                ),
                            )
                        } else {
                            d.child(body.child(self.tasks(
                                board.clone(),
                                items,
                                placement,
                                small,
                                available,
                                cx,
                            )))
                        }
                    })
                    .when(self.more, |d| d.child(self.more_menu(cx))),
            );
        }
        let hint = format!("剩余 {} 项 · 已完成 {} 项", status.count, done);
        body = body.child(
            row()
                .absolute()
                .id("island-meter")
                .rounded_full()
                .hover(|d| d.bg(rgba(0xffffff21)))
                .active(|d| d.bg(rgba(0xffffff32)))
                .occlude()
                .left(px(x - size * 0.5 - BADGE_HALO))
                .top(px(y - size * 0.5 - BADGE_HALO))
                .size(px(size + 2. * BADGE_HALO))
                .justify_center()
                .cursor_pointer()
                .when(v > 0.96, |d| d.tooltip(island_tip(hint, cx)))
                .on_click(cx.listener(|s, _, w, cx| {
                    s.close_picker(w, cx);
                    s.fold(cx);
                    cx.stop_propagation();
                }))
                .child(status.meter(size)),
        );
        col()
            .size_full()
            .relative()
            .font_family("Microsoft YaHei UI")
            .text_color(white())
            .text_size(px(13.))
            .child(body)
            .children(self.reorder.overlay(w))
    }
}
impl Desk {
    fn editing_task(&self, id: &str) -> bool {
        let editing = |p: &Panel| matches!(p,Panel::Task(e) if e.task.id==id);
        self.panel.as_ref().is_some_and(editing) || self.previous.as_ref().is_some_and(editing)
    }
    fn toggle_from_island(&mut self, id: Id, cx: &mut Cx) {
        if self.editing_task(&id) {
            self.toast("该任务正在编辑，请先保存或取消".into(), cx);
        } else {
            self.island_command(Command::Toggle(id), cx);
        }
    }
    fn island_command(&mut self, command: Command, cx: &mut Cx) {
        if self.island_team != self.team_view {
            let dest = self.space_board(self.island_team).settings.space.clone();
            if self.send.try_send(Request::Side(dest, command)).is_err() {
                self.toast("资料服务繁忙".into(), cx);
            }
        } else {
            self.run(command);
        }
        cx.notify();
    }
    pub fn toggle_island(&mut self, cx: &mut Cx) {
        if self.island_opening {
            return;
        }
        if let Some(h) = self.island.take()
            && h.update(cx, |_, w, _| {
                platform::show(w, false);
                w.remove_window();
            })
            .is_ok()
        {
            return;
        }
        self.island_opening = true;
        let copy = cx.entity();
        let mut bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
        if let Some(display) = cx.primary_display() {
            bounds.origin.y = display.bounds().origin.y;
        }
        let open = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                kind: WindowKind::PopUp,
                is_movable: true,
                titlebar: None,
                focus: false,
                is_resizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |w, cx| {
                platform::register_drag_window(w, true);
                let prefs = &copy.read(cx).data.settings.prefs;
                let b = &prefs["bounds"];
                if b.is_object() {
                    let v = |k: &str| b[k].as_i64().unwrap_or_default() as i32;
                    platform::position(
                        w,
                        v("x"),
                        v("y"),
                        v("width").clamp(280, 3000),
                        v("height").clamp(220, 3000),
                        prefs["pinned"] != false,
                    );
                }
                // Restored side docks must not flash the top contour on the first frame.
                let side = if b.is_object() && prefs["edgeIsland"] != false {
                    platform::dock(w, true).map_or(0, |(side, _)| side)
                } else {
                    0
                };
                let view = cx.new(|cx: &mut Context<Island>| {
                    cx.observe_window_bounds(w, |s, w, cx| s.realign(w, cx))
                        .detach();
                    cx.observe(&copy, |_, _, cx| cx.notify()).detach();
                    cx.observe_window_activation(w, |s, w, cx| {
                        if !w.is_window_active() && (s.picking || s.more) && !s.drag_picker {
                            s.close_picker(w, cx);
                        }
                    })
                    .detach();
                    Island {
                        picking: false,
                        more: false,
                        drag_picker: false,
                        picker_focus: cx.focus_handle(),
                        over: None,
                        highlight: 0,
                        scroll: ScrollHandle::new(),
                        desk: copy,
                        meter: Meter {
                            from: 0.,
                            goal: 0.,
                            at: Instant::now(),
                        },
                        rows: IslandRows::default(),
                        reorder: reorder::Reorder::default(),
                        just_checked: None,
                        selection: None,
                        task_scroll: UniformListScrollHandle::default(),
                        changed: Instant::now(),
                        motion: Spring::new(0., 1., 22.),
                        feedback: std::array::from_fn(|_| Spring::new(0., 0., 42.)),
                        content: None,
                        last: None,
                        bounds: V::Null,
                        epoch: 0,
                        auto: true,
                        side,
                        moves: 0,
                        edge: None,
                        pin: None,
                    }
                });
                // Component defaults paint the theme background under translucent pixels.
                cx.new(|cx| gpui_kit::base::Root::new(view, w, cx).bg(rgba(0)))
            },
        );
        cx.spawn(async move |this, cx| {
            let outcome = open.await;
            let _ = this.update(cx, |s, cx| {
                s.island_opening = false;
                match outcome {
                    Ok(h) => s.island = Some(h.into()),
                    Err(e) => s.error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
impl Desk {
    fn island_detail(&mut self, key: Id, cx: &mut Cx) {
        if let Some((window, editor)) = &self.detail
            && editor.upgrade().is_some()
            && window.update(cx, |_, w, _| w.activate_window()).is_ok()
        {
            return;
        }
        let team = self.island_team;
        let space = self.space_board(team).settings.space.clone();
        let primary = self.send.clone();
        let (out, result) = async_channel::bounded(1);
        if self
            .send
            .try_send(Request::Job(
                space.clone(),
                Box::new(move |svc| {
                    let store = &svc.store;
                    let draft = format!("island:{key}");
                    let result = (|| -> anyhow::Result<_> {
                        use rusqlite::OptionalExtension;
                        let body = store
                            .conn()
                            .query_row("SELECT body FROM drafts WHERE id=?1", [&draft], |r| {
                                r.get::<_, String>(0)
                            })
                            .optional()?;
                        let item = store.board.item(&key)?.clone();
                        anyhow::ensure!(!item.deleted, "任务已回收");
                        Ok((
                            store.root.clone(),
                            Arc::new(store.board.clone()),
                            item,
                            draft,
                            body,
                        ))
                    })();
                    let _ = out.try_send(result);
                }),
            ))
            .is_err()
        {
            self.error = "资料服务繁忙".into();
            return;
        }
        cx.spawn(async move |this, cx| {
            let Ok(result) = result.recv().await else {
                return;
            };
            let (root, data, item, draft, body) = match result {
                Ok(v) => v,
                Err(e) => {
                    let _ = this.update(cx, |s, cx| s.toast(e.to_string(), cx));
                    return;
                }
            };
            let Some(task) = this
                .update(cx, |s, cx| {
                    if s.island_team != team
                        || s.space_board(team).settings.space != space
                        || s.detail
                            .as_ref()
                            .is_some_and(|(_, e)| e.upgrade().is_some())
                    {
                        return None;
                    }
                    let bounds = Bounds::centered(None, size(px(496.), px(670.)), cx);
                    Some(open_surface(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            window_min_size: Some(size(px(430.), px(390.))),
                            titlebar: Some(TitlebarOptions {
                                title: Some("同页 · 灵动岛任务".into()),
                                appears_transparent: true,
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        cx,
                        move |w, cx| {
                            cx.new(|cx: &mut Cx| {
                                let (notify, notices) = async_channel::unbounded();
                                let (output, recv) = async_channel::bounded(1);
                                let mut child = Self::build(
                                    Backend {
                                        send: primary,
                                        recv,
                                        notify,
                                        notices,
                                    },
                                    root,
                                    Some(output),
                                    w,
                                    cx,
                                );
                                child.splash = None;
                                child.ready = true;
                                child.data = data;
                                child.team_view = team;
                                if let Some(text) = body {
                                    child.drafts.insert(draft, text);
                                }
                                child.task(item, w, cx);
                                child
                            })
                        },
                    ))
                })
                .ok()
                .flatten()
            else {
                return;
            };
            let opened = task.await;
            let _ = this.update(cx, |s, cx| {
                match opened {
                    Ok((handle, child)) => {
                        // Closing an unchanged detail generates no board event. Wake the
                        // island so a pointer exit deferred during editing can finish.
                        cx.observe_release(&child, |desk, _, cx| {
                            desk.detail = None;
                            cx.notify();
                        })
                        .detach();
                        s.detail = Some((handle, child.downgrade()));
                    }
                    Err(e) => s.toast(e.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Spring, contour, outline, panel_height};

    #[test]
    fn heading_reserves_space_for_drag_and_matches_task_guides() {
        for (small, width) in [(true, super::SIDE_WIDTH), (false, 290.)] {
            let grid = super::IslandGrid::new(small);
            assert!(grid.gap >= super::BADGE_HALO);
            assert!(
                grid.title_width(width, !small)
                    >= super::ui::text_span("进行中的", if small { 15. } else { 17. })
            );
            let row_left = grid.inset - super::IslandGrid::ROW_PAD;
            let label = grid.inset + grid.diameter + grid.gap + grid.title_pad;
            assert_eq!(row_left + grid.text_start(), label);
        }
    }

    #[test]
    fn island_rows_track_selection_snapshot_and_midnight() {
        use super::{Arc, Board, IslandRows, Item};
        let mut board = Board::default();
        let column = &board.settings.columns[0];
        let mut task = Item::new(column, "Next");
        task.due = "2026-12-16".into();
        let mut done = Item::new(column, "Done");
        done.done = true;
        let mut removed = task.clone();
        removed.deleted = true;
        board.tasks = vec![Arc::new(done), Arc::new(task), Arc::new(removed)];
        let board = Arc::new(board);
        let mut rows = IslandRows::default();
        let day = jiff::civil::date(2026, 12, 16);
        rows.refresh(&board, Some(&board.settings.columns[0].id), day);
        assert_eq!(*rows.items, [0, 1]);
        assert_eq!(rows.preview, Some(1));
        assert_eq!((rows.total, rows.done, rows.today, rows.late), (2, 1, 1, 0));
        let copy = rows.items.clone();
        rows.refresh(&board, Some(&board.settings.columns[0].id), day);
        assert!(std::rc::Rc::ptr_eq(&copy, &rows.items));
        rows.refresh(
            &board,
            Some(&board.settings.columns[0].id),
            day.tomorrow().unwrap(),
        );
        assert_eq!((rows.today, rows.late), (0, 1));
        rows.refresh(&board, Some(&board.settings.columns[1].id), day);
        assert!(rows.items.is_empty());
        let mut finished = (*board).clone();
        finished.tasks.truncate(1);
        let finished = Arc::new(finished);
        rows.refresh(&finished, Some(&finished.settings.columns[0].id), day);
        assert_eq!((rows.total, rows.done, rows.preview), (1, 1, Some(0)));
        rows.refresh(&finished, None, day);
        assert!(rows.items.is_empty());
        rows.refresh(&Arc::new(Board::default()), None, day);
        assert_eq!(rows.total, 0);
        assert!(rows.items.is_empty());
    }

    #[test]
    fn summary_tracks_deadlines_and_preserves_manual_order_for_ties() {
        use super::{Arc, Board, IslandRows, Item};
        let mut board = Board::default();
        let column = &board.settings.columns[0];
        let mut rows = IslandRows::default();
        let day = jiff::civil::date(2026, 12, 16);
        for (due, done) in [
            ("", false),
            ("2026-12-16", false),
            ("2026-12-15", true),
            ("2026-12-14", false),
            ("2026-12-13", false),
        ] {
            let mut item = Item::new(column, "Preview");
            item.due = due.into();
            item.done = done;
            board.tasks.push(Arc::new(item));
        }
        let mut board = Arc::new(board);
        rows.refresh(&board, Some(&board.settings.columns[0].id), day);
        assert_eq!(rows.preview, Some(3));
        Arc::make_mut(&mut board).tasks.truncate(3);
        rows.refresh(&board, Some(&board.settings.columns[0].id), day);
        assert_eq!(rows.preview, Some(1));
        rows.refresh(
            &board,
            Some(&board.settings.columns[0].id),
            jiff::civil::date(2026, 12, 12),
        );
        assert_eq!(rows.preview, Some(0));
    }

    #[test]
    fn island_never_aggregates_missing_or_removed_states() {
        let board = super::Board::default();
        for saved in [None, Some(""), Some("removed")] {
            assert_eq!(
                super::column_for(&board, saved).unwrap().id,
                board.settings.columns[0].id
            );
        }
        let other = &board.settings.columns[1].id;
        assert_eq!(&super::column_for(&board, Some(other)).unwrap().id, other);
    }

    #[test]
    fn compact_layout_centers_the_badge_and_longer_line() {
        for (title, state) in [(37., 24.), (28., 92.), (250., 30.)] {
            let (width, x) = super::compact_layout(title, state);
            assert!((146.0..=238.0).contains(&width));
            let end = x + 22. + title.max(state).min(144.);
            assert!((x - 13. - (width - end)).abs() <= 1.);
        }
    }

    #[test]
    fn folded_summary_prioritizes_deadlines_and_keeps_remaining_count() {
        let mut status = super::Status {
            count: 3,
            total: 4,
            today: 2,
            late: 1,
            ratio: 0.25,
            acknowledged: true,
        };
        assert_eq!(status.alert(None), ("逾期 1".into(), super::OVERDUE));
        status.late = 0;
        assert_eq!(status.alert(None), ("今天 2".into(), super::TODAY));
        status.today = 0;
        assert_eq!(status.alert(None).0, "暂无状态");
        status.count = 0;
        assert_eq!(status.alert(None).0, "已完成");
        status.total = 0;
        assert_eq!(status.alert(None).0, "暂无任务");
    }

    #[test]
    fn outline_stays_on_its_edge() {
        assert_eq!(outline(388., 312., 0, 0., 152.), [118., 0., 152., 50.]);
        assert_eq!(outline(388., 312., 1, 0., 152.), [338., 104., 50., 104.]);
        for side in [-1, 0, 1] {
            for (w, h) in [(388., 312.), (368., 232.), (264., 212.), (132., 106.)] {
                let mut last = [0., 0.];
                for frame in 0..=100 {
                    let [x, y, width, height] = outline(w, h, side, frame as f32 / 100., 238.);
                    assert!(width >= last[0] && height >= last[1]);
                    assert!(
                        x >= 0. && y >= 0. && x + width <= w + 0.001 && y + height <= h + 0.001
                    );
                    match side {
                        -1 => assert_eq!(x, 0.),
                        1 => assert!((x + width - w).abs() < 0.001),
                        _ => assert_eq!(y, 0.),
                    }
                    last = [width, height];
                }
                assert_eq!(last, [super::island_width(w, side), h]);
            }
        }
    }

    #[test]
    fn short_side_hosts_fit_whole_tasks_and_choices() {
        for high in 212..=320 {
            let cap = high as f32 - 2. * super::side_padding(high as f32);
            for space_switch in [false, true] {
                let body = panel_height(9, space_switch, -1, cap);
                let usable = body - super::HEADER_H - super::BOTTOM;
                assert!(usable >= 3. * super::ROW_H);
                assert_eq!(usable % super::ROW_H, 0.);
            }
        }
    }

    #[test]
    fn side_docks_are_vertical_mirrored_and_centered() {
        for count in [0, 1, 2, 3, 4, 5, 1000] {
            let h = panel_height(count, false, 1, 272.) + 2. * super::SIDE_INSET;
            assert!(h > super::SIDE_WIDTH && h <= super::HEIGHT);
            for i in 0..=100 {
                let phase = i as f32 / 100.;
                let [x, y, w, high] = outline(412., h, -1, phase, 152.);
                let [rx, ry, rw, rh] = outline(412., h, 1, phase, 152.);
                assert_eq!([x, y, w, high], [0., ry, rw, rh]);
                assert!((rx + w - 412.).abs() < 0.001);
                assert!((2. * y + high - h).abs() < 0.001);
                let path = contour(w, high, Some(-1), phase);
                assert!(path[24].0 < path[25].0 && path[49].1 < path[50].1);
            }
            assert_eq!(outline(412., h, 1, 1., 152.), [204., 0., 208., h]);
        }
        assert_eq!(outline(186., 194., -1, 1., 152.)[2], 186.);
        assert_eq!(panel_height(8, true, -1, 272.), 258.);
        assert_eq!(panel_height(8, false, 1, 180.), 180.);
    }

    #[test]
    fn contact_edge_has_concave_shoulders_and_mirrored_sides() {
        for i in 0..=100 {
            let phase = i as f32 / 100.;
            let [_, _, width, height] = outline(388., 312., 1, phase, 152.);
            let left = contour(width, height, Some(-1), phase);
            let right = contour(width, height, Some(1), phase);
            assert_eq!(left[0], (0., 0.));
            assert_eq!(left.last(), Some(&(0., height)));
            let shoulder = left[24].1;
            assert!(left[12].1 > left[12].0 && left[12].1 < shoulder);
            for ((x, y), (rx, ry)) in left.into_iter().zip(right) {
                assert!((x + rx - width).abs() < 0.001 && (y - ry).abs() < 0.001);
                assert!(x >= 0. && x <= width + 0.001 && y >= 0. && y <= height + 0.001);
            }
        }
        let top = contour(388., 312., Some(0), 1.);
        assert_eq!(top[0], (0., 0.));
        assert_eq!(top[24], (26., 29.));
        assert_eq!(top[49], (61., 312.));
        let free = contour(388., 312., None, 1.);
        assert!(free[0].0 > 0. && free[24].0 == 0.);
    }

    #[test]
    fn reversing_motion_preserves_position_and_velocity() {
        for (from, goal, rate) in [(0., 1., 22.), (1., 0., 28.), (128., 312., 26.)] {
            let mut motion = Spring::new(from, goal, rate);
            let at = motion.at + Duration::from_millis(84);
            let (phase, velocity) = motion.sample(at);
            assert!(phase != from && phase != goal && velocity != 0.);
            motion.target(from, 26., at);
            let (next, speed) = motion.sample(at);
            assert!((phase - next).abs() < 0.0001 && (velocity - speed).abs() < 0.0001);
            assert_eq!(motion.sample(at + Duration::from_millis(510)), (from, 0.));
        }
    }

    #[test]
    fn dark_island_lifts_muted_marks_and_keeps_bright_colors() {
        assert_eq!(super::on_black(0), 0x878787);
        assert_eq!(super::on_black(0xffffff), 0xffffff);
        assert_eq!(super::on_black(super::TODAY), super::TODAY);
        for color in [0x220000, 0x002200, 0x000022, 0x435ce0] {
            let [_, r, g, b] = super::on_black(color).to_be_bytes();
            assert!((r as u32 * 3 + g as u32 * 6 + b as u32) >= 1340);
        }
    }

    #[test]
    fn top_tasks_and_picker_stay_horizontal() {
        for limit in [212., 260., 312., 600.] {
            assert_eq!(panel_height(0, false, 0, limit), 96.);
            assert_eq!(panel_height(1, false, 0, limit), 98.);
            assert_eq!(panel_height(2, false, 0, limit), 138.);
            assert_eq!(panel_height(3, false, 0, limit), 178.);
            assert_eq!(panel_height(10_000, false, 0, limit), 178.);
            assert_eq!(panel_height(1, true, 0, limit), 132.);
            assert_eq!(panel_height(2, true, 0, limit), 172.);
            assert_eq!(panel_height(3, true, 0, limit), 178.);
        }
        assert_eq!(panel_height(3, true, 0, 160.), 160.);
    }

    #[test]
    fn shoulders_flex_while_both_axes_continue_to_move() {
        let mut previous = [0., 0.];
        for step in 0..=100 {
            let p = step as f32 / 100.;
            let [_, _, w, h] = outline(412., 128., 0, p, 238.);
            let top = contour(w, h, Some(0), p);
            assert!(w > previous[0] && h > previous[1]);
            assert!(top[24].1 < top[25].1);
            if step == 65 {
                assert!(top[24].0 > 29. && top[24].1 > 29.);
            }
            previous = [w, h];
        }
    }
}
