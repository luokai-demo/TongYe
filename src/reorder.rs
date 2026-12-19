//! Virtual lists keep their original rows until a valid drop. Only the mapping
//! of visible positions changes during a drag.
use super::*;
use std::{rc::Rc, sync::Weak};
use ui::{Drag, Ink, icon, label, row};

#[derive(Clone, PartialEq, Debug)]
pub struct Slot {
    pub column: Id,
    pub at: usize,
}

#[derive(Clone, Copy, Default)]
pub struct Layout {
    removed: Option<usize>,
    gap: Option<usize>,
    previous: Option<usize>,
    remaining: f32,
    pub gap_height: f32,
}

impl Layout {
    pub fn has_gap(self) -> bool {
        self.gap.is_some()
    }
    pub fn len(self, n: usize) -> usize {
        n - usize::from(self.removed.is_some()) + usize::from(self.gap.is_some())
    }
    // Prefix sums are immutable. Subtract the lifted card once and include
    // the preview only after its slot, so variable-height rows never drift.
    pub fn top(self, ends: &[u32], i: usize) -> f32 {
        let prefix = |i: usize| if i == 0 { 0. } else { ends[i - 1] as f32 };
        let after_gap = self.gap.is_some_and(|g| g < i);
        let k = i - usize::from(after_gap);
        let y = match self.removed {
            Some(r) if r < k => prefix(k + 1) - (prefix(r + 1) - prefix(r)),
            _ => prefix(k),
        };
        y + if after_gap { self.gap_height } else { 0. }
    }
    pub fn lower_bound(self, ends: &[u32], y: f32, midpoint: bool) -> usize {
        let (mut lo, mut hi) = (0, self.len(ends.len()));
        while lo < hi {
            let i = (lo + hi) / 2;
            let bottom = self.top(ends, i + 1);
            let limit = if midpoint {
                (bottom + self.top(ends, i)) * 0.5
            } else {
                bottom
            };
            if y >= limit {
                lo = i + 1;
            } else {
                hi = i;
            }
        }
        lo
    }
    // Map the rendered slot to the original, unmodified task sequence.
    pub fn row(self, i: usize) -> Option<(usize, f32)> {
        if self.gap == Some(i) {
            return None;
        }
        let k = i - usize::from(self.gap.is_some_and(|g| g < i));
        let original = k + usize::from(self.removed.is_some_and(|r| r <= k));
        let old = k + usize::from(self.previous.is_some_and(|r| r <= k));
        Some((original, (old as f32 - i as f32) * self.remaining))
    }
}

fn insertion(y: f32, n: usize, removed: Option<usize>) -> usize {
    let i = (y.round() as usize).min(n);
    i - usize::from(removed.is_some_and(|r| r < i))
}

#[derive(Clone)]
pub struct Target {
    pub column: Id,
    pub rows: Rc<Vec<usize>>,
    pub height: f32,
    pub header: f32,
    pub scroll: ScrollHandle,
    pub bottoms: Option<Rc<Vec<u32>>>,
}

struct Flight {
    drag: Drag,
    snapshot: Weak<Board>,
    source: Option<Slot>,
    target: Target,
    bounds: Bounds<Pixels>,
    previous: Option<Slot>,
    slot: Slot,
    changed: Instant,
    frame: Instant,
    released: bool,
}

