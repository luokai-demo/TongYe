#![windows_subsystem = "windows"]
use gpui_kit::{
    assets::IconName as I,
    component::{
        Theme, ThemeMode,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    prelude::FluentBuilder,
    *,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tongye_rust::{
    launch,
    store::{self, Board, Column, Command, Id, Item, Store},
};
mod attachments;
mod island;
mod menus;
mod panel;
mod shortcut;
mod ui;

// Use a transparent component root so the GPU can blend the window silhouette.
fn open_surface<V: Render>(
    opts: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<V>)>> {
    let popup = opts.kind == WindowKind::PopUp;
    let window = cx.open_window(opts, move |w, cx| {
        platform::prepare_frame(w, popup);
        let view = build(w, cx);
        cx.new(|cx| gpui_kit::base::Root::new(view, w, cx).bg(rgba(0)))
    });
    cx.spawn(async move |cx| {
        let handle = window.await?;
        let view = handle
            .read_with(cx, |root, _| root.view().clone().downcast::<V>())?
            .map_err(|_| anyhow::anyhow!("无法获取窗口内容"))?;
        Ok((handle.into(), view))
    })
}

fn feedback_duration(msg: &str, success: bool) -> Duration {
    let base = if success { 2000 } else { 3200 };
    Duration::from_millis((msg.chars().count() as u64 * 110).clamp(base, 8200))
}
type Cx<'a> = Context<'a, Desk>;
type Field = Entity<InputState>;

// Only the field that failed validation may dismiss its own message.
fn clear_on_edit<T: EventEmitter<InputEvent> + 'static>(
    input: &Entity<T>,
    message: &str,
    cx: &mut Cx,
) -> Subscription {
    let message = message.to_owned();
    cx.subscribe(input, move |s, _, e: &InputEvent, cx| {
        if matches!(e, InputEvent::Change) {
            if s.error == message {
                s.error.clear();
                cx.notify();
            }
            s.validation_watch = None;
        }
    })
}
// Reading Desk from the island changes GPUI's current window for this entity.
// Use the originating HWND for callbacks that open, focus or close windows.
fn in_desk(
    this: &WeakEntity<Desk>,
    cx: &mut AsyncWindowContext,
    run: impl FnOnce(&mut Desk, &mut Window, &mut Cx),
) -> anyhow::Result<()> {
    cx.update(|w, cx| this.update(cx, |s, cx| run(s, w, cx)))?
}
fn field(value: &str, hint: &'static str, w: &mut Window, cx: &mut Cx) -> Field {
    cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder(hint)
            .default_value(value.to_owned())
    })
}
fn read(f: &Field, cx: &App) -> String {
    f.read(cx).value().trim().to_owned()
}
mod backend;
mod collaboration;
mod desktop;
mod platform;
mod quick;
mod reorder;
mod task_view;
mod tray;
mod utility;
use backend::*;
use serde_json::{Value as V, json};
use tongye_rust::ipc;
use utility::{Op, Utility, action};
type Reply = Result<(Arc<Board>, String), String>;
#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Board,
    Files,
    History,
    Trash,
    Settings,
    Logs,
}
#[derive(Clone)]
enum Action {
    Kit(Op),
    CopyText(String),
    TeamConfirm(String, V, String),
    Nav(Page),
    New(Id),
    Edit(Id),
    Lane(Id),
    SetCol(Id),
    Mark(usize),
    SetColor(u32),
    DefaultDone,
    Cancel,
    Discard,
    Save,
    Run(Command),
    Confirm(String, Command),
    Mode,
    OnlyFiles,
    FilterBy(Option<Id>),
    Theme,
    ToggleMenu,
    ShowColumn(Id),
    ClearFilters,
    Check,
    RemoveCheck(usize),
    Tick(usize),
    Comment,
    Attach,
    RemoveFile(usize),
    Backup,
    Profile,
    ShowData,
    ClearError,
    Retry,
    Import(Id),
    List(bool),
    CopyFile(store::FileRef),
    Look(attachments::View),
    PasteFiles,
    PasteTo(Id),
    Island,
    Notes,
    CloseMode(bool),
    Desktop(String, V),
    RemoveComment(usize),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskPage {
    Notes,
    Properties,
    Files,
    Checklist,
    Comments,
}
struct Edit {
    page: TaskPage,
    original: Item,
    task: Item,
    title: Field,
    notes: Entity<TextareaState>,
    tags: Field,
    due: Field,
    calendar: Entity<gpui_kit::component::calendar::CalendarState>,
    calendar_open: bool,
    owner: Field,
    checklist: Field,
    comment: Field,
    paths: Vec<PathBuf>,
}
enum Panel {
    Utility(Utility),
    TeamConfirm(String, V, String),
    CloseMode,
    Discard(bool),
    Task(Box<Edit>),
    Lane(Column, Field),
    Confirm(String, Command),
    Import(Id, Entity<TextareaState>),
}
// Only one transaction is outstanding. Gestures that arrive during its disk
// sync share the next transaction without adding a timer to the first click.
struct Gestures {
    confirmed: Arc<Board>,
    waiting: Vec<Command>,
}

struct Desk {
    data: Arc<Board>,
    send: async_channel::Sender<Request>,
    root: PathBuf,
    start: Instant,
    splash: Option<launch::Splash>,
    ready: bool,
    error: String,
    pending: bool,
    gestures: Option<Gestures>,
    hidden_since: Option<Instant>,
    loading_avatar: bool,
    close_after_save: bool,
    page: Page,
    search: Field,
    profile: Field,
    focus: FocusHandle,
    panel_focus: FocusHandle,
    panel: Option<Panel>,
    look: Option<attachments::Look>,
    board_view: ui::BoardView,
    task_view: task_view::TaskView,
    highlights: std::collections::HashMap<String, ui::Highlight>,
    only_files: bool,
    marker_filter: Option<Id>,
    compact: bool,
    rail_from: Option<(f32, Instant)>,
    list: bool,
    list_motion: Option<(f32, Instant)>,
    hide_done: bool,
    panel_at: Instant,
    progress: Option<(f32, Instant)>,
    pulse: Option<(Id, Instant)>,
    switch_at: Option<Instant>,
    notice: Option<(String, Instant, bool, Duration)>,
    subscription: Option<Subscription>,
    validation_watch: Option<Subscription>,
    previous: Option<Panel>,
    island: Option<AnyWindowHandle>,
    island_opening: bool,
    island_col: Option<Id>,
    open_after_switch: Option<(Id, Id)>,
    personal: Option<Arc<Board>>,
    team_cache: Option<Arc<Board>>,
    island_team: bool,
    tray_menu: Option<AnyWindowHandle>,
    quick: Option<AnyWindowHandle>,
    quick_drafts: [String; 2],
    team: V,
    team_view: bool,
    team_code: Field,
    invitation: String,
    personal_root: PathBuf,
    tray: bool,
    exit_after_write: bool,
    shortcut: shortcut::Recorder,
    drafts: std::collections::HashMap<String, String>,
    secondary: Option<async_channel::Sender<Reply>>,
    detail: Option<(AnyWindowHandle, WeakEntity<Desk>)>,
    draft_epoch: u64,
    draft_subs: Vec<Subscription>,
}
impl Desk {
    fn new(backend: Backend, root: PathBuf, w: &mut Window, cx: &mut Cx) -> Self {
        Self::build(backend, root, None, w, cx)
    }
    fn build(
        backend: Backend,
        root: PathBuf,
        secondary: Option<async_channel::Sender<Reply>>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let tray = secondary.is_none() && platform::attach(w, backend.notify.clone());
        if secondary.is_none() {
            platform::register_drag_window(w, false);
        }
        let background = std::env::args().any(|s| s == "--background");
        if background && !tray {
            platform::show(w, true);
        }
        let events = backend.notices;
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if in_desk(&this, cx, |s, w, cx| s.notice_event(event, w, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let search = field("", "搜索", w, cx);
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |s, cx| s.can_close(w, cx)).unwrap_or(true)
        });
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(reply) = backend.recv.recv().await {
                if in_desk(&this, cx, |s, w, cx| {
                    s.pending = false;
                    let close = std::mem::take(&mut s.close_after_save);
                    if let Some(id) = s.shortcut.finish(w, reply.is_ok()) {
                        s.feedback(
                            if id == 0 {
                                "已停用灵动岛快捷键"
                            } else {
                                "已应用灵动岛快捷键"
                            }
                            .into(),
                            true,
                            cx,
                        );
                    }
                    match reply {
                        Ok((data, msg)) => {
                            let first = !s.ready;
                            let theme_change = first || s.data.settings.dark != data.settings.dark;
                            if first || s.data.settings.name != data.settings.name {
                                s.profile = field(&data.settings.name, "输入昵称", w, cx);
                            }
                            if !first {
                                let before = s.data.completion();
                                if before != data.completion() {
                                    s.progress = Some((s.ratio(before), Instant::now()));
                                }
                            }
                            let new_column = !first
                                && close
                                && matches!(s.panel, Some(Panel::Lane(..)))
                                && data.settings.columns.len() > s.data.settings.columns.len();
                            s.cache_space(&data);
                            s.data = data;
                            if new_column {
                                s.reveal(s.data.settings.columns.len() - 1, w, cx);
                            }
                            if theme_change {
                                s.ink().apply(w, cx);
                            }
                            s.ready = true;
                            if first {
                                s.initialize_desktop(w, cx);
                            }
                            s.error.clear();
                            if let Some(splash) = &mut s.splash {
                                splash.ready(s.start.elapsed());
                            }
                            if !first {
                                if std::mem::take(&mut s.exit_after_write) {
                                    w.remove_window();
                                    return;
                                }
                                if close {
                                    s.clear_draft();
                                    if s.secondary.is_some() {
                                        w.remove_window();
                                        return;
                                    }
                                    s.panel = None;
                                    s.previous = None;
                                    s.subscription = None;
                                    s.focus.focus(w, cx);
                                }
                                if !msg.is_empty() {
                                    s.feedback(msg, true, cx);
                                }
                            }
                        }
                        Err(reason) => {
                            s.exit_after_write = false;
                            s.notice = None;
                            s.error = reason;
                        }
                    }
                    cx.notify();
                })
                .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            secondary,
            detail: None,
            data: Arc::new(Board::default()),
            send: backend.send,
            personal: None,
            team_cache: None,
            island_team: false,
            tray_menu: None,
            quick: None,
            quick_drafts: Default::default(),
            personal_root: root.clone(),
            team: json!({}),
            team_view: false,
            team_code: field("", "输入一次性邀请码", w, cx),
            invitation: String::new(),
            root,
            start: Instant::now(),
            splash: (!background).then(launch::Splash::default),
            ready: false,
            error: String::new(),
            pending: false,
            gestures: None,
            hidden_since: None,
            loading_avatar: false,
            close_after_save: false,
            page: Page::Board,
            search,
            profile: field("", "昵称", w, cx),
            focus,
            panel_focus: cx.focus_handle().tab_index(0).tab_stop(false),
            panel: None,
            look: None,
            board_view: ui::BoardView::default(),
            task_view: task_view::TaskView::default(),
            highlights: Default::default(),
            only_files: false,
            marker_filter: None,
            compact: false,
            rail_from: None,
            list: false,
            list_motion: None,
            hide_done: false,
            panel_at: Instant::now(),
            progress: None,
            pulse: None,
            switch_at: None,
            notice: None,
            subscription: None,
            validation_watch: None,
            previous: None,
            island: None,
            island_opening: false,
            island_col: None,
            open_after_switch: None,
            tray,
            exit_after_write: false,
            shortcut: shortcut::Recorder::new(w, cx),
            drafts: Default::default(),
            draft_epoch: 0,
            draft_subs: vec![],
        }
    }
    fn toast(&mut self, msg: String, cx: &mut Cx) {
        self.feedback(msg, false, cx);
    }
    fn feedback(&mut self, msg: String, success: bool, cx: &mut Cx) {
        let time = Instant::now();
        // Give longer messages reading time without slowing down short acknowledgements.
        let duration = feedback_duration(&msg, success);
        self.notice = Some((msg, time, success, duration));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            let active = this
                .update(cx, |s, cx| {
                    let live = s.notice.as_ref().is_some_and(|x| x.1 == time);
                    if live {
                        cx.notify();
                    }
                    live
                })
                .unwrap_or(false);
            if !active {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.notice.as_ref().is_some_and(|x| x.1 == time) {
                    s.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn can_gesture(&self) -> bool {
        !self.pending || self.gestures.is_some()
    }
    fn preview(&mut self, data: Arc<Board>) {
        let before = self.data.completion();
        if before != data.completion() {
            self.progress = Some((self.ratio(before), Instant::now()));
        }
        self.data = data;
    }
    fn gesture(&mut self, cmd: Command) {
        if !self.can_gesture()
            || self.gestures.as_ref().is_some_and(|g| {
                g.waiting.len() >= 64 || g.confirmed.settings.space != self.data.settings.space
            })
        {
            self.error = "操作仍在保存，请稍后重试".into();
            return;
        }
        let next = match self.data.preview_gestures([&cmd]) {
            Ok(b) => Arc::new(b),
            Err(e) => {
                self.error = e.to_string();
                return;
            }
        };
        if let Some(g) = &mut self.gestures {
            g.waiting.push(cmd);
        } else {
            if self
                .send
                .try_send(Request::Gestures(
                    self.data.settings.space.clone(),
                    vec![cmd],
                ))
                .is_err()
            {
                self.error = "存储服务不可用".into();
                return;
            }
            self.gestures = Some(Gestures {
                confirmed: self.data.clone(),
                waiting: Vec::new(),
            });
            self.pending = true;
        }
        self.preview(next);
    }
    fn finish_gestures(&mut self, reply: Reply, cx: &mut Cx) {
        let Some(mut batch) = self.gestures.take() else {
            return;
        };
        self.pending = false;
        match reply {
            Ok((data, msg)) => {
                self.cache_space(&data);
                batch.confirmed = data;
                if batch.waiting.is_empty() && !msg.is_empty() {
                    self.feedback(msg, true, cx);
                }
            }
            Err(e) => {
                self.error = format!("操作未保存，已撤回本批更改。{e}");
                self.notice = None;
            }
        }
        let same = batch.confirmed.settings.space == self.data.settings.space;
        if !batch.waiting.is_empty() {
            match batch.confirmed.preview_gestures(&batch.waiting) {
                Ok(preview) => {
                    let req = Request::Gestures(
                        batch.confirmed.settings.space.clone(),
                        std::mem::take(&mut batch.waiting),
                    );
                    if self.send.try_send(req).is_ok() {
                        self.gestures = Some(batch);
                        self.pending = true;
                        if same {
                            self.preview(Arc::new(preview));
                        }
                        return;
                    }
                    self.error = "后续操作未保存，存储服务不可用".into();
                }
                Err(e) => self.error = format!("任务已变化，后续操作未保存。{e}"),
            }
        }
        if same {
            self.preview(batch.confirmed);
        }
    }
    fn run(&mut self, cmd: Command) {
        if cmd.is_gesture() && self.panel.is_none() && self.secondary.is_none() {
            self.gesture(cmd);
            return;
        }
        if self.pending {
            return;
        }
        match self.send.try_send(Request::Write(
            self.data.settings.space.clone(),
            cmd,
            self.secondary.clone(),
        )) {
            Ok(_) => self.pending = true,
            Err(_) => self.error = "存储服务不可用".into(),
        }
    }
    fn bind_enter(&mut self, input: &Field, w: &mut Window, cx: &mut Cx) {
        self.subscription = Some(cx.subscribe_in(input, w, |s, _, e: &InputEvent, w, cx| {
            if matches!(s.panel, Some(Panel::Lane(..))) {
                cx.notify();
            }
            if matches!(e, InputEvent::PressEnter { .. })
                && matches!(s.panel, Some(Panel::Task(_) | Panel::Lane(..)))
            {
                s.act(Action::Save, w, cx)
            }
        }));
        input.update(cx, |s, cx| s.focus(w, cx));
    }
    fn task(&mut self, task: Item, w: &mut Window, cx: &mut Cx) {
        let title = field(&task.title, "任务标题", w, cx);
        self.bind_enter(&title, w, cx);
        let e = Edit {
            page: TaskPage::Notes,
            original: task.clone(),
            title,
            notes: cx.new(|cx| {
                TextareaState::new(w, cx)
                    .rows(4)
                    .placeholder("写下任务详情、链接或想法…")
                    .default_value(task.notes.clone())
            }),
            tags: field(&task.tags.join("，"), "多个标签用逗号分隔", w, cx),
            due: field(&task.due, "年-月-日", w, cx),
            calendar: cx.new(|cx| gpui_kit::component::calendar::CalendarState::new(w, cx)),
            calendar_open: false,
            owner: field(&task.owner, "负责人", w, cx),
            checklist: field("", "添加检查项", w, cx),
            comment: field("", "写下讨论内容", w, cx),
            paths: vec![],
            task,
        };
        self.begin_edit(e, w, cx);
        self.panel_at = Instant::now();
    }
    fn dirty(&self, cx: &App) -> bool {
        match self.panel.as_ref() {
            Some(Panel::Task(e)) => {
                let t = &e.original;
                e.task != *t
                    || !e.paths.is_empty()
                    || read(&e.title, cx) != t.title
                    || e.notes.read(cx).value().as_ref() != t.notes.as_str()
                    || read(&e.tags, cx) != t.tags.join("，")
                    || read(&e.due, cx) != t.due
                    || read(&e.owner, cx) != t.owner
                    || !read(&e.checklist, cx).is_empty()
                    || !read(&e.comment, cx).is_empty()
            }
            Some(Panel::Lane(c, f)) => {
                read(f, cx) != c.name || self.data.column(&c.id).is_ok_and(|original| original != c)
            }
            Some(Panel::Import(_, f)) => !f.read(cx).value().trim().is_empty(),
            _ => false,
        }
    }
    fn ask_discard(&mut self, quit: bool, w: &mut Window, cx: &mut Cx) {
        self.panel_focus.focus(w, cx);
        self.previous = self.panel.take();
        self.validation_watch = None;
        self.error.clear();
        self.panel = Some(Panel::Discard(quit));
        self.panel_at = Instant::now();
        cx.notify();
    }
    fn can_close(&mut self, w: &mut Window, cx: &mut Cx) -> bool {
        if self.tray && self.ready {
            match self.data.settings.prefs["closeToTray"].as_bool() {
                Some(true) => {
                    self.flush_draft(cx);
                    platform::show(w, false);
                    return false;
                }
                None if self.panel.is_none() => {
                    self.panel_focus.focus(w, cx);
                    self.panel = Some(Panel::CloseMode);
                    self.panel_at = Instant::now();
                    cx.notify();
                    return false;
                }
                _ => {}
            }
        }
        self.can_exit(w, cx)
    }
    fn can_exit(&mut self, w: &mut Window, cx: &mut Cx) -> bool {
        if let Some((h, ref child)) = self.detail
            && let Some(child) = child.upgrade()
        {
            let editor = child.read(cx);
            if editor.pending || editor.dirty(cx) || editor.previous.is_some() {
                let _ = h.update(cx, |_, win, _| win.activate_window());
                self.toast("请先处理灵动岛中的编辑".into(), cx);
                return false;
            }
        }
        if self.pending && self.ready {
            self.toast("正在保存，请稍候".into(), cx);
            return false;
        }
        if self.previous.is_some() {
            if matches!(self.panel, Some(Panel::Discard(_))) {
                self.panel = Some(Panel::Discard(true));
                cx.notify();
            } else {
                self.panel = self.previous.take();
                cx.notify();
            }
            return false;
        }
        if self.dirty(cx) {
            self.ask_discard(true, w, cx);
            return false;
        }
        true
    }
    fn act(&mut self, a: Action, w: &mut Window, cx: &mut Cx) {
        if self.pending
            && !(self.gestures.is_some()
                && self.panel.is_none()
                && matches!(&a,Action::Run(cmd) if cmd.is_gesture()))
        {
            return;
        }
        use crate::Action::*;
        if self.panel.is_some() && matches!(&a, Kit(Op::Team) | Theme) {
            return;
        }
        self.validation_watch = None;
        self.error.clear();
        if matches!(
            a,
            Cancel | ClearError | Save | Confirm(..) | TeamConfirm(..)
        ) {
            self.notice = None;
        }
        if matches!(a, Run(_) | Import(_)) && self.dirty(cx) {
            self.toast("请先保存当前修改".into(), cx);
            return;
        }
        match a {
            TeamConfirm(name, a, title) => {
                self.previous = self.panel.take();
                self.panel_focus.focus(w, cx);
                self.panel = Some(Panel::TeamConfirm(name, a, title));
                self.panel_at = Instant::now();
            }
            CopyText(s) => {
                cx.write_to_clipboard(ClipboardItem::new_string(s));
                self.feedback("已复制".into(), true, cx);
            }
            Kit(op) => {
                if let Err(e) = self.kit(op, w, cx) {
                    self.error = format!("{e:#}");
                }
            }
            Desktop(name, args) => {
                if let Err(e) = self.desktop(&name, &args, w, cx) {
                    self.error = format!("{e:#}");
                }
            }
            CloseMode(to_tray) => {
                self.set_close_mode(to_tray, w, cx);
            }

            New(key) => {
                if let Ok(col) = self.data.column(&key) {
                    self.task(Item::new(col, ""), w, cx)
                }
            }
            Edit(k) => {
                if let Ok(t) = self.data.item(&k) {
                    self.task(t.clone(), w, cx)
                }
            }
            Nav(page) => {
                self.shortcut.draft = None;
                self.look = None;
                if self.page != page {
                    let now = Instant::now();
                    self.rail_from = match self.page {
                        Page::Board => Some(0.),
                        Page::Files => Some(1.),
                        Page::History => Some(2.),
                        Page::Trash => Some(3.),
                        Page::Logs | Page::Settings => None,
                    }
                    .map(|y| {
                        (
                            ui::indicator_at(y, self.rail_from, now, ui::RAIL_SECONDS),
                            now,
                        )
                    });
                    self.switch_at = Some(now);
                }
                self.page = page;
                self.panel = None;
                self.only_files = false;
                self.search.update(cx, |s, cx| s.set_value("", w, cx));
                self.focus.focus(w, cx);
            }
            Mode => {
                self.switch_at = Some(Instant::now());
                self.hide_done = !self.hide_done
            }
            List(yes) => {
                if self.list != yes {
                    let now = Instant::now();
                    let from = ui::indicator_at(
                        if self.list { 1. } else { 0. },
                        self.list_motion,
                        now,
                        ui::VIEW_SECONDS,
                    );
                    self.list_motion = Some((from, now));
                    self.switch_at = Some(now);
                }
                self.list = yes;
            }
            ClearFilters => {
                if self.page == Page::Board {
                    self.hide_done = false;
                    self.only_files = false;
                    self.marker_filter = None;
                }
                self.search.update(cx, |s, cx| s.set_value("", w, cx));
            }
            ToggleMenu => self.compact = !self.compact,
            ShowColumn(id) => {
                if let Some(index) = self.data.settings.columns.iter().position(|c| c.id == id) {
                    self.focus.focus(w, cx);
                    self.reveal(index, w, cx);
                }
            }
            FilterBy(id) => {
                self.switch_at = Some(Instant::now());
                self.marker_filter = id
            }
            OnlyFiles => {
                self.switch_at = Some(Instant::now());
                self.only_files = !self.only_files
            }
            ClearError => {}
            Retry => {
                if self.ready {
                    return;
                }
                if self.send.try_send(Request::Retry).is_ok() {
                    self.pending = true;
                } else {
                    self.error = "资料服务没有响应，请重启同页".into();
                }
            }
            Theme => self.run(Command::Profile(
                self.data.settings.name.clone(),
                !self.data.settings.dark,
            )),
            Profile => self.run(Command::Profile(
                read(&self.profile, cx),
                self.data.settings.dark,
            )),
            ShowData => cx.open_with_system(&self.root),
            Run(command) => {
                if self.can_gesture()
                    && let Command::Toggle(id) = &command
                {
                    self.pulse = Some((id.clone(), Instant::now()));
                }
                self.run(command);
                self.close_after_save = self.pending && self.panel.is_some();
            }
            Lane(key) => {
                let col = self
                    .data
                    .column(&key)
                    .cloned()
                    .unwrap_or_else(|_| Column::new("", 0x5268ee, false));
                let name = field(&col.name, "状态名称", w, cx);
                self.bind_enter(&name, w, cx);
                self.panel = Some(Panel::Lane(col, name));
                self.panel_at = Instant::now()
            }
            Import(col) => {
                let input = cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .rows(10)
                        .placeholder("一行一个任务，支持粘贴表格的第一列")
                });
                input.update(cx, |v, cx| v.focus(w, cx));
                self.panel = Some(Panel::Import(col, input));
                self.panel_at = Instant::now();
            }
            Confirm(msg, cmd) => {
                self.previous = self.panel.take();
                self.panel_focus.focus(w, cx);
                self.panel = Some(Panel::Confirm(msg, cmd));
                self.panel_at = Instant::now();
            }
            Discard => {
                if let Some(Panel::Discard(quit)) = self.panel {
                    self.clear_draft();
                    self.previous = None;
                    self.panel = None;
                    self.subscription = None;
                    if quit || self.secondary.is_some() {
                        w.remove_window();
                        return;
                    }
                    self.focus.focus(w, cx);
                }
            }
            Cancel => {
                if self.dirty(cx) {
                    self.ask_discard(false, w, cx);
                    return;
                }
                if self.previous.is_none() {
                    self.clear_draft();
                }
                self.panel = self.previous.take();
                if self.panel.is_some() {
                    match &self.panel {
                        Some(Panel::Task(e)) => e.title.update(cx, |v, cx| v.focus(w, cx)),
                        Some(Panel::Lane(_, input)) => input.update(cx, |v, cx| v.focus(w, cx)),
                        Some(Panel::Import(_, input)) => input.update(cx, |v, cx| v.focus(w, cx)),
                        _ => self.panel_focus.focus(w, cx),
                    }
                    self.panel_at = Instant::now() - Duration::from_millis(250);
                    cx.notify();
                    return;
                }
                self.subscription = None;
                if self.secondary.is_some() {
                    w.remove_window();
                    return;
                }
                self.focus.focus(w, cx);
            }
            Save => {
                let cmd = match self.panel.as_ref() {
                    Some(Panel::Task(e)) => {
                        let mut t = e.task.clone();
                        t.title = read(&e.title, cx);
                        t.notes = e.notes.read(cx).value().to_string();
                        t.due = read(&e.due, cx);
                        t.owner = read(&e.owner, cx);
                        t.tags = read(&e.tags, cx)
                            .split([',', '，'])
                            .map(|s| s.trim().to_string())
                            .collect();
                        let check = read(&e.checklist, cx);
                        if !check.is_empty() {
                            t.checks.push((check, false));
                        }
                        let comment = read(&e.comment, cx);
                        if !comment.is_empty() {
                            t.comments.push((
                                self.data.settings.name.clone(),
                                store::now(),
                                comment,
                            ));
                        }
                        if let Err(reason) = t.validate() {
                            self.error = if t.title.is_empty() {
                                "请填写任务标题".into()
                            } else {
                                reason.to_string()
                            };
                            let invalid_title = t.title.is_empty() || t.title.chars().count() > 160;
                            if invalid_title || !t.has_valid_due_date() {
                                let field = if invalid_title { &e.title } else { &e.due };
                                self.validation_watch = Some(clear_on_edit(field, &self.error, cx));
                                field.update(cx, |input, cx| input.focus(w, cx));
                                if !invalid_title && let Some(Panel::Task(edit)) = &mut self.panel {
                                    edit.page = TaskPage::Properties;
                                }
                            }
                            cx.notify();
                            return;
                        }
                        Command::Save(Box::new(t), e.paths.clone())
                    }
                    Some(Panel::Lane(c, f)) => {
                        let mut col = c.clone();
                        col.name = read(f, cx);
                        if col.name.is_empty()
                            || col.name.chars().count() > 40
                            || self
                                .data
                                .settings
                                .columns
                                .iter()
                                .any(|other| other.id != col.id && other.name == col.name)
                        {
                            self.error = if col.name.is_empty() {
                                "请填写状态名称"
                            } else if col.name.chars().count() > 40 {
                                "状态名称不能超过 40 个字符"
                            } else {
                                "此名称已被使用，请换一个状态名称"
                            }
                            .into();
                            self.validation_watch = Some(clear_on_edit(f, &self.error, cx));
                            f.update(cx, |input, cx| input.focus(w, cx));
                            cx.notify();
                            return;
                        }
                        Command::Column(col)
                    }
                    Some(Panel::TeamConfirm(name, a, _)) => {
                        let action = Action::Desktop(name.clone(), a.clone());
                        self.panel = None;
                        self.previous = None;
                        self.act(action, w, cx);
                        return;
                    }
                    Some(Panel::Utility(_) | Panel::CloseMode | Panel::Discard(_)) => return,
                    Some(Panel::Confirm(_, cmd)) => cmd.clone(),
                    Some(Panel::Import(k, f)) => {
                        let Ok(col) = self.data.column(k) else { return };
                        let rows: Vec<_> = f
                            .read(cx)
                            .value()
                            .lines()
                            .map(|s| s.split('\t').next().unwrap_or_default().trim())
                            .filter(|s| !s.is_empty())
                            .map(|s| Item::new(col, s))
                            .collect();
                        if rows.is_empty() {
                            self.error = "请粘贴至少一条任务，每行一条".into();
                            self.validation_watch = Some(clear_on_edit(f, &self.error, cx));
                            f.update(cx, |input, cx| input.focus(w, cx));
                            cx.notify();
                            return;
                        }
                        Command::Import(rows)
                    }
                    None => return,
                };
                self.run(cmd);
                self.close_after_save = self.pending;
            }
            Backup | Attach => {
                let backup = matches!(a, Backup);
                let result = cx.prompt_for_paths(PathPromptOptions {
                    files: !backup,
                    directories: backup,
                    multiple: !backup,
                    prompt: Some(
                        if backup {
                            "保存备份到此处"
                        } else {
                            "添加附件"
                        }
                        .into(),
                    ),
                });
                let stamp = self.panel_at;
                cx.spawn(async move |this, cx| {
                    let result = result.await;
                    let _ = this.update(cx, |s, cx| {
                        match result {
                            Ok(Ok(Some(paths))) if !paths.is_empty() && s.panel_at == stamp => {
                                if backup {
                                    s.run(Command::Backup(paths[0].clone()))
                                } else if let Some(Panel::Task(e)) = &mut s.panel {
                                    e.paths.extend(paths);
                                    s.schedule_draft(cx);
                                }
                            }
                            Ok(Err(err)) => s.error = err.to_string(),
                            _ => {}
                        }
                        cx.notify()
                    });
                })
                .detach();
            }
            Look(command) => self.view_file(command, w, cx),
            PasteFiles => {
                self.paste_files(true, w, cx);
            }
            PasteTo(id) => self.paste_to(&id, w, cx),
            CopyFile(f) => {
                let Some(parent) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
                    return;
                };
                let result = cx.prompt_for_new_path(&parent, Some(&f.name));
                let source = self.data.blobs(&self.root).join(&f.sha);
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(path))) = result.await {
                        let out = cx
                            .background_executor()
                            .spawn(async move {
                                store::verify(&source, &f.sha, f.size)?;
                                let mut target = std::fs::File::create_new(path)?;
                                std::io::copy(&mut std::fs::File::open(source)?, &mut target)?;
                                target.sync_all()?;
                                Ok::<_, anyhow::Error>(())
                            })
                            .await;
                        let _ = this.update(cx, |s, cx| {
                            match out {
                                Ok(_) => s.feedback("附件已另存".into(), true, cx),
                                Err(err) => s.error = err.to_string(),
                            }
                            cx.notify()
                        });
                    }
                })
                .detach();
            }
            Island => {
                self.act(
                    Action::Desktop(
                        "note.set_visible".into(),
                        json!({"visible":self.island.is_none()}),
                    ),
                    w,
                    cx,
                );
            }
            action => match &mut self.panel {
                Some(Panel::Task(e)) => match action {
                    SetCol(k) => {
                        if e.task.col != k
                            && let Ok(col) = self.data.column(&k)
                        {
                            e.task.done = col.done;
                            e.task.col = k;
                        }
                    }
                    Mark(n) => e.task.mark = n,
                    Notes => e.task.done = !e.task.done,
                    Check => {
                        let val = read(&e.checklist, cx);
                        if !val.is_empty() {
                            e.task.checks.push((val, false));
                            e.checklist.update(cx, |s, cx| s.set_value("", w, cx));
                        }
                    }
                    Tick(i) => {
                        if let Some(row) = e.task.checks.get_mut(i) {
                            row.1 = !row.1
                        }
                    }
                    RemoveCheck(i) => {
                        e.task.checks.remove(i);
                        if i < e.task.check_ids.len() {
                            e.task.check_ids.remove(i);
                        }
                    }
                    Comment => {
                        let val = read(&e.comment, cx);
                        if !val.is_empty() {
                            e.task.comments.push((
                                self.data.settings.name.clone(),
                                store::now(),
                                val,
                            ));
                            e.comment.update(cx, |s, cx| s.set_value("", w, cx));
                        }
                    }
                    RemoveComment(i) => {
                        e.task.comments.remove(i);
                        if i < e.task.comment_ids.len() {
                            e.task.comment_ids.remove(i);
                        }
                    }
                    RemoveFile(i) => {
                        if i < e.task.files.len() {
                            e.task.files.remove(i);
                        } else {
                            attachments::clear_staged(
                                &self.root,
                                &e.paths.remove(i - e.task.files.len()),
                            );
                        }
                    }
                    _ => {}
                },
                Some(Panel::Lane(c, _)) => match action {
                    SetColor(color) => c.color = color,
                    DefaultDone => c.done = !c.done,
                    _ => {}
                },
                _ => {}
            },
        }
        self.schedule_draft(cx);
        cx.notify();
    }
}

