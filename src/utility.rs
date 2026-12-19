use super::*;
use anyhow::{Context, Result, ensure};
use tongye_rust::{
    imports::Sheet,
    service::{self, Service, rules, text},
    store::{FileOp, RestorePlan},
};
use ui::*;
pub(crate) mod import_panel;

#[derive(Clone)]
pub enum Op {
    Pick(&'static str),
    Source(&'static str, Vec<PathBuf>),
    Marker(Option<usize>),
    Move(usize, i32),
    Drop(usize),
    Recolor(usize, u32),
    Restore(bool),
    Choice(String, bool),
    Versions(Id),
    File(Id, &'static str, Option<Id>),
    TrashFiles,
    ReadTable(V),
    Sample(usize),
    Bind(&'static str, String, V),
    Remap,
    Table(Vec<PathBuf>, usize, Option<Id>),
    Map(&'static str, i64),
    Preview(usize),
    Exclude(usize),
    Assign(usize),
    AssignPaths(usize, Vec<PathBuf>),
    Errors,
    Confirm,
    Retention(&'static str, i64),
    Toggle(&'static str),
    Team,
    Shortcuts,
}
pub enum Utility {
    Markers(Vec<(Id, Field, u32)>),
    Restore(Box<RestorePlan>, V, Option<bool>),
    Version(Id),
    Paste(Field, attachments::ClipboardFiles),
    Trash,
    Mapping(Box<Sheet>, usize),
    Preview(Box<Sheet>, V, usize),
    Team,
    Shortcuts,
}
pub fn action(op: Op) -> Action {
    Action::Kit(op)
}
fn button(
    key: impl Into<SharedString>,
    title: impl Into<SharedString>,
    op: Op,
    cx: &Cx,
) -> Stateful<Div> {
    btn(key, None, title, action(op), cx)
}
impl Desk {
    pub fn job<T: Send + 'static>(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        work: impl FnOnce(&mut Service) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Desk, T, &mut Window, &mut Cx) + 'static,
    ) {
        if self.pending {
            return;
        }
        let (tx, rx) = async_channel::bounded(1);
        let request = Request::Job(
            self.data.settings.space.clone(),
            Box::new(move |s| {
                let _ = tx.try_send(work(s).map_err(|e| format!("{e:#}")));
            }),
        );
        if self.send.try_send(request).is_err() {
            self.error = "资料服务繁忙".into();
            return;
        }
        self.pending = true;
        cx.spawn_in(w, async move |this, cx| {
            let result = rx.recv().await;
            let _ = in_desk(&this, cx, |s, w, cx| {
                s.pending = false;
                s.loading_avatar = false;
                match result {
                    Ok(Ok(val)) => done(s, val, w, cx),
                    Ok(Err(e)) => s.error = e,
                    Err(_) => s.error = "资料服务已停止".into(),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn utility(&mut self, w: &mut Window, cx: &mut Cx, panel: Utility) {
        self.panel_focus.focus(w, cx);
        self.panel = Some(Panel::Utility(panel));
        self.previous = None;
        self.panel_at = Instant::now();
    }
    fn apply_utility(&mut self, cmd: Command) {
        self.run(cmd);
        self.close_after_save = self.pending;
    }
    pub fn kit(&mut self, op: Op, w: &mut Window, cx: &mut Cx) -> Result<()> {
        use Op::*;
        let p = match &mut self.panel {
            Some(Panel::Utility(u)) => Some(u),
            _ => None,
        };
        match op {
            Pick(kind) => {
                let dir = matches!(kind, "restore" | "migrate" | "errors");
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: !dir,
                    directories: dir,
                    multiple: kind == "table",
                    prompt: None,
                });
                cx.spawn_in(w, async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = rx.await
                        && !paths.is_empty()
                    {
                        let _ = in_desk(&this, cx, |s, w, cx| {
                            s.act(action(Source(kind, paths)), w, cx)
                        });
                    }
                })
                .detach();
            }
            Source(kind, paths) => {
                let first = paths[0].clone();
                match kind{
                "restore"=>self.job(w,cx,move|svc|RestorePlan::preview(&svc.store,&first,"merge"),|s,v,w,cx|s.utility(w, cx, Utility::Restore(Box::new(v),json!({}),None))),
                "migrate"=>self.act(Action::Confirm(format!("将本空间的全部已发布版本迁移到 {} 下的独立目录？校验通过后清理旧目录中的对应文件。",first.display()),Command::Migrate(first)),w,cx),
                "avatar"=>self.desktop("member.set_avatar",&json!({"path":first}),w,cx).map(|_|())?,
                "table"=>self.kit(Table(paths,0,None),w,cx)?,
                "errors"=>if let Some(Utility::Preview(d,_,_))=p{d.errors_to(&first.join(format!("导入错误-{}.csv",store::id())))?;self.feedback("错误清单已导出".into(),true,cx);}
                _=>{}
            }
            }
            Marker(None) => {
                let rows = self
                    .data
                    .markers()
                    .into_iter()
                    .map(|(k, n, c)| (k, field(&n, "标识名称", w, cx), c))
                    .collect();
                self.utility(w, cx, Utility::Markers(rows));
            }
            Marker(Some(_)) => {
                if let Some(Utility::Markers(rows)) = p {
                    rows.push((store::id(), field("", "标识名称", w, cx), BLUE));
                }
            }
            Move(i, n) => {
                if let Some(Utility::Markers(rows)) = p {
                    let j = (i as i32 + n).clamp(0, rows.len() as i32 - 1) as usize;
                    rows.swap(i, j);
                }
            }
            Drop(i) => {
                if let Some(Utility::Markers(rows)) = p {
                    rows.remove(i);
                }
            }
            Recolor(i, c) => {
                if let Some(Utility::Markers(rows)) = p {
                    rows[i].2 = c;
                }
            }
            Restore(replace) => {
                if let Some(Utility::Restore(plan, _, _)) = p {
                    let source = plan.source.clone();
                    self.job(
                        w,
                        cx,
                        move |svc| {
                            RestorePlan::preview(
                                &svc.store,
                                &source,
                                if replace { "replace" } else { "merge" },
                            )
                        },
                        |s, r, w, cx| {
                            s.utility(w, cx, Utility::Restore(Box::new(r), json!({}), None))
                        },
                    );
                }
            }
            Choice(key, backup) => {
                if let Some(Utility::Restore(_, choices, default)) = p {
                    if key.is_empty() {
                        *default = Some(backup);
                        *choices = json!({});
                    } else {
                        choices[key] = json!(if backup { "backup" } else { "current" });
                    }
                }
            }
            Versions(key) => {
                ensure!(!self.dirty(cx), "请先保存修改，再操作附件版本");
                self.data.file(&key)?;
                let previous = self.panel.take().filter(|p| matches!(p, Panel::Task(_)));
                self.utility(w, cx, Utility::Version(key));
                self.previous = previous;
            }
            TrashFiles => self.utility(w, cx, Utility::Trash),
            File(key, verb, version) => {
                let f = self.data.file(&key)?.1.clone();
                match verb {
                    "look" => {
                        if let Some(i) = self
                            .task_view
                            .files
                            .iter()
                            .position(|&(t, j)| self.data.tasks[t].files[j].id == key)
                        {
                            self.view_file(attachments::View::Open(i), w, cx)
                        }
                    }
                    "publish" => {
                        self.apply_utility(Command::File(key, FileOp::Publish(f.local(&self.root))))
                    }
                    "restore" => self.apply_utility(Command::File(key, FileOp::Restore)),
                    "remove" => self.apply_utility(Command::File(key, FileOp::Remove)),
                    "purge" => self.act(
                        Action::Confirm(
                            format!("「{}」的所有版本都将被永久删除，无法撤销。", f.name),
                            Command::File(key, FileOp::Purge),
                        ),
                        w,
                        cx,
                    ),
                    "revert" => self.apply_utility(Command::File(
                        key,
                        FileOp::Revert(version.context("请选择历史版本")?),
                    )),
                    "save" => {
                        let (hash, size) = f.revision(version.as_deref())?;
                        let copy = store::FileRef {
                            sha: hash.into(),
                            size,
                            ..f
                        };
                        self.act(Action::CopyFile(copy), w, cx);
                    }
                    _ => self.job(
                        w,
                        cx,
                        move |svc| {
                            service::prepare(&svc.store, &f, version.as_deref(), verb, None, true)
                        },
                        |s, _, _, cx| s.feedback("已准备文件副本".into(), true, cx),
                    ),
                }
            }
            Table(paths, sheet, column) => {
                let a =
                    json!({"paths":paths,"sheet":sheet,"columnId":column,"importId":store::id()});
                self.kit(ReadTable(a), w, cx)?;
            }
            ReadTable(a) => {
                self.job(
                    w,
                    cx,
                    move |svc| Sheet::read(&a, &svc.store.board),
                    |s, d, w, cx| s.utility(w, cx, Utility::Mapping(Box::new(d), 0)),
                );
            }
            Sample(index) => {
                if let Some(Utility::Mapping(d, sample)) = p {
                    *sample = index.min(d.table().1.len().saturating_sub(1));
                }
            }
            Bind(k, value, mut choice) => {
                if let Some(Utility::Mapping(d, _)) = p {
                    let mut list = d.plan[k].as_array().cloned().unwrap_or_default();
                    list.retain(|m| m["value"] != value);
                    choice["value"] = json!(value);
                    list.push(choice);
                    d.plan[k] = V::Array(list);
                }
            }
            Remap => {
                if let Some(Panel::Utility(Utility::Preview(d, _, _))) = self.panel.take() {
                    self.utility(w, cx, Utility::Mapping(d, 0));
                }
            }
            Map(k, v) => {
                if let Some(Utility::Mapping(d, _)) = p {
                    if matches!(k, "tags" | "description") {
                        let mut list = d.plan[k].as_array().cloned().unwrap_or_default();
                        if v < 0 {
                            list.clear();
                        } else if list.contains(&json!(v)) {
                            list.retain(|x| x != v);
                        } else {
                            list.push(json!(v));
                        }
                        d.plan[k] = V::Array(list);
                    } else if matches!(k, "combineFiles" | "fillState" | "allowMissing") {
                        d.plan[k] = json!(d.plan[k] != true);
                    } else if k == "column" {
                        d.col = self.data.settings.columns[v as usize].id.clone();
                    } else {
                        d.plan[k] = json!(v);
                    }
                }
            }
            Preview(off) => {
                let mut sheet = match self.panel.take() {
                    Some(Panel::Utility(Utility::Mapping(d, _) | Utility::Preview(d, _, _))) => d,
                    other => {
                        self.panel = other;
                        return Ok(());
                    }
                };
                self.job(
                    w,
                    cx,
                    move |svc| {
                        let plan = sheet.plan.clone();
                        let out = sheet
                            .evaluate(&svc.store.board, &plan, off)
                            .map(|v| v.0)
                            .map_err(|e| e.to_string());
                        Ok((sheet, out))
                    },
                    move |s, (d, res), w, cx| match res {
                        Ok(v) => s.utility(w, cx, Utility::Preview(d, v, off)),
                        Err(e) => {
                            s.error = e;
                            s.utility(w, cx, Utility::Mapping(d, 0));
                        }
                    },
                );
            }
            Exclude(n) => {
                if let Some(Utility::Preview(d, _, off)) = p {
                    let mut rows = d.plan["excluded"].as_array().cloned().unwrap_or_default();
                    if rows.contains(&json!(n)) {
                        rows.retain(|v| *v != n);
                    } else {
                        rows.push(json!(n));
                    }
                    d.plan["excluded"] = V::Array(rows);
                    let off = *off;
                    self.kit(Preview(off), w, cx)?;
                }
            }
            AssignPaths(row, files) => {
                if let Some(Utility::Preview(d, _, off)) = p {
                    d.assign(row, &json!(files))?;
                    let n = *off;
                    self.kit(Preview(n), w, cx)?;
                }
            }
            Assign(row) => {
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: None,
                });
                cx.spawn_in(w, async move |this, cx| {
                    if let Ok(Ok(Some(files))) = dialog.await {
                        let _ = in_desk(&this, cx, |s, w, cx| {
                            s.act(action(AssignPaths(row, files)), w, cx);
                        });
                    }
                })
                .detach();
            }
            Confirm => match p {
                Some(Utility::Markers(rows)) => {
                    let rows = rows
                        .iter()
                        .map(|(k, f, c)| (k.clone(), read(f, cx), *c))
                        .collect();
                    self.apply_utility(Command::Markers(rows));
                }
                Some(Utility::Restore(plan, choices, default)) => {
                    let replace = plan.mode == "replace";
                    let source = plan.source.clone();
                    let current = plan.current.clone();
                    let snapshot = plan.snapshot.clone();
                    let choices = choices.clone();
                    let default = default.map(|x| if x { "backup" } else { "current" });
                    self.job(
                        w,
                        cx,
                        move |svc| {
                            let plan = RestorePlan::preview(
                                &svc.store,
                                &source,
                                if replace { "replace" } else { "merge" },
                            )?;
                            ensure!(
                                current == plan.current && snapshot == plan.snapshot,
                                "备份或资料变化，请重新预览"
                            );
                            plan.command(&svc.store, &choices, default, replace)
                        },
                        move |s, cmd, w, cx| {
                            s.act(
                                Action::Confirm(
                                    if replace {
                                        "备份将替换当前空间的资料。备份里没有的任务会被移除。"
                                    } else {
                                        "备份将并入当前空间，冲突按预览中选定的方式处理。"
                                    }
                                    .into(),
                                    cmd,
                                ),
                                w,
                                cx,
                            )
                        },
                    );
                }
                Some(Utility::Preview(d, review, _)) => {
                    ensure!(
                        review["fingerprint"] == self.data.fingerprint()?,
                        "资料已变化，请重新预览"
                    );
                    let plan = d.plan.clone();
                    let (_, cmd) = d.evaluate(&self.data, &plan, 0)?;
                    self.apply_utility(cmd);
                }
                _ => {}
            },
            Toggle(k) | Retention(k, _) => {
                let mut r = rules(&self.data);
                if let Retention(_, delta) = op {
                    r[k]["days"] =
                        json!((r[k]["days"].as_i64().unwrap_or(30) + delta).clamp(1, 3650));
                } else {
                    r[k]["enabled"] = json!(r[k]["enabled"] != true);
                }
                self.run(Command::Rules(r));
            }
            Shortcuts => self.utility(w, cx, Utility::Shortcuts),
            Team => self.utility(w, cx, Utility::Team),
            Errors => self.kit(Pick("errors"), w, cx)?,
        }
        Ok(())
    }
    pub fn logs_page(&self, cx: &Cx) -> Div {
        let p = self.ink();
        let rules = rules(&self.data);
        let path = self.data.blobs(&self.root);
        let location = path.to_string_lossy().into_owned();
        col().flex_1().min_h_0().child(col().id("maintenance").overflow_y_scroll().flex_1().items_center().px(px(INSET)).pt_2().pb(px(INSET))
            .child(col().w_full().max_w(px(800.)).gap_4().flex_shrink_0()
                .child(group("备份与恢复",I::HardDrive,p)
                    .child(row().gap_2()
                        .child(label("当前空间的任务、状态、排序标识和附件",13.,p.dim).flex_1().min_w_0())
                        .child(button("restore","从备份恢复",Op::Pick("restore"),cx).bg(rgb(p.bg)))
                        .child(btn("export-backup",Some(I::Download),"导出备份",Action::Backup,cx).map(|d|tinted(d,p)))))
                .child(group("附件位置",I::FolderOpen,p).child(row().gap_3().child(full_text(label(location.clone(),13.,p.dim).flex_1().min_w_0().truncate().id("attachment-location"),&location,13.,510.))
                    .child(button("migrate","迁移附件",Op::Pick("migrate"),cx).map(|d|tinted(d,p)))))
                .child(group("自动清理",I::Trash,p)
                    .child(row().gap_3().child(label("清理范围",12.,p.dim).flex_1())
                        .child(label("启用",12.,p.dim).w(px(54.)).text_center()).child(label("保留时间",12.,p.dim).w(px(148.)).text_center()).child(div().w(px(92.))))
                    .children([("trash","回收站"),("attachments","附件历史"),("logs","活动记录")].map(|(k,title)|{
                        let on=rules[k]["enabled"]==true;
                        let days=rules[k]["days"].as_i64().unwrap_or(30);
                        row().id(k).gap_3().pt_2().border_t_1().border_color(rgb(p.line))
                            .child(label(title,14.,p.text).flex_1())
                            .child(row().w(px(54.)).justify_center().child(switch("enable","",on,action(Op::Toggle(k)),cx)))
                            .child(row().w(px(148.)).justify_center().child(row().rounded_full().bg(rgb(p.bg))
                                .child(button_if("minus",Some(I::Minus),"",action(Op::Retention(k,-1)),days>1,cx))
                                .child(row().justify_center().w(px(56.)).child(label(format!("{} 天",rules[k]["days"]),13.,p.text)))
                                .child(button_if("plus",Some(I::Plus),"",action(Op::Retention(k,1)),days<3650,cx))))
                            .child(btn("clean",None,"立即清理",Action::Confirm(format!("立即清理本空间的所有{title}？清理后无法撤销。"),Command::Clean(k.into(),store::seconds())),cx)
                                .w(px(92.)).text_color(rgb(p.danger())))
                    })))
            ))
    }

    fn shortcut_guide(&self) -> Div {
        let p = self.ink();
        let key = |name: &str| {
            row()
                .justify_center()
                .min_w(px(24.))
                .h(px(22.))
                .px(px(6.))
                .bg(rgb(p.paper))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(p.line))
                .child(label(name.to_owned(), 12., p.text).font_weight(FontWeight::MEDIUM))
        };
        let entry = |title: &str, keys: &[&str]| {
            row()
                .h(px(30.))
                .flex_1()
                .gap(px(4.))
                .child(label(title.to_owned(), 13., p.text))
                .child(gap())
                .children(keys.iter().map(|name| {
                    if *name == "/" {
                        label("或", 11., p.dim).into_any_element()
                    } else {
                        key(name).into_any_element()
                    }
                }))
        };
        let pair = |first: Div, second: Div| {
            row()
                .gap_3()
                .child(first)
                .child(div().w(px(1.)).h(px(16.)).bg(rgb(p.line)))
                .child(second)
        };
        let section = |name: &'static str| {
            col().flex_shrink_0().gap_1().child(
                label(name, 12., p.dim)
                    .font_weight(FontWeight::SEMIBOLD)
                    .pl_1(),
            )
        };
        let sheet = || col().px_3().py_1().rounded(px(13.)).bg(rgb(p.bg));
        let pages = PAGE_KEYS.chunks(2).enumerate().map(|(i, items)| {
            pair(
                entry(items[0].1, &["Ctrl", &(i * 2 + 1).to_string()]),
                entry(items[1].1, &["Ctrl", &(i * 2 + 2).to_string()]),
            )
        });
        let binding = shortcut::binding(&self.data.settings.prefs);
        let global = if self.shortcut.active() && !binding.is_empty() {
            let combo = binding.split('+').map(str::trim).collect::<Vec<_>>();
            entry("显示或隐藏灵动岛", &combo)
        } else {
            entry("显示或隐藏灵动岛", &[]).child(label(
                if binding.is_empty() {
                    "未设置"
                } else {
                    "未生效"
                },
                12.,
                p.dim,
            ))
        };
        col()
            .gap_3()
            .flex_shrink_0()
            .child(
                section("常用操作").child(
                    sheet()
                        .child(pair(
                            entry("新建任务", &["Ctrl", "N"]),
                            entry("搜索当前页面", &["Ctrl", "K"]),
                        ))
                        .child(pair(
                            entry("保存编辑", &["Ctrl", "S"]),
                            entry("返回或取消拖动", &["Esc"]),
                        )),
                ),
            )
            .child(
                section("附件").child(
                    sheet()
                        .child(pair(
                            entry("粘贴文件或截图", &["Ctrl", "V"]),
                            entry("快速查看或关闭", &["Space"]),
                        ))
                        .child(pair(
                            entry("上一个或下一个附件", &["←", "/", "→"]),
                            entry("关闭预览", &["Esc"]),
                        )),
                ),
            )
            .child(section("切换页面").child(sheet().children(pages)))
            .child(section("看板 · 状态列超出窗口时").child(sheet().child(pair(
                entry("向左或向右移动一列", &["←", "/", "→"]),
                entry("跳到首列或末列", &["Home", "/", "End"]),
            ))))
            .child(
                section("灵动岛与快速添加").child(
                    sheet()
                        .child(pair(global, entry("选择状态", &["↑", "/", "↓"])))
                        .child(pair(
                            entry("确认选择或添加任务", &["Enter"]),
                            entry("关闭选择器或快速添加", &["Esc"]),
                        )),
                ),
            )
            .child(
                section("托盘菜单").child(
                    sheet()
                        .child(pair(
                            entry("上一项", &["↑", "/", "Shift", "Tab"]),
                            entry("下一项", &["↓", "/", "Tab"]),
                        ))
                        .child(pair(
                            entry("跳到首项", &["Home"]),
                            entry("跳到末项", &["End"]),
                        ))
                        .child(pair(
                            entry("执行选项", &["Enter", "/", "Space"]),
                            entry("关闭菜单", &["Esc"]),
                        )),
                ),
            )
    }

    pub fn utility_body(
        &self,
        u: &Utility,
        wizard_limit: f32,
        compact_import: bool,
        cx: &Cx,
    ) -> (&'static str, Div) {
        use Op::*;
        let p = self.ink();
        let content = col().gap_3().pb_1();
        let call = |title: &'static str, op| button(title, title, op, cx).map(|d| tinted(d, p));
        match u {
            Utility::Markers(rows) => (
                "管理排序标识",
                content
                    .child(label(
                        "优先级从上到下递减，删除标识只清除任务关联。",
                        13.,
                        p.dim,
                    ))
                    .children(rows.iter().enumerate().map(|(i, (_, name, color))| {
                        row()
                            .id(i)
                            .gap_1()
                            .child(div().flex_1().child(Input::new(name)))
                            .children(
                                [0xd4384f, 0xb46b13, 0x405ded, 0x109173, 0x9559bd]
                                    .into_iter()
                                    .map(|c| {
                                        swatch(c, *color == c, action(Recolor(i, c)), 28., cx)
                                    }),
                            )
                            .child(
                                button_if(
                                    "up",
                                    Some(I::ArrowUp),
                                    "",
                                    action(Move(i, -1)),
                                    i > 0,
                                    cx,
                                )
                                .text_color(rgb(p.dim)),
                            )
                            .child(
                                button_if(
                                    "down",
                                    Some(I::ArrowDown),
                                    "",
                                    action(Move(i, 1)),
                                    i + 1 < rows.len(),
                                    cx,
                                )
                                .text_color(rgb(p.dim)),
                            )
                            .child(
                                btn("drop", Some(I::Minus), "", action(Drop(i)), cx)
                                    .size(px(28.))
                                    .px_0()
                                    .text_color(rgb(p.danger()))
                                    .bg(rgba((p.danger() << 8) | 0x16)),
                            )
                    })),
            ),
            Utility::Restore(r, choices, default) => (
                "从备份恢复",
                content
                    .child(
                        row()
                            .gap_2()
                            .child(
                                button("merge", "合并预览", Restore(false), cx)
                                    .when(r.mode == "merge", |d| d.map(|d| tinted(d, p))),
                            )
                            .child(
                                button("replace", "覆盖预览", Restore(true), cx)
                                    .when(r.mode == "replace", |d| {
                                        d.bg(rgb(p.soft)).text_color(rgb(p.danger()))
                                    }),
                            ),
                    )
                    .child(format!(
                        "{}  ·  {} 条任务，{} 处冲突",
                        if r.mode == "merge" {
                            "合并，保留额外记录"
                        } else {
                            "覆盖全部业务资料"
                        },
                        r.incoming.tasks.len(),
                        r.conflicts.len()
                    ))
                    .when(!r.conflicts.is_empty(), |d| {
                        d.child(
                            row()
                                .child(call("全部保留现有", Choice(String::new(), false)))
                                .child(call("全部采用备份", Choice(String::new(), true))),
                        )
                    })
                    .children(r.conflicts.iter().enumerate().map(|(i, c)| {
                        let k = text(&c["key"]);
                        let selected = choices[k].as_str().map(|s| s == "backup").or(*default);
                        row()
                            .id(i)
                            .child(
                                label(text(&c["title"]).to_string(), 14., p.text)
                                    .flex_1()
                                    .truncate(),
                            )
                            .children([false, true].map(|value| {
                                button(
                                    if value { "backup" } else { "current" },
                                    if value {
                                        "采用备份"
                                    } else {
                                        "保留现有"
                                    },
                                    Choice(k.into(), value),
                                    cx,
                                )
                                .when(selected == Some(value), |d| d.map(|d| tinted(d, p)))
                            }))
                    })),
            ),
            Utility::Trash => (
                "已回收的附件",
                content
                    .when(
                        !self
                            .data
                            .tasks
                            .iter()
                            .any(|t| !t.deleted && !t.trashed.is_empty()),
                        |d| {
                            d.child(
                                col()
                                    .gap_2()
                                    .items_center()
                                    .py_8()
                                    .child(icon(I::Paperclip, 28., p.dim))
                                    .child(label("没有已回收的附件", 14., p.dim)),
                            )
                        },
                    )
                    .children(
                        self.data
                            .tasks
                            .iter()
                            .filter(|t| !t.deleted)
                            .flat_map(|t| t.trashed.iter())
                            .enumerate()
                            .map(|(i, f)| {
                                row()
                                    .id(i)
                                    .child(label(f.name.clone(), 14., p.text).truncate().flex_1())
                                    .child(call("恢复", File(f.id.clone(), "restore", None)))
                                    .child(
                                        button(
                                            "purge",
                                            "彻底删除",
                                            File(f.id.clone(), "purge", None),
                                            cx,
                                        )
                                        .text_color(rgb(p.danger())),
                                    )
                            }),
                    ),
            ),
            Utility::Paste(filter, files) => ("选择所属任务", self.paste_picker(filter, files, cx)),
            Utility::Version(k) => {
                let Ok((_, f)) = self.data.file(k) else {
                    return ("版本", content.child("附件已移除"));
                };
                let command = |glyph, name: &'static str, verb: &'static str| {
                    btn(
                        verb,
                        Some(glyph),
                        name,
                        action(File(k.clone(), verb, None)),
                        cx,
                    )
                    .justify_start()
                    .w_full()
                    .h(px(39.))
                    .gap_3()
                    .rounded(px(10.))
                };
                (
                    "附件版本",
                    content
                        .child(
                            row()
                                .gap_3()
                                .px_3()
                                .py_3()
                                .rounded(px(14.))
                                .bg(rgb(p.bg))
                                .child(attachments::Thumb::stored(
                                    &self.data.blobs(&self.root),
                                    f,
                                    p,
                                ))
                                .child(
                                    col()
                                        .gap_1()
                                        .flex_1()
                                        .child(
                                            label(f.name.clone(), 15., p.text)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate(),
                                        )
                                        .child(label(
                                            format!(
                                                "版本 {}   ·   {}",
                                                f.history.len() + 1,
                                                file_size(f.size)
                                            ),
                                            12.,
                                            p.dim,
                                        )),
                                ),
                        )
                        .child(
                            col()
                                .p_1()
                                .bg(rgb(p.bg))
                                .rounded(px(14.))
                                .child(
                                    btn(
                                        "look",
                                        Some(I::Search),
                                        "快速查看",
                                        Action::Look(attachments::View::Open(0)),
                                        cx,
                                    )
                                    .justify_start()
                                    .w_full()
                                    .h(px(39.))
                                    .gap_3(),
                                )
                                .child(command(I::ExternalLink, "用其他应用打开", "open"))
                                .child(command(I::FolderOpen, "在文件夹中显示", "reveal"))
                                .child(command(I::Download, "另存为…", "save"))
                                .child(rule(p).ml(px(40.)).mr_2())
                                .child(command(I::PencilLine, "编辑副本", "edit"))
                                .child(
                                    command(I::Upload, "发布已编辑的副本", "publish")
                                        .text_color(rgb(p.accent)),
                                ),
                        )
                        .when(!f.history.is_empty(), |d| {
                            d.child(rule(p)).child(
                                label("历史版本", 14., p.text).font_weight(FontWeight::SEMIBOLD),
                            )
                        })
                        .children(f.history.iter().rev().enumerate().map(|(i, v)| {
                            row()
                                .id(i)
                                .gap_2()
                                .child(
                                    col()
                                        .flex_1()
                                        .gap_1()
                                        .child(label(
                                            format!("版本 {}", f.history.len() - i),
                                            13.,
                                            p.text,
                                        ))
                                        .child(label(file_size(v.size), 12., p.dim)),
                                )
                                .child(btn(
                                    "preview-history",
                                    Some(I::Search),
                                    "预览",
                                    Action::Look(attachments::View::Open(i + 1)),
                                    cx,
                                ))
                                .child(btn(
                                    "open-history",
                                    Some(I::ExternalLink),
                                    "",
                                    action(File(k.clone(), "open", Some(v.id.clone()))),
                                    cx,
                                ))
                                .child(btn(
                                    "save-history",
                                    Some(I::Download),
                                    "",
                                    action(File(k.clone(), "save", Some(v.id.clone()))),
                                    cx,
                                ))
                                .child(call(
                                    "恢复为新版",
                                    File(k.clone(), "revert", Some(v.id.clone())),
                                ))
                        }))
                        .child(rule(p))
                        .child(
                            btn(
                                "remove-version",
                                Some(I::Trash),
                                "移入回收站",
                                action(File(k.clone(), "remove", None)),
                                cx,
                            )
                            .text_color(rgb(p.danger()))
                            .justify_start(),
                        ),
                )
            }
            Utility::Mapping(d, sample) => (
                "导入任务",
                self.import_mapping(d, *sample, compact_import, cx),
            ),
            Utility::Preview(_, v, off) => {
                ("导入任务", self.import_review(v, *off, wizard_limit, cx))
            }
            Utility::Shortcuts => ("快捷键说明", self.shortcut_guide()),
            Utility::Team => ("团队与设备", self.team_panel(cx)),
        }
    }
}