impl Flight {
    fn removed(&self) -> Option<usize> {
        self.source
            .as_ref()
            .filter(|s| s.column == self.target.column)
            .map(|s| s.at)
    }
    fn placement(&self) -> Layout {
        Layout {
            removed: self.removed(),
            gap: (self.slot.column == self.target.column && self.slot.at != usize::MAX)
                .then_some(self.slot.at),
            gap_height: if self.target.bottoms.is_some() {
                self.drag.height.max(52.)
            } else {
                self.target.height
            },
            ..Default::default()
        }
    }
    fn track(&mut self, cursor: Point<Pixels>) {
        let offset = self.target.scroll.offset().y;
        let y = f32::from(cursor.y - self.bounds.top() - offset) - self.target.header;
        let view = self.placement();
        // Hold the current gap until the pointer passes a neighbour's midpoint.
        let at = if let Some(ends) = &self.target.bottoms {
            let i = view.lower_bound(ends, y, true);
            i - usize::from(view.gap.is_some_and(|g| g < i))
        } else {
            insertion(
                y / self.target.height,
                view.len(self.target.rows.len()),
                view.gap,
            )
        };
        if self.slot.column != self.target.column || self.slot.at != at {
            self.previous = Some(self.slot.clone());
            self.slot = Slot {
                column: self.target.column.clone(),
                at,
            };
            self.changed = Instant::now();
        }
    }
    fn command(&self, board: &Arc<Board>) -> Option<Command> {
        if self.snapshot.as_ptr() != Arc::as_ptr(board) || self.source.as_ref() == Some(&self.slot)
        {
            return None;
        }
        let next = self.slot.at + usize::from(self.removed().is_some_and(|r| r <= self.slot.at));
        let before = self
            .target
            .rows
            .get(next)
            .map(|i| board.tasks[*i].id.clone())
            .unwrap_or_default();
        if self.slot.column.is_empty() {
            return None;
        }
        Some(Command::Move(
            self.drag.key.clone(),
            self.slot.column.clone(),
            Some(before),
        ))
    }
    fn auto_scroll(&mut self, w: &mut Window) {
        let pos = w.mouse_position();
        let now = Instant::now();
        let dt = (now - self.frame).as_secs_f32().min(0.04);
        self.frame = now;
        if !self.bounds.contains(&pos) {
            return;
        }
        let scroll = self.target.scroll.clone();
        let viewport = scroll.bounds();
        if viewport.size.height <= px(0.) {
            return;
        }
        let edge = (f32::from(viewport.size.height) * 0.23).min(48.);
        let down = f32::from(pos.y - viewport.bottom()) + edge;
        let up = f32::from(viewport.top() - pos.y) + edge;
        let velocity = ((down.max(0.) - up.max(0.)) / edge).clamp(-1., 1.);
        if velocity == 0. {
            return;
        }
        let mut offset = scroll.offset();
        let speed = (self.target.height * 10.).min(640.);
        let y = (offset.y - px(velocity * dt * speed)).clamp(-scroll.max_offset().y, px(0.));
        if y != offset.y {
            offset.y = y;
            scroll.set_offset(offset);
            self.track(pos);
            w.request_animation_frame();
        }
    }
}

#[derive(Default)]
pub struct Reorder {
    flight: Option<Flight>,
    landed: Option<Landing>,
}

impl Reorder {
    pub fn hover(
        &mut self,
        board: &Arc<Board>,
        target: &Target,
        e: &DragMoveEvent<Drag>,
        d: &Drag,
        source: impl FnOnce() -> Option<Slot>,
    ) {
        if d.lane || d.space != board.settings.space {
            return;
        }
        if !e.bounds.contains(&e.event.position) {
            if self.flight.as_ref().is_some_and(|f| {
                !f.released
                    && f.target.column == target.column
                    && !f.bounds.contains(&e.event.position)
            }) {
                self.flight = None;
            }
            return;
        }
        if self.flight.as_ref().is_none_or(|f| {
            f.drag.key != d.key || f.released || f.snapshot.as_ptr() != Arc::as_ptr(board)
        }) {
            let origin = source();
            let slot = origin.clone().unwrap_or_else(|| Slot {
                column: target.column.clone(),
                at: usize::MAX,
            });
            let now = Instant::now();
            self.flight = Some(Flight {
                drag: d.clone(),
                snapshot: Arc::downgrade(board),
                source: origin.clone(),
                target: target.clone(),
                bounds: e.bounds,
                previous: origin,
                slot,
                changed: now,
                frame: now,
                released: false,
            });
            self.landed = None;
        }
        if let Some(f) = self.flight.as_mut() {
            if f.target.column != target.column {
                f.target = target.clone();
            }
            f.bounds = e.bounds;
            f.track(e.event.position);
        }
    }
    // When the board pages under a stationary pointer the outer lane keeps
    // its screen bounds, but now represents a different column and scroll offset.
    pub fn retarget(&mut self, target: Target, w: &Window) {
        if let Some(f) = self.flight.as_mut()
            && !f.released
            && f.bounds.contains(&w.mouse_position())
        {
            f.target = target;
            f.track(w.mouse_position());
        }
    }
    pub fn drop_task(
        &mut self,
        board: &Arc<Board>,
        d: &Drag,
        column: &str,
        w: &Window,
    ) -> Option<Command> {
        let f = self.flight.as_mut()?;
        if f.released
            || f.drag.key != d.key
            || d.space != board.settings.space
            || f.target.column != column
        {
            return None;
        }
        f.track(w.mouse_position());
        let command = f.command(board);
        if f.snapshot.as_ptr() != Arc::as_ptr(board) {
            return None;
        }
        f.released = true;
        let top = f.target.bottoms.as_ref().map_or_else(
            || f.slot.at as f32 * f.target.height,
            |ends| f.placement().top(ends, f.slot.at),
        );
        let y = f.bounds.top() + px(f.target.header + top) + f.target.scroll.offset().y;
        self.landed = Some(Landing::new(
            d,
            w,
            if f.target.bottoms.is_some() {
                let (width, _, _) = dimensions(d, w);
                let room = f32::from(w.viewport_size().width);
                let (left, right) = board_limits(room, d.compact, width);
                let x = (f32::from(f.bounds.left()) + ui::INSET / 2.).clamp(left, right);
                point(px(x), y)
            } else {
                point(f.bounds.left() + px(5.), y + px(2.))
            },
        ));
        command
    }
    pub fn update(&mut self, board: &Arc<Board>, w: &mut Window, dragging: bool, pending: bool) {
        if let Some(f) = self.flight.as_mut() {
            if f.snapshot.as_ptr() != Arc::as_ptr(board)
                || if f.released { !pending } else { !dragging }
            {
                self.flight = None;
            } else if !f.released {
                f.auto_scroll(w);
                if f.changed.elapsed().as_secs_f32() < 0.16 {
                    w.request_animation_frame()
                }
            }
        }
        if let Some(landing) = self.landed.as_ref() {
            if landing.at.elapsed().as_secs_f32() < 0.34 {
                w.request_animation_frame()
            } else {
                self.landed = None
            }
        }
    }
    pub fn layout(&self, column: &str) -> Layout {
        let Some(f) = &self.flight else {
            return Layout::default();
        };
        let local = |s: &Slot| (s.column == column).then_some(s.at);
        Layout {
            removed: f.source.as_ref().and_then(local),
            gap: local(&f.slot),
            previous: f.previous.as_ref().and_then(local),
            gap_height: f.placement().gap_height,
            remaining: 1. - ui::ease(f.changed.elapsed().as_secs_f32() / 0.16),
        }
    }
    pub fn landing(&self, key: &str) -> f32 {
        self.landed
            .as_ref()
            .filter(|landing| landing.drag.key == key)
            .map_or(0., |landing| {
                1. - ui::ease(landing.at.elapsed().as_secs_f32() / 0.34)
            })
    }
    pub fn overlay(&self, w: &Window) -> Option<Div> {
        self.landed.as_ref()?.overlay(w)
    }
    pub fn abort(&mut self, w: &Window) {
        if let Some(f) = self.flight.take()
            && !f.released
        {
            self.landed = Some(Landing::new(&f.drag, w, f.drag.grab.get().0));
        }
    }
    pub fn clear_flight(&mut self) {
        self.flight = None;
    }
    pub fn cancel(&mut self) {
        self.landed = None;
        self.flight = None;
    }
}

