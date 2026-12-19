use super::*;
use anyhow::{Context, Result, bail, ensure};
use std::path::Path;
use tongye_rust::{
    service::{image_preview, open_path, text},
    store::{id, plain},
};
use ui::*;
type Draft = (
    Item,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Vec<PathBuf>,
);
fn draft_key(e: &Edit, secondary: bool) -> String {
    if secondary {
        return format!("island:{}", e.original.id);
    }
    if e.original.rev == 0 {
        format!("new:{}", e.original.col)
    } else {
        format!("edit:{}", e.original.id)
    }
}
impl Desk {
    pub fn cache_space(&mut self, b: &Arc<Board>) {
        if self.team["teamId"] == b.settings.space {
            self.team_cache = Some(b.clone());
        } else {
            self.personal = Some(b.clone());
        }
    }
    pub fn space_board(&self, team: bool) -> &Arc<Board> {
        if self.team_view == team {
            &self.data
        } else {
            (if team {
                &self.team_cache
            } else {
                &self.personal
            })
            .as_ref()
            .unwrap_or(&self.data)
        }
    }
    pub fn begin_edit(&mut self, mut e: Edit, w: &mut Window, cx: &mut Cx) {
        let key = draft_key(&e, self.secondary.is_some());
        if let Some(body) = self.drafts.get(&key)
            && let Ok((mut t, title, notes, tags, due, owner, check, comment, paths)) =
                serde_json::from_str::<Draft>(body)
        {
            if e.original.rev == 0 {
                t.id.clone_from(&e.original.id);
            }
            let stale = t.rev != e.original.rev;
            e.task = t;
            e.paths = paths;
            for (input, val) in [
                (&e.title, title),
                (&e.tags, tags),
                (&e.due, due),
                (&e.owner, owner),
                (&e.checklist, check),
                (&e.comment, comment),
            ] {
                input.update(cx, |s, cx| s.set_value(val, w, cx));
            }
            e.notes.update(cx, |s, cx| s.set_value(notes, w, cx));
            self.toast(
                if stale {
                    "原任务发生变化，请核对草稿后复制内容"
                } else {
                    "已恢复本机草稿"
                }
                .into(),
                cx,
            );
        }
        self.draft_subs.clear();
        self.draft_subs.push(cx.subscribe_in(
            &e.calendar,
            w,
            |s, _, event: &gpui_kit::component::calendar::CalendarEvent, w, cx| {
                let gpui_kit::component::calendar::CalendarEvent::Selected(date) = event;
                if let Some(day) = date.start() {
                    s.pick_day(day.to_string(), w, cx);
                }
            },
        ));
        for f in [
            &e.title,
            &e.tags,
            &e.due,
            &e.owner,
            &e.checklist,
            &e.comment,
        ] {
            self.draft_subs
                .push(cx.subscribe(f, |s, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        s.schedule_draft(cx);
                        cx.notify();
                    }
                }));
        }
        self.draft_subs
            .push(cx.subscribe(&e.notes, |s, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    s.schedule_draft(cx);
                    cx.notify();
                }
            }));
        self.panel = Some(Panel::Task(Box::new(e)));
    }
    pub fn schedule_draft(&mut self, cx: &mut Cx) {
        if !matches!(self.panel, Some(Panel::Task(_))) {
            return;
        }
        self.draft_epoch += 1;
        let epoch = self.draft_epoch;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.draft_epoch == epoch {
                    s.flush_draft(cx);
                }
            });
        })
        .detach();
    }
    pub fn flush_draft(&mut self, cx: &mut Cx) {
        let Some(Panel::Task(e)) = &self.panel else {
            return;
        };
        if !self.dirty(cx) {
            return;
        }
        let k = draft_key(e, self.secondary.is_some());
        let body = serde_json::to_string(&(
            &e.task,
            read(&e.title, cx),
            e.notes.read(cx).value().to_string(),
            read(&e.tags, cx),
            read(&e.due, cx),
            read(&e.owner, cx),
            read(&e.checklist, cx),
            read(&e.comment, cx),
            &e.paths,
        ))
        .unwrap();
        self.drafts.insert(k.clone(), body.clone());
        if self
            .send
            .try_send(Request::Draft(
                self.data.settings.space.clone(),
                k,
                Some(body),
            ))
            .is_err()
        {
            self.error = "草稿队列繁忙，请保存后再退出".into();
            cx.notify();
        }
    }
    pub fn clear_draft(&mut self) {
        self.draft_epoch += 1;
        self.draft_subs.clear();
        if let Some(Panel::Task(e)) = self.previous.as_ref().or(self.panel.as_ref()) {
            let key = draft_key(e, self.secondary.is_some());
            for path in &e.paths {
                attachments::clear_staged(&self.root, path);
            }
            self.drafts.remove(&key);
            let _ = self
                .send
                .try_send(Request::Draft(self.data.settings.space.clone(), key, None));
        }
    }
    pub fn set_close_mode(&mut self, tray: bool, w: &mut Window, cx: &mut Cx) {
        self.panel = None;
        self.run(Command::Pref(json!({"closeToTray":tray})));
        if tray {
            platform::show(w, false)
        } else {
            self.exit_after_write = true;
        }
        cx.notify();
    }
    pub fn initialize_desktop(&mut self, w: &mut Window, cx: &mut Cx) {
        let p = &self.data.settings.prefs;
        self.shortcut.initialize(w, p);
        self.island_team = p["islandTeam"] == true && self.team_cache.is_some();
        self.island_col = p[if self.island_team {
            "islandTeamColumn"
        } else {
            "islandColumn"
        }]
        .as_str()
        .map(Into::into);
        if p["islandVisible"] == true {
            self.toggle_island(cx);
        }
    }
    pub fn notice_event(&mut self, n: Notice, w: &mut Window, cx: &mut Cx) {
        match n {
            Notice::Visibility(visible) => {
                self.hidden_since = None;
                if !visible {
                    let at = Instant::now();
                    self.hidden_since = Some(at);
                    cx.spawn_in(w, async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                        let _ = in_desk(&this, cx, |s, w, cx| {
                            if s.hidden_since == Some(at)
                                && !platform::visible(w)
                                && !s.pending
                                && s.panel.is_none()
                            {
                                s.task_view = task_view::TaskView::default();
                                s.highlights.clear();
                                s.board_view.reorder.cancel();
                                cx.background_executor()
                                    .spawn(async { platform::release_idle_heap() })
                                    .detach();
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
            }
            Notice::Gestures(reply) => self.finish_gestures(reply, cx),
            Notice::Alert(e) => self.error = e,
            Notice::Space(team, path, b) => {
                self.look = None;
                self.panel = None;
                self.previous = None;
                self.subscription = None;
                self.draft_subs.clear();
                self.drafts.clear();
                self.cache_space(&b);
                self.team_view = team;
                self.root = path;
                self.data = b;
                self.page = Page::Board;
                self.marker_filter = None;
                self.board_view = ui::BoardView::default();
                self.search.update(cx, |s, cx| s.set_value("", w, cx));
                self.error.clear();
                if let Some((space, id)) = self.open_after_switch.take()
                    && space == self.data.settings.space
                {
                    platform::show(w, true);
                    self.act(Action::Edit(id), w, cx);
                }
            }
            Notice::Team(data, info) => {
                if let Some(code) = info["invitation"]["code"].as_str() {
                    self.invitation = code.into();
                } else if info.get("joined").is_some() {
                    if self.team_view && info["joined"] != true {
                        let _ = self.send.try_send(Request::Switch(false));
                    }
                    if info["joined"] != true {
                        self.invitation.clear();
                        self.team_cache = None;
                        self.island_team = false;
                    }
                    self.team = info;
                }
                if let Some(b) = data {
                    self.team_cache = Some(b.clone());
                    if self.team_view && b.settings.space == self.data.settings.space {
                        if let Some(active) = &mut self.gestures {
                            active.confirmed = b;
                        } else {
                            self.data = b;
                        }
                    }
                }
            }
            Notice::Refresh(b) => {
                self.cache_space(&b);
                if self.data.settings.space != b.settings.space {
                    cx.notify();
                    return;
                }
                if let Some(active) = &mut self.gestures {
                    active.confirmed = b;
                    cx.notify();
                    return;
                }
                let change = self.data.settings.dark != b.settings.dark;
                self.data = b;
                if change {
                    self.ink().apply(w, cx);
                }
            }
            Notice::TrayMenu(x, y) => self.show_tray_menu(x, y, cx),
            // A registered combination is delivered as WM_HOTKEY instead of KeyDown.
            Notice::Tray(3) if self.recording_shortcut(w) => {
                self.shortcut.draft = None;
                self.focus.focus(w, cx);
            }
            Notice::Tray(i) => {
                let (op, a) = match i {
                    1 => ("app.set_visible", json!({"visible":true})),
                    2 => ("app.quick_add", json!({})),
                    3 => ("note.set_visible", json!({"visible":self.island.is_none()})),
                    4 => ("app.navigate", json!({"page":"设置"})),
                    6 => (
                        "team.set_enabled",
                        json!({"enabled":self.team["enabled"]!=true}),
                    ),
                    5 => ("app.quit", json!({})),
                    _ => return,
                };
                if let Err(e) = self.desktop(op, &a, w, cx) {
                    platform::show(w, true);
                    self.error = e.to_string();
                }
            }
            Notice::Desktop(c) => {
                let result = self.desktop(&c.name, &c.args, w, cx);
                let _ = c.reply.send(result);
            }
            Notice::Draft(k, v) => {
                if k == "quick" {
                    self.quick_drafts[self.team_view as usize] = v;
                } else {
                    self.drafts.insert(k, v);
                }
            }
        }
        cx.notify();
    }
    pub fn desktop(&mut self, name: &str, a: &V, w: &mut Window, cx: &mut Cx) -> Result<V> {
        let p = &self.data.settings.prefs;
        if let Some(key) = a.get("workspaceId")
            && *key != self.data.settings.space
        {
            ensure!(
                name == "app.open_task" && self.panel.is_none() && !self.pending,
                "请先保存编辑或切换到目标空间"
            );
            let team = !self.team_view;
            let board = self.space_board(team);
            ensure!(
                *key == board.settings.space && !board.item(text(&a["id"]))?.deleted,
                "目标空间或任务不存在"
            );
            self.open_after_switch = Some((board.settings.space.clone(), text(&a["id"]).into()));
            self.send
                .try_send(Request::Switch(team))
                .map_err(|_| anyhow::anyhow!("后台忙"))?;
            return Ok(json!({"accepted":true}));
        }
        if name == "app.status" || name == "notes.list" {
            let mut prefs = if p.is_object() { p.clone() } else { json!({}) };
            prefs["shortcut"] = json!(shortcut::binding(p));
            prefs["memberName"] = json!(self.data.settings.name);
            prefs["dark"] = json!(self.data.settings.dark);
            prefs["avatarLoading"] = json!(self.loading_avatar && self.pending);
            return Ok(
                json!({"visible":platform::visible(w),"workspaceId":self.data.settings.space,"page":self.title(),"memberName":self.data.settings.name,"dark":self.data.settings.dark,"tray":self.tray,"preferences":prefs,"busy":self.pending,"team":self.team,"teamCleanup":self.team["teamCleanup"],"updates":self.team["updates"],"note":{"visible":self.island.is_some(),"columnId":self.island_state().map(|c|&c.id),"id":"island","space":if self.island_team{"team"}else{"personal"},"pinned":p["pinned"]!=false,"edgeIsland":p["edgeIsland"]!=false,"bounds":p["bounds"]}}),
            );
        }
        ensure!(
            !self.pending || name == "app.set_visible",
            "请等待当前操作完成"
        );
        match name {
            "app.set_visible" => {
                ensure!(a["visible"] == true || self.tray, "托盘不可用");
                platform::show(w, a["visible"] == true);
            }
            "app.control_window" => match text(&a["state"]) {
                "close" => {
                    if self.can_close(w, cx) {
                        w.remove_window();
                    }
                }
                "minimized" => w.minimize_window(),
                v => {
                    platform::show(w, true);
                    if (v == "maximized") != w.is_maximized() {
                        platform::maximize(w, v == "maximized");
                    }
                }
            },
            "app.quick_add" => self.quick_add(cx),
            "app.navigate" | "app.open_task" => {
                platform::show(w, true);
                ensure!(self.panel.is_none(), "请先处理当前编辑");
                match name {
                    "app.open_task" => {
                        let t = self.data.item(text(&a["id"]))?;
                        ensure!(!t.deleted, "任务已回收");
                        self.act(Action::Edit(t.id.clone()), w, cx);
                    }
                    _ => {
                        let page = match text(&a["page"]) {
                            "附件库" => Page::Files,
                            "活动记录" => Page::History,
                            "回收站" => Page::Trash,
                            "日志维护" => Page::Logs,
                            "设置" => Page::Settings,
                            _ => Page::Board,
                        };
                        self.act(Action::Nav(page), w, cx);
                    }
                }
            }
            "app.close_task" => {
                ensure!(!self.dirty(cx), "请先保存编辑");
                self.act(Action::Cancel, w, cx);
            }
            "app.quit" => {
                if self.can_exit(w, cx) {
                    cx.quit();
                } else {
                    bail!("请先处理待保存内容");
                }
            }
            "app.set_space" => {
                ensure!(!self.dirty(cx), "请先保存当前编辑");
                let team = a["space"] == "team";
                ensure!(!team || self.team["joined"] == true, "未加入团队");
                self.send
                    .try_send(Request::Switch(team))
                    .map_err(|_| anyhow::anyhow!("后台忙"))?;
            }
            "logs.open_directory" => open_path(&self.personal_root, false)?,
            "member.set_avatar" => {
                let path = Path::new(text(&a["path"]));
                plain(path)?;
                self.loading_avatar = true;
                let root = self.personal_root.clone();
                let path = path.to_owned();
                self.job(
                    w,
                    cx,
                    move |_| {
                        let bytes = image_preview(&path)?;
                        let key = format!("avatar-{}.png", id());
                        tongye_rust::release::atomic(&root.join(&key), &bytes)?;
                        Ok(key)
                    },
                    |s, key, _, _| {
                        s.loading_avatar = false;
                        s.run(Command::Pref(json!({"avatar":key})));
                    },
                );
            }
            "preferences.set" => {
                let mut cmds = vec![Command::Profile(
                    a["memberName"]
                        .as_str()
                        .unwrap_or(&self.data.settings.name)
                        .into(),
                    a["dark"].as_bool().unwrap_or(self.data.settings.dark),
                )];
                if let Some(v) = a["closeToTray"].as_bool() {
                    ensure!(!v || self.tray, "托盘不可用");
                    cmds.push(Command::Pref(json!({"closeToTray":v})));
                }
                self.run(Command::Composite(cmds));
            }
            "note.set_visible" => {
                let yes = a["visible"] == true;
                if yes != self.island.is_some() {
                    self.toggle_island(cx);
                }
                self.run(Command::Pref(json!({"islandVisible":yes})));
            }
            "note.configure" => {
                let mut patch = json!({});
                let team = a["space"]
                    .as_str()
                    .map_or(self.island_team, |key| key == "team");
                ensure!(!team || self.team_cache.is_some(), "未接入团队");
                let k = if team {
                    "islandTeamColumn"
                } else {
                    "islandColumn"
                };
                let chosen = a["columnId"]
                    .as_str()
                    .or_else(|| p[k].as_str())
                    .unwrap_or_default();
                if a["columnId"].as_str().is_some() && !chosen.is_empty() {
                    self.space_board(team).column(chosen)?;
                }
                self.island_team = team;
                self.island_col =
                    island::column_for(self.space_board(team), Some(chosen)).map(|c| c.id.clone());
                patch["islandTeam"] = json!(team);
                patch[k] = json!(self.island_col);

                for k in ["edgeIsland", "pinned"] {
                    if let Some(v) = a.get(k) {
                        patch[k] = v.clone();
                    }
                }
                self.run(Command::Pref(patch));
            }
            "note.set_bounds" => {
                let handle = self.island.context("请先显示灵动岛")?;
                handle.update(cx, |_, win, _| {
                    let val = |k: &str| a[k].as_i64().unwrap_or_default() as i32;
                    platform::position(
                        win,
                        val("x"),
                        val("y"),
                        val("width"),
                        val("height"),
                        p["pinned"] != false,
                    );
                })?;
                self.run(Command::Pref(json!({"bounds":a})));
            }
            "note.set_shortcut" => {
                self.apply_shortcut(a["value"].as_str(), w, cx)?;
            }
            "startup" => {
                platform::startup(a["value"] == true, &self.personal_root)?;
                self.run(Command::Pref(json!({"startup":a["value"]})));
            }
            name if name.starts_with("team.") || name.starts_with("updates.") => {
                let mut values = a.clone();
                if name == "team.join" {
                    values["code"] = json!(read(&self.team_code, cx));
                }
                if name == "updates.install" {
                    ensure!(
                        !self.dirty(cx)
                            && self.team["updates"]["noticeId"] == a["noticeId"]
                            && a["confirmInstall"] == true,
                        "请确认更新并先保存任务"
                    );
                }
                self.send
                    .try_send(Request::Team(name.into(), values))
                    .map_err(|_| anyhow::anyhow!("服务繁忙"))?;
            }
            _ => bail!("未知窗口操作"),
        }
        cx.notify();
        Ok(json!({"accepted":true}))
    }
    pub fn settings_extra(&self, w: &Window, cx: &Cx) -> Div {
        let p = self.ink();
        let prefs = &self.data.settings.prefs;
        let tray = prefs["closeToTray"] == true;
        let login = prefs["startup"] == true;
        col()
            .gap_2()
            .child(
                row()
                    .child("关闭窗口时收起到托盘")
                    .child(gap())
                    .child(switch(
                        "close-mode",
                        "",
                        tray,
                        Action::Desktop("preferences.set".into(), json!({"closeToTray":!tray})),
                        cx,
                    )),
            )
            .child(row().child("登录时在后台运行").child(gap()).child(switch(
                "login",
                "",
                login,
                Action::Desktop("startup".into(), json!({"value":!login})),
                cx,
            )))
            .child(rule(p))
            .child(row().gap_3().child("灵动岛").child(gap()).children(
                [("pinned", "置顶"), ("edgeIsland", "自动贴边")].map(|(key, title)| {
                    let enabled = prefs[key] != false;
                    switch(
                        key,
                        title,
                        enabled,
                        Action::Desktop("note.configure".into(), json!({(key):!enabled})),
                        cx,
                    )
                }),
            ))
            .child(self.shortcut_row(w, cx))
    }
}