fn main() -> anyhow::Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--render-pdf")
    {
        return attachments::content::pdf_worker();
    }
    let root = ipc::root()?;
    unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            ipc::wide("Tongye.Rust.Desktop").as_ptr(),
        );
    }
    let background = std::env::args().any(|a| a == "--background");
    if ipc::connect(&root).is_ok() {
        if !background {
            ipc::ask(&root, "app.set_visible", json!({"visible":true}))?;
        }
        return Ok(());
    }
    let (backend, worker) = worker(root.clone());
    let sender = backend.send.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_kit::component::set_locale("zh-CN");
            let opts = WindowOptions {
                show: !background,
                focus: !background,
                titlebar: Some(TitlebarOptions {
                    title: Some("同页".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1200.), px(768.)),
                    cx,
                ))),
                window_min_size: Some(size(px(850.), px(570.))),
                ..Default::default()
            };
            open_surface(opts, cx, move |w, cx| {
                let key = w.window_handle().window_id();
                cx.on_window_closed(move |cx, id| {
                    if id == key {
                        cx.quit()
                    }
                })
                .detach();
                cx.new(|cx| Desk::new(backend, root, w, cx))
            })
            .detach_and_log_err(cx);
            if !background {
                cx.activate(true);
            }
        });
    sender.close();
    let _ = worker.join();
    Ok(())
}