pub fn gap(height: f32, p: Ink, tint: u32) -> Div {
    div().w_full().h(px(height)).p(px(4.)).child(
        row()
            .size_full()
            .rounded(px(13.))
            .px_3()
            .gap_2()
            .bg(rgba((tint << 8) | if p.dark { 0x35 } else { 0x16 }))
            .border_1()
            .border_color(rgba((tint << 8) | 0x52))
            .child(div().h(px(3.)).rounded_full().bg(rgb(tint)).flex_1()),
    )
}

struct Landing {
    drag: Drag,
    from: Point<Pixels>,
    to: Point<Pixels>,
    at: Instant,
}
impl Landing {
    fn new(d: &Drag, w: &Window, to: Point<Pixels>) -> Self {
        let (_, offset) = d.grab.get();
        Self {
            drag: d.clone(),
            from: w.mouse_position() - hotspot(d, offset, w),
            to,
            at: Instant::now(),
        }
    }
    fn overlay(&self, w: &Window) -> Option<Div> {
        let t = self.at.elapsed().as_secs_f32() / 0.17;
        if t >= 1. {
            return None;
        }
        let k = ui::ease(t);
        let pos = self.from + (self.to - self.from) * k;
        Some(
            preview(&self.drag, w)
                .absolute()
                .left(pos.x)
                .top(pos.y)
                .opacity(1. - ui::ease(((t - 0.45) / 0.55).max(0.))),
        )
    }
}

pub struct Lift(Drag);
pub fn lift(d: &Drag, offset: Point<Pixels>, w: &mut Window, cx: &mut App) -> Entity<Lift> {
    platform::dragging(!d.lane);
    d.grab.set((w.mouse_position() - offset, offset));
    cx.new(|_| Lift(d.clone()))
}
fn dimensions(d: &Drag, w: &Window) -> (f32, f32, bool) {
    if w.viewport_size().width < px(540.) {
        (144., 32., true)
    } else if d.lane {
        (176., 38., false)
    } else {
        (d.card_width.min(232.), 48., false)
    }
}
// Keep the lifted card and its release animation inside the same margins
// as the stationary cards, without changing the pointer used for hit tests.
fn board_limits(room: f32, compact: bool, width: f32) -> (f32, f32) {
    let left = ui::sidebar_width(room, compact) + ui::INSET;
    (left, (room - ui::INSET - width).max(left))
}
fn hotspot(d: &Drag, offset: Point<Pixels>, w: &Window) -> Point<Pixels> {
    let (width, height, mini) = dimensions(d, w);
    let cursor = w.mouse_position();
    let size = w.viewport_size();
    let constrain = |pos: f32, extent: f32, room: f32, anchor: f32| {
        let inset = if mini { 4. } else { ui::INSET };
        px(pos - (pos - anchor).clamp(inset, (room - extent - inset).max(inset)))
    };
    let x = f32::from(cursor.x);
    let grab = f32::from(offset.x).clamp(18., width - 20.) - 6.;
    let horizontal = if mini {
        constrain(x, width, size.width.into(), grab)
    } else {
        let (left, right) = board_limits(size.width.into(), d.compact, width);
        px(x - (x - grab).clamp(left, right))
    };
    point(
        horizontal,
        constrain(
            cursor.y.into(),
            height,
            size.height.into(),
            f32::from(offset.y).clamp(8., height - 8.) + 7.,
        ),
    )
}
impl Render for Lift {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let offset = self.0.grab.get().1;
        let shift = offset - hotspot(&self.0, offset, w);
        preview(&self.0, w).relative().left(shift.x).top(shift.y)
    }
}
fn preview(d: &Drag, w: &Window) -> Div {
    let (width, height, mini) = dimensions(d, w);
    let p = Ink::new(mini || d.dark);
    row()
        .w(px(width))
        .h(px(height))
        .px(px(if mini { 10. } else { 14. }))
        .gap_2()
        .rounded(px(if mini { 15. } else { 14. }))
        .shadow(p.shadow(true))
        .bg(rgb(p.elevated()))
        .border_1()
        .border_color(rgba(if p.dark { 0xffffff2b } else { 0x00000012 }))
        .child(icon(
            if d.lane {
                I::Columns3
            } else if d.done {
                I::CircleCheck
            } else {
                I::Circle
            },
            if mini { 14. } else { 18. },
            p.mark(d.color),
        ))
        .child(
            label(d.text.clone(), if mini { 12. } else { 14. }, p.text)
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM),
        )
}

#[cfg(test)]
mod tests {
    use super::{Layout, insertion};

    #[test]
    fn lifted_and_landing_cards_clear_both_edges() {
        for compact in [false, true] {
            for room in [864., 1200., 1440.] {
                for width in [176., 186., 232.] {
                    let (left, right) = super::board_limits(room, compact, width);
                    let gap = left - super::ui::sidebar_width(room, compact);
                    assert!((gap - 16.).abs() < 0.001);
                    assert_eq!(room - right - width, 16.);
                }
            }
        }
    }

    #[test]
    fn gap_keeps_each_other_row_in_order() {
        for n in 0..12 {
            for removed in (0..n).map(Some).chain([None]) {
                let rows = (0..n)
                    .filter(|i| Some(*i) != removed)
                    .map(Some)
                    .collect::<Vec<_>>();
                for gap in (0..=rows.len()).map(Some).chain([None]) {
                    let layout = Layout {
                        removed,
                        gap,
                        ..Default::default()
                    };
                    let mut expected = rows.clone();
                    if let Some(at) = gap {
                        expected.insert(at, None);
                    }
                    let drawn = (0..layout.len(n))
                        .map(|i| layout.row(i).map(|r| r.0))
                        .collect::<Vec<_>>();
                    assert_eq!(drawn, expected);
                }
            }
        }
    }

    #[test]
    fn mixed_heights_share_render_and_drag_coordinates() {
        let ends = [52, 140, 214, 266];
        for src in 0..4 {
            let mut rows = vec![52, 88, 74, 52];
            let h = rows.remove(src);
            for gap in 0..4 {
                let layout = Layout {
                    removed: Some(src),
                    gap: Some(gap),
                    gap_height: h as f32,
                    ..Default::default()
                };
                let mut visible = rows.clone();
                visible.insert(gap, h);
                let mut y = 0.;
                for (i, height) in visible.into_iter().enumerate() {
                    assert_eq!(layout.top(&ends, i), y);
                    assert_eq!(layout.lower_bound(&ends, y, false), i);
                    let center = y + height as f32 * 0.5;
                    assert_eq!(layout.lower_bound(&ends, center - 1., true), i);
                    assert_eq!(layout.lower_bound(&ends, center + 1., true), i + 1);
                    y += height as f32;
                }
                assert_eq!(layout.top(&ends, 4), 266.);
            }
        }
    }
    #[test]
    fn pointer_must_pass_the_adjacent_midpoint() {
        assert_eq!(insertion(-2., 0, None), 0);
        assert_eq!(insertion(0.49, 3, None), 0);
        assert_eq!(insertion(0.51, 3, None), 1);
        for y in [0.51, 1.0, 1.99, 2.49] {
            assert_eq!(insertion(y, 4, Some(1)), 1);
        }
        assert_eq!(insertion(2.51, 4, Some(1)), 2);
        assert_eq!(insertion(99., 4, Some(1)), 3);
    }
}
