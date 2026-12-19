use super::*;
use gpui_kit::base::FocusTrapElement;
use gpui_kit::component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{ContextMenuExt, DropdownMenu},
    tooltip::Tooltip,
};
use ui::*;
use utility::import_panel;
fn confirmation(cmd: &Command, replace: bool) -> (&'static str, I, bool) {
    match cmd {
        Command::Trash(_) => ("移入回收站", I::Trash, true),
        Command::Purge(_) | Command::File(_, store::FileOp::Purge) => ("彻底删除", I::Trash, true),
        Command::RemoveColumn(..) => ("删除状态", I::Columns3, true),
        Command::Restore(..) => ("恢复任务", I::Undo, false),
        Command::RecycleDone(..) => ("回收已完成任务", I::Trash, true),
        Command::Clean(..) => ("立即清理", I::Trash, true),
        Command::Complete(_, true) => ("全部完成", I::CheckCheck, false),
        Command::Complete(_, false) => ("全部设为未完成", I::RotateCcw, false),
        Command::Migrate(_) => ("迁移附件", I::FolderInput, false),
        Command::RestoreBundle(..) if replace => ("覆盖恢复", I::Undo, true),
        Command::RestoreBundle(..) => ("合并备份", I::Undo, false),
        _ => ("继续", I::CircleAlert, false),
    }
}
fn table_surface(p: Ink) -> Div {
    col()
        .flex_1()
        .min_h_0()
        .mx(px(INSET))
        .mt(px(8.))
        .mb(px(INSET))
        .rounded(px(SURFACE_RADIUS))
        .overflow_hidden()
        .bg(rgb(p.paper))
}
impl Desk {
    pub fn rows(&self, rows: std::rc::Rc<Vec<usize>>, cx: &Cx) -> Div {
        let board = self.data.clone();
        let p = self.ink();
        let trash = self.page == Page::Trash;
        if rows.is_empty() {
            let filtered = !self.task_view.filter.query.is_empty()
                || (!trash && (self.only_files || self.hide_done || self.marker_filter.is_some()));
            if !trash && !filtered {
                return self.empty_tasks();
            }
            return self
                .empty(
                    if trash { I::Trash } else { I::List },
                    if filtered {
                        "没有符合条件的任务"
                    } else {
                        "回收站里没有任务"
                    },
                )
                .when(filtered, |d| {
                    d.child(
                        btn("clear-results", None, "清除筛选", Action::ClearFilters, cx)
                            .text_color(rgb(p.accent)),
                    )
                });
        }
        let head = row()
            .h(px(40.))
            .flex_shrink_0()
            .px_4()
            .gap_3()
            .child(
                label("任务名称", 12., p.dim)
                    .flex_1()
                    .when(!trash, |d| d.pl(px(40.))),
            )
            .child(label("截止日期", 12., p.dim).w(px(104.)))
            .child(label(if trash { "原状态" } else { "状态" }, 12., p.dim).w(px(128.)))
            .child(
                label(if trash { "操作" } else { "归属" }, 12., p.dim)
                    .when(trash, |d| d.pl(px(12.)))
                    .w(px(if trash { 190. } else { 116. })),
            );
        table_surface(p).child(head).child(
            uniform_list(
                "list-view",
                rows.len(),
                cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                    let room = f32::from(w.viewport_size().width) - s.rail_width(w);
                    // Outer margins, row padding and three column gaps match the header.
                    let name_width = room
                        - 2. * INSET
                        - 32.
                        - 36.
                        - 104.
                        - 128.
                        - if trash { 190. } else { 116. + 40. };
                    range
                        .map(|i| {
                            let t = &board.tasks[rows[i]];
                            let c = s.data.column(&t.col).ok();
                            let key = t.id.clone();
                            let (due, tint) = p.date(t);
                            let selected =
                                matches!(&s.panel,Some(Panel::Task(e)) if e.task.id==key);
                            let mut r = row()
                                .id(SharedString::from(key.clone()))
                                .w_full()
                                .h(px(if trash { 52. } else { 60. }))
                                .relative()
                                .px_4()
                                .gap_3()
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(if trash { 16. } else { 56. }))
                                        .right_0()
                                        .top_0()
                                        .h(px(1.))
                                        .bg(rgb(p.line)),
                                )
                                .when(selected, |d| d.bg(rgb(p.soft)))
                                .when(!selected, |d| s.highlight(d, t.id.clone(), p.hover, cx));
                            if !trash {
                                let id = key.clone();
                                r = s
                                    .file_target(r, key.clone(), cx)
                                    .tab_index(0)
                                    .focus_visible(move |d| d.bg(rgb(p.soft)))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.act(Action::Edit(id.clone()), w, cx)
                                    }))
                                    .active(move |d| d.bg(rgb(p.soft)))
                                    .child(s.task_toggle(t, cx));
                            }
                            r = r
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(3.))
                                        .child(
                                            row()
                                                .gap_2()
                                                .child(
                                                    label(
                                                        t.title.clone(),
                                                        14.,
                                                        if t.done { p.dim } else { p.text },
                                                    )
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .min_w_0()
                                                    .truncate()
                                                    .when(t.done, |d| d.line_through())
                                                    .id("list-title")
                                                    .map(|d| {
                                                        full_text(
                                                            d,
                                                            &t.title,
                                                            14.,
                                                            name_width
                                                                - if t.files.is_empty() {
                                                                    0.
                                                                } else {
                                                                    21.
                                                                },
                                                        )
                                                    }),
                                                )
                                                .when(!t.files.is_empty(), |d| {
                                                    d.child(icon(I::Paperclip, 13., p.dim))
                                                }),
                                        )
                                        .children(s.caption(t, name_width)),
                                )
                                .child(
                                    label(
                                        if t.due.is_empty() {
                                            "—".to_owned()
                                        } else {
                                            due
                                        },
                                        13.,
                                        tint,
                                    )
                                    .w(px(104.)),
                                )
                                .child(
                                    row()
                                        .gap_2()
                                        .w(px(128.))
                                        .when_some(c, |d, c| {
                                            d.child(lane_symbol(c, p)).child(full_text(
                                                label(c.name.clone(), 13., p.text)
                                                    .min_w_0()
                                                    .truncate()
                                                    .id("list-status"),
                                                &c.name,
                                                13.,
                                                100.,
                                            ))
                                        })
                                        .when(c.is_none(), |d| {
                                            d.child(label("原状态已删除", 12., p.dim))
                                        }),
                                );
                            let item = if trash {
                                r.child(
                                    row()
                                        .w(px(190.))
                                        .child(
                                            btn(
                                                "restore",
                                                Some(I::Undo),
                                                "恢复",
                                                c.or(s.data.settings.columns.first())
                                                    .map(|dest| {
                                                        Action::Confirm(
                                                            format!(
                                                                "将「{}」恢复至「{}」。",
                                                                t.title, dest.name
                                                            ),
                                                            Command::Restore(
                                                                key.clone(),
                                                                dest.id.clone(),
                                                            ),
                                                        )
                                                    })
                                                    .unwrap_or(Action::Lane(String::new())),
                                                cx,
                                            )
                                            .text_color(rgb(p.accent)),
                                        )
                                        .child(
                                            btn(
                                                "delete",
                                                Some(I::Trash),
                                                "彻底删除",
                                                Action::Confirm(
                                                    format!(
                                                        "「{}」和相关附件将被永久删除，无法撤销。",
                                                        t.title
                                                    ),
                                                    Command::Purge(key),
                                                ),
                                                cx,
                                            )
                                            .text_color(rgb(p.danger())),
                                        ),
                                )
                            } else {
                                let owner = if t.owner.is_empty() {
                                    "未指定".to_owned()
                                } else {
                                    s.data.owner_label(&t.owner)
                                };
                                r.child(full_text(
                                    label(owner.clone(), 13., p.dim)
                                        .w(px(116.))
                                        .truncate()
                                        .id("list-owner"),
                                    &owner,
                                    13.,
                                    116.,
                                ))
                            };
                            item.context_menu(menus::task(t.id.clone(), cx))
                                .into_any_element()
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .when(!trash, |list| list.track_scroll(self.board_view.table()))
            .flex_1()
            .w_full(),
        )
    }
    pub fn page_view(&self, w: &Window, cx: &Cx) -> Div {
        let q = self.task_view.filter.query.as_str();
        let p = self.ink();
        match self.page {
            Page::Board => self.board(w, cx),
            Page::Trash => self.rows(self.task_view.rows.clone(), cx),
            Page::Files => {
                let files = self.task_view.files.clone();
                let board = self.data.clone();
                if files.is_empty() {
                    return self.empty(
                        I::FolderOpen,
                        if q.is_empty() {
                            "任务中的附件会显示在这里"
                        } else {
                            "没有匹配的附件"
                        },
                    );
                }
                let root = self.data.blobs(&self.root);
                table_surface(p)
                    .child(
                        row()
                            .h(px(40.))
                            .flex_shrink_0()
                            .px_5()
                            .gap_3()
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .child(label("文件名", 12., p.dim).flex_1().pl(px(50.)))
                            .child(label("所属任务", 12., p.dim).w(relative(0.26)).pl(px(8.)))
                            .child(label("大小", 12., p.dim).w(px(90.)))
                            .child(label("操作", 12., p.dim).w(px(186.))),
                    )
                    .child(
                        uniform_list(
                            "files",
                            files.len(),
                            cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                                let inner = f32::from(w.viewport_size().width)
                                    - s.rail_width(w)
                                    - 2. * INSET
                                    - 40.;
                                let task_width = inner * 0.26;
                                let file_width = inner - task_width - 90. - 186. - 36. - 50.;
                                range
                                    .map(|i| {
                                        let (index, j) = files[i];
                                        let task = &board.tasks[index];
                                        let f = &task.files[j];
                                        let ready = root
                                            .join(&f.sha)
                                            .metadata()
                                            .is_ok_and(|m| m.len() == f.size);
                                        let size = if !ready {
                                            "等待同步".into()
                                        } else {
                                            file_size(f.size)
                                        };
                                        let fid = f.id.clone();
                                        row()
                                            .id(SharedString::from(fid.clone()))
                                            .map(|d| s.file_target(d, task.id.clone(), cx))
                                            .w_full()
                                            .h(px(56.))
                                            .px_5()
                                            .gap_3()
                                            .border_b_1()
                                            .border_color(rgb(p.line))
                                            .map(|d| {
                                                s.highlight(
                                                    d,
                                                    format!("file-{}", f.id),
                                                    p.hover,
                                                    cx,
                                                )
                                            })
                                            .child(
                                                row()
                                                    .id("file-name")
                                                    .tab_index(0)
                                                    .focus_visible(move |d| d.bg(rgb(p.soft)))
                                                    .on_key_down(cx.listener(
                                                        move |s, e: &KeyDownEvent, w, cx| {
                                                            if matches!(
                                                                e.keystroke.key.as_str(),
                                                                "space" | "enter"
                                                            ) {
                                                                cx.stop_propagation();
                                                                s.view_file(
                                                                    attachments::View::Open(i),
                                                                    w,
                                                                    cx,
                                                                )
                                                            }
                                                        },
                                                    ))
                                                    .rounded(px(8.))
                                                    .tooltip({
                                                        let hint = if text_span(&f.name, 14.)
                                                            > file_width
                                                        {
                                                            f.name.clone()
                                                        } else {
                                                            "快速查看".to_owned()
                                                        };
                                                        move |w, cx| {
                                                            Tooltip::new(hint.clone())
                                                                .max_w(px(360.))
                                                                .build(w, cx)
                                                        }
                                                    })
                                                    .active(|d| d.opacity(0.72))
                                                    .min_w_0()
                                                    .flex_1()
                                                    .gap_3()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |s, _, w, cx| {
                                                        s.act(
                                                            Action::Look(attachments::View::Open(
                                                                i,
                                                            )),
                                                            w,
                                                            cx,
                                                        )
                                                    }))
                                                    .child(attachments::Thumb::stored(&root, f, p))
                                                    .child(
                                                        label(f.name.clone(), 14., p.text)
                                                            .truncate(),
                                                    ),
                                            )
                                            .child(
                                                btn(
                                                    "source",
                                                    None,
                                                    "",
                                                    Action::Edit(task.id.clone()),
                                                    cx,
                                                )
                                                .w(relative(0.26))
                                                .min_w_0()
                                                .rounded(px(8.))
                                                .justify_start()
                                                .px(px(8.))
                                                .child(
                                                    label(task.title.clone(), 13., p.dim)
                                                        .min_w_0()
                                                        .flex_1()
                                                        .truncate(),
                                                )
                                                .map(|d| {
                                                    full_text(d, &task.title, 13., task_width - 16.)
                                                }),
                                            )
                                            .child(label(size, 12., p.dim).w(px(90.)))
                                            .child(
                                                row()
                                                    .w(px(186.))
                                                    .gap_2()
                                                    .child(
                                                        label(
                                                            format!("{} 版", f.history.len() + 1),
                                                            12.,
                                                            p.dim,
                                                        )
                                                        .flex_1()
                                                        .truncate(),
                                                    )
                                                    .child(
                                                        btn(
                                                            "download",
                                                            Some(I::Download),
                                                            "另存为",
                                                            Action::CopyFile(f.clone()),
                                                            cx,
                                                        )
                                                        .text_color(rgb(p.accent)),
                                                    )
                                                    .child(
                                                        Button::new("more-file")
                                                            .ghost()
                                                            .rounded(px(16.))
                                                            .size(px(32.))
                                                            .p_0()
                                                            .tooltip("文件操作")
                                                            .child(icon(I::Ellipsis, 16., p.dim))
                                                            .dropdown_menu_with_anchor(
                                                                Anchor::TopRight,
                                                                menus::attachment(f.id.clone(), cx),
                                                            ),
                                                    ),
                                            )
                                            .context_menu(menus::attachment(f.id.clone(), cx))
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .flex_1()
                        .w_full(),
                    )
            }
            Page::History => {
                let mut entries = col()
                    .id("history")
                    .overflow_y_scroll()
                    .flex_1()
                    .px(px(INSET))
                    .pt_2()
                    .pb(px(INSET))
                    .gap_1();
                let mut date = "";
                let today = store::now();
                for (at, msg) in &self.data.log {
                    if !q.is_empty() && !msg.to_lowercase().contains(q) && !at.contains(q) {
                        continue;
                    }
                    let day = at.get(..10).unwrap_or(at);
                    if day != date {
                        date = day;
                        entries = entries.child(
                            row()
                                .gap_3()
                                .h(px(40.))
                                .flex_shrink_0()
                                .child(
                                    label(
                                        if today.starts_with(date) {
                                            format!("今天   {date}")
                                        } else {
                                            date.to_owned()
                                        },
                                        14.,
                                        p.text,
                                    )
                                    .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(div().flex_1().h(px(1.)).bg(rgb(p.line))),
                        );
                    }
                    let (glyph, color) = if msg.contains("回收") || msg.contains("删除") {
                        (I::Trash, p.danger())
                    } else if msg.contains("完成") {
                        (I::CircleCheck, p.success())
                    } else if msg.contains("附件") {
                        (I::Paperclip, p.accent)
                    } else {
                        (I::Activity, p.accent)
                    };
                    entries = entries.child(
                        row()
                            .min_h(px(40.))
                            .py_1()
                            .flex_shrink_0()
                            .gap_3()
                            .child(
                                label(at.get(11..).unwrap_or("").to_owned(), 12., p.dim).w(px(67.)),
                            )
                            .child(
                                row()
                                    .size(px(26.))
                                    .rounded_full()
                                    .bg(rgb(p.paper))
                                    .justify_center()
                                    .child(icon(glyph, 14., color)),
                            )
                            .child(label(msg.clone(), 14., p.text).flex_1()),
                    );
                }
                if date.is_empty() {
                    self.empty(
                        I::Activity,
                        if q.is_empty() {
                            "还没有活动记录"
                        } else {
                            "没有匹配的记录"
                        },
                    )
                } else {
                    col().flex_1().min_h_0().child(entries)
                }
            }
            Page::Logs => self.logs_page(cx),
            Page::Settings => self.preferences(w, cx),
        }
    }
    fn preferences(&self, w: &Window, cx: &Cx) -> Div {
        let p = self.ink();
        let theme = |dark| {
            let ink = Ink::new(dark);
            let selected = p.dark == dark;
            let id = if dark { "深色" } else { "浅色" };
            row()
                .id(id)
                .gap_2()
                .p_2()
                .border_1()
                .rounded(px(13.))
                .bg(rgb(if selected { p.soft } else { p.paper }))
                .border_color(rgb(if selected { p.accent } else { p.line }))
                .when(!selected, |d| {
                    key_stop(d)
                        .cursor_pointer()
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .active(|d| d.opacity(0.72))
                        .on_click(cx.listener(|s, _, w, cx| s.act(Action::Theme, w, cx)))
                })
                .child(
                    row()
                        .w(px(62.))
                        .h(px(38.))
                        .rounded(px(4.))
                        .bg(rgb(ink.bg))
                        .overflow_hidden()
                        .border_1()
                        .border_color(rgb(ink.line))
                        .child(
                            div()
                                .w(px(12.))
                                .h(px(32.))
                                .ml(px(2.))
                                .rounded(px(3.))
                                .bg(rgb(ink.rail())),
                        )
                        .child(
                            col()
                                .gap(px(3.))
                                .flex_1()
                                .p_1()
                                .child(
                                    div()
                                        .h(px(4.))
                                        .w(px(20.))
                                        .rounded_full()
                                        .bg(rgb(ink.accent)),
                                )
                                .child(row().gap_1().children((0..2).map(|_| {
                                    div().h(px(18.)).flex_1().rounded(px(2.)).bg(rgb(ink.paper))
                                }))),
                        ),
                )
                .child(label(id, 13., p.text))
                .child(icon(
                    if selected { I::CircleCheck } else { I::Circle },
                    15.,
                    if selected { p.accent } else { p.dim },
                ))
        };
        let destination =
            |key: &'static str, glyph, tint, title: &'static str, info: String, action: Action| {
                row()
                    .id(key)
                    .map(key_stop)
                    .h(px(48.))
                    .rounded(px(11.))
                    .gap_3()
                    .px_2()
                    .cursor_pointer()
                    .map(|d| self.highlight(d, key.into(), p.hover, cx))
                    .active(move |d| d.bg(rgb(p.soft)))
                    .child(setting_glyph(glyph, tint))
                    .child(label(title, 14., p.text))
                    .child(gap())
                    .child(
                        label(info, 13., p.dim)
                            .min_w_0()
                            .max_w(relative(0.6))
                            .truncate(),
                    )
                    .child(icon(I::ChevronRight, 14., p.dim))
                    .on_click(cx.listener(move |s, _, w, cx| s.act(action.clone(), w, cx)))
            };
        col().flex_1().min_h_0().child(
            col()
                .id("preferences")
                .overflow_y_scroll()
                .flex_1()
                .items_center()
                .px(px(INSET))
                .pt_2()
                .pb(px(INSET))
                .child(
                    col()
                        .w_full()
                        .max_w(px(800.))
                        .gap_4()
                        .flex_shrink_0()
                        .child(
                            row()
                                .bg(rgb(p.paper))
                                .rounded(px(SURFACE_RADIUS))
                                .p_5()
                                .gap_3()
                                .child(self.avatar(52.))
                                .child(
                                    col()
                                        .gap_1()
                                        .min_w_0()
                                        .flex_1()
                                        .child(
                                            label(self.data.settings.name.clone(), 17., p.text)
                                                .pl_1()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate(),
                                        )
                                        .child(
                                            row().child(
                                                btn(
                                                    "avatar",
                                                    None,
                                                    "更换头像",
                                                    action(Op::Pick("avatar")),
                                                    cx,
                                                )
                                                .px_1()
                                                .h(px(24.))
                                                .text_color(rgb(p.accent)),
                                            ),
                                        ),
                                )
                                .child(label("昵称", 13., p.dim))
                                .child(div().w(px(194.)).child(Input::new(&self.profile)))
                                .child(
                                    btn("save-profile", None, "保存", Action::Profile, cx)
                                        .map(|d| tinted(d, p)),
                                ),
                        )
                        .child(
                            group("外观与操作", I::Settings, p)
                                .child(
                                    row()
                                        .gap_3()
                                        .child("窗口主题")
                                        .child(gap())
                                        .child(theme(false))
                                        .child(theme(true)),
                                )
                                .child(rule(p))
                                .child(self.settings_extra(w, cx))
                                .child(rule(p))
                                .child(destination(
                                    "show-shortcuts",
                                    I::Keyboard,
                                    p.accent,
                                    "快捷键说明",
                                    String::new(),
                                    Action::Kit(Op::Shortcuts),
                                )),
                        )
                        .child(
                            col()
                                .gap_2()
                                .child(
                                    label(self.space_label(), 13., p.dim)
                                        .pl_4()
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .child(
                                    col()
                                        .rounded(px(SURFACE_RADIUS))
                                        .bg(rgb(p.paper))
                                        .px_3()
                                        .py_2()
                                        .child(destination(
                                            "settings-maintenance",
                                            I::HardDrive,
                                            0x64748b,
                                            "数据维护",
                                            "备份与恢复、附件迁移和自动清理".to_owned(),
                                            Action::Nav(Page::Logs),
                                        ))
                                        .child(rule(p).ml(px(46.)).mr_2())
                                        .child(destination(
                                            "markers",
                                            I::Tag,
                                            0xe28312,
                                            "排序标识",
                                            format!("{} 个", self.data.settings.marks.len()),
                                            action(Op::Marker(None)),
                                        ))
                                        .child(rule(p).ml(px(46.)).mr_2())
                                        .child(destination(
                                            "show",
                                            I::FolderOpen,
                                            0x1385e5,
                                            "资料目录",
                                            self.root.to_string_lossy().into_owned(),
                                            Action::ShowData,
                                        )),
                                ),
                        ),
                ),
        )
    }
    pub(crate) fn pick_day(&mut self, day: String, w: &mut Window, cx: &mut Cx) {
        if let Some(Panel::Task(e)) = &mut self.panel
            && e.calendar_open
        {
            e.calendar_open = false;
            e.due.update(cx, |input, cx| input.set_value(day, w, cx));
            self.panel_focus.focus(w, cx);
            self.schedule_draft(cx);
            cx.notify();
        }
    }
    fn due_picker(&self, e: &Edit, cx: &Cx) -> impl IntoElement + use<> {
        use gpui_kit::component::{
            calendar::{Calendar, Date},
            popover::Popover,
        };
        let p = self.ink();
        let calendar = e.calendar.clone();
        let desk = cx.weak_entity();
        Popover::new("due-picker")
            .anchor(Anchor::TopRight)
            .trigger(
                Button::new("calendar")
                    .ghost()
                    .rounded_full()
                    .size(px(32.))
                    .p_0()
                    .child(icon(I::CalendarDays, 16., p.accent))
                    .tooltip("选择截止日期"),
            )
            .open(e.calendar_open)
            .on_open_change(cx.listener(|s, open: &bool, w, cx| {
                if let Some(Panel::Task(e)) = &mut s.panel {
                    e.calendar_open = *open;
                    if *open {
                        let day = read(&e.due, cx).parse().ok();
                        e.calendar.update(cx, |cal, cx| {
                            cal.set_date(Date::Single(day), w, cx);
                            cal.focus_handle.focus(w, cx);
                        });
                    }
                    cx.notify();
                }
            }))
            .content(move |_, _, _| {
                let today = jiff::Zoned::now().date();
                col()
                    .gap_1()
                    .child(Calendar::new(&calendar).small())
                    .child(rule(p))
                    .child(
                        row().justify_between().children(
                            [
                                ("今天", Some(today)),
                                ("明天", today.tomorrow().ok()),
                                ("清除", None),
                            ]
                            .into_iter()
                            .map(|(name, day)| {
                                let view = desk.clone();
                                Button::new(name)
                                    .ghost()
                                    .rounded_full()
                                    .child(label(
                                        name,
                                        13.,
                                        if day.is_some() { p.accent } else { p.dim },
                                    ))
                                    .on_click(move |_, w, cx| {
                                        let _ = view.update(cx, |s, cx| {
                                            s.pick_day(
                                                day.map(|d| d.to_string()).unwrap_or_default(),
                                                w,
                                                cx,
                                            )
                                        });
                                    })
                            }),
                        ),
                    )
            })
    }
    fn properties(&self, e: &Edit, w: &Window, cx: &Cx) -> Div {
        let p = self.ink();
        let field_surface = |focused: bool| {
            div().rounded(px(8.)).when(focused, |d| {
                d.bg(rgba((p.accent << 8) | if p.dark { 0x24 } else { 0x11 }))
            })
        };
        let t = &e.task;
        let setting = |glyph, name| {
            row()
                .h(px(40.))
                .gap_2()
                .px_3()
                .child(icon(glyph, 16., p.dim))
                .child(label(name, 13., p.dim).w(px(62.)))
        };
        let divider = || rule(p).ml(px(36.)).mr(px(12.));
        let options = &self.data.settings;
        let marks = std::iter::once((0, "无".to_string(), None))
            .chain(
                options
                    .marks
                    .iter()
                    .enumerate()
                    .map(|(n, name)| (n + 1, name.clone(), options.colors.get(n).copied())),
            )
            .collect();
        let owner = read(&e.owner, cx);
        let owners = std::iter::once((String::new(), "未指定".to_owned(), None))
            .chain(self.data.owners().into_iter().map(|(id, name)| {
                let name = if self.team_view {
                    format!("{name} · {}", id.chars().take(5).collect::<String>())
                } else {
                    name
                };
                (id, name, None)
            }))
            .collect();
        col()
            .bg(rgb(p.bg))
            .rounded(px(14.))
            .py_1()
            .child(setting(I::Columns3, "状态").child(gap()).child(status_menu(
                &options.columns,
                &t.col,
                p,
                cx,
                |s, id, w, cx| s.act(Action::SetCol(id), w, cx),
            )))
            .child(divider())
            .child(setting(I::Flag, "排序标识").child(gap()).child(choice_menu(
                "task-mark",
                marks,
                &t.mark,
                "无",
                p,
                cx,
                |s, n, w, cx| s.act(Action::Mark(n), w, cx),
            )))
            .child(divider())
            .child(setting(I::User, "归属").child(gap()).child(choice_menu(
                "task-owner",
                owners,
                &owner,
                &self.data.owner_label(&owner),
                p,
                cx,
                |s, id, w, cx| {
                    if let Some(Panel::Task(e)) = &s.panel {
                        e.owner.update(cx, |input, cx| input.set_value(id, w, cx));
                        s.schedule_draft(cx);
                        cx.notify();
                    }
                },
            )))
            .child(divider())
            .child(
                setting(I::Calendar, "截止日期")
                    .child(gap())
                    .child(
                        field_surface(e.due.focus_handle(cx).is_focused(w))
                            .w(px(105.))
                            .child(
                                Input::new(&e.due)
                                    .text_right()
                                    .appearance(false)
                                    .aria_label("截止日期，格式为年-月-日"),
                            ),
                    )
                    .child(self.due_picker(e, cx)),
            )
            .child(divider())
            .child(
                setting(I::Tag, "标签").child(
                    field_surface(e.tags.focus_handle(cx).is_focused(w))
                        .flex_1()
                        .min_w_0()
                        .child(
                            Input::new(&e.tags)
                                .appearance(false)
                                .text_right()
                                .aria_label("标签"),
                        ),
                ),
            )
    }
    fn editor(&self, e: &Edit, w: &Window, cx: &Cx) -> Div {
        use TaskPage::*;
        let p = self.ink();
        let t = &e.task;
        let tabs = [
            (Notes, "正文", 0),
            (Properties, "属性", 0),
            (Files, "附件", t.files.len() + e.paths.len()),
            (Checklist, "清单", t.checks.len()),
            (Comments, "讨论", t.comments.len()),
        ];
        let segments = row()
            .w_full()
            .flex_shrink_0()
            .p(px(3.))
            .h(px(36.))
            .rounded(px(11.))
            .bg(rgba(if p.dark { 0xffffff12 } else { 0x1515240e }))
            .children(tabs.into_iter().map(|(page, name, n)| {
                let selected = e.page == page;
                row()
                    .id(name)
                    .map(key_stop)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .justify_center()
                    .gap_1()
                    .rounded(px(8.))
                    .when(selected, |d| {
                        d.bg(rgb(if p.dark { 0x505055 } else { 0xffffff }))
                            .shadow_sm()
                    })
                    .when(!selected, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(rgba(if p.dark { 0xffffff10 } else { 0x11111a09 })))
                            .active(|d| d.opacity(0.65))
                    })
                    .child(
                        label(name, 13., if selected { p.text } else { p.dim }).font_weight(
                            if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            },
                        ),
                    )
                    .when(n != 0, |d| {
                        d.child(label(
                            if n > 99 {
                                "99+".to_owned()
                            } else {
                                n.to_string()
                            },
                            11.,
                            if selected { p.text } else { p.dim },
                        ))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(Panel::Task(edit)) = &mut s.panel
                            && edit.page != page
                        {
                            edit.calendar_open = false;
                            edit.page = page;
                            s.panel_focus.focus(w, cx);
                            cx.notify();
                        }
                    }))
            }));
        let caption = |text| label(text, 14., p.text).font_weight(FontWeight::SEMIBOLD);
        let field_surface = |focused: bool| {
            div().rounded(px(9.)).when(focused, |d| {
                d.bg(rgba((p.accent << 8) | if p.dark { 0x18 } else { 0x0c }))
            })
        };
        let head = col()
            .gap(px(10.))
            .flex_shrink_0()
            .child(
                row()
                    .gap_1()
                    .child(
                        btn("done", None, "", Action::Notes, cx)
                            .group("task-toggle")
                            .size(px(28.))
                            .hover(|s| s.bg(rgba(0)))
                            .px_0()
                            .rounded_full()
                            .child(task_circle(
                                t.done,
                                20.,
                                self.data.column(&t.col).map_or(p.dim, |c| p.mark(c.color)),
                                p,
                            )),
                    )
                    .child(
                        field_surface(e.title.focus_handle(cx).is_focused(w))
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                Input::new(&e.title)
                                    .appearance(false)
                                    .large()
                                    .aria_label("任务标题"),
                            ),
                    ),
            )
            .child(segments);
        let page = match e.page {
            Notes => {
                let active = e.notes.focus_handle(cx).is_focused(w);
                col()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(14.))
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(if active {
                        rgba((p.accent << 8) | 0x72)
                    } else {
                        rgba(0)
                    })
                    .p(px(8.))
                    .child(
                        Textarea::new(&e.notes)
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .appearance(false)
                            .h(relative(1.))
                            .aria_label("任务详情正文"),
                    )
            }
            Properties => self.properties(e, w, cx),
            Files => col()
                .gap_2()
                .child(
                    row()
                        .gap_2()
                        .child(icon(I::Paperclip, 16., p.accent))
                        .child(caption("附件"))
                        .child(gap())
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
                            btn("attach", None, "添加文件…", Action::Attach, cx)
                                .text_color(rgb(p.accent)),
                        ),
                )
                .children(
                    t.files
                        .iter()
                        .map(|f| f.name.clone())
                        .chain(e.paths.iter().map(|p| {
                            p.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        }))
                        .enumerate()
                        .map(|(i, name)| {
                            row()
                                .id(("file", i))
                                .gap_2()
                                .child(
                                    row()
                                        .id("peek-task-file")
                                        .tab_index(0)
                                        .focus_visible(move |d| d.bg(rgb(p.soft)))
                                        .on_key_down(cx.listener(
                                            move |s, e: &KeyDownEvent, w, cx| {
                                                if matches!(
                                                    e.keystroke.key.as_str(),
                                                    "space" | "enter"
                                                ) {
                                                    cx.stop_propagation();
                                                    s.view_file(attachments::View::Open(i), w, cx)
                                                }
                                            },
                                        ))
                                        .gap_2()
                                        .flex_1()
                                        .min_w_0()
                                        .rounded(px(8.))
                                        .cursor_pointer()
                                        .hover(move |d| d.bg(rgb(p.hover)))
                                        .active(|d| d.opacity(0.72))
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            s.view_file(attachments::View::Open(i), w, cx)
                                        }))
                                        .child(if let Some(f) = t.files.get(i) {
                                            attachments::Thumb::stored(
                                                &self.data.blobs(&self.root),
                                                f,
                                                p,
                                            )
                                        } else {
                                            attachments::Thumb::pending(
                                                &e.paths[i - t.files.len()],
                                                p,
                                            )
                                        })
                                        .child(full_text(
                                            label(name.clone(), 13., p.text)
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .id("attached-name"),
                                            &name,
                                            13.,
                                            232.,
                                        )),
                                )
                                .when(i < t.files.len(), |d| {
                                    d.child(btn(
                                        "history",
                                        None,
                                        "版本",
                                        action(Op::Versions(t.files[i].id.clone())),
                                        cx,
                                    ))
                                    .child(btn(
                                        "download",
                                        Some(I::Download),
                                        "",
                                        Action::CopyFile(t.files[i].clone()),
                                        cx,
                                    ))
                                })
                                .child(
                                    btn("rm", Some(I::X), "", Action::RemoveFile(i), cx)
                                        .text_color(rgb(p.dim)),
                                )
                        }),
                )
                .when(t.files.is_empty() && e.paths.is_empty(), |d| {
                    d.child(
                        col()
                            .items_center()
                            .gap_2()
                            .py_8()
                            .child(icon(I::Paperclip, 28., p.dim))
                            .child(label("暂无附件", 13., p.dim)),
                    )
                }),
            Checklist => {
                col()
                    .gap_2()
                    .children(t.checks.iter().enumerate().map(|(i, (text, done))| {
                        row()
                            .id(("check", i))
                            .child(
                                btn("tick", None, "", Action::Tick(i), cx)
                                    .size(px(32.))
                                    .group("task-toggle")
                                    .child(task_circle(*done, 16., p.dim, p)),
                            )
                            .child(
                                label(text.clone(), 13., p.text)
                                    .flex_1()
                                    .when(*done, |d| d.line_through()),
                            )
                            .child(
                                btn("rm", Some(I::X), "", Action::RemoveCheck(i), cx)
                                    .text_color(rgb(p.dim)),
                            )
                    }))
            }
            Comments => col()
                .gap_2()
                .when(t.comments.is_empty(), |d| {
                    d.child(
                        col()
                            .items_center()
                            .gap_2()
                            .py_8()
                            .child(icon(I::MessageSquare, 28., p.dim))
                            .child(label("暂无讨论", 13., p.dim)),
                    )
                })
                .children(t.comments.iter().enumerate().map(|(i, (name, at, msg))| {
                    col()
                        .gap_1()
                        .bg(rgb(p.bg))
                        .p_3()
                        .rounded_lg()
                        .child(
                            row()
                                .child(
                                    label(format!("{name}   {at}"), 12., p.dim)
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                )
                                .child(btn(
                                    format!("comment-{i}"),
                                    Some(I::X),
                                    "",
                                    Action::RemoveComment(i),
                                    cx,
                                )),
                        )
                        .child(msg.clone())
                })),
        };
        let pane = col().gap_3().min_h_0().h_full().child(head);
        if e.page == Notes {
            pane.child(page)
        } else {
            let pane = pane
                .when(e.page == Checklist, |d| {
                    d.child(
                        row()
                            .flex_shrink_0()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&e.checklist)))
                            .child(tinted(
                                btn("add-check", Some(I::Plus), "", Action::Check, cx),
                                p,
                            )),
                    )
                })
                .when(e.page == Checklist && !t.checks.is_empty(), |d| {
                    d.child(label(
                        format!(
                            "已完成 {} / {}",
                            t.checks.iter().filter(|item| item.1).count(),
                            t.checks.len()
                        ),
                        12.,
                        p.dim,
                    ))
                });
            pane.child(
                div()
                    .id(("task-section", e.page as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(page),
            )
            .when(e.page == Comments, |d| {
                d.child(
                    row()
                        .gap_2()
                        .flex_shrink_0()
                        .child(div().flex_1().child(Input::new(&e.comment)))
                        .child(tinted(
                            btn("comment", Some(I::Send), "", Action::Comment, cx),
                            p,
                        )),
                )
            })
        }
    }

    pub fn drawer(&self, panel: &Panel, w: &Window, cx: &Cx, behind: bool) -> Stateful<Div> {
        let p = self.ink();
        let height = f32::from(w.viewport_size().height);
        let body_limit = height - if self.error.is_empty() { 126. } else { 218. };
        let (importing, review) = match panel {
            Panel::Utility(Utility::Mapping(sheet, _)) => (Some(sheet.as_ref()), None),
            Panel::Utility(Utility::Preview(sheet, result, _)) => {
                (Some(sheet.as_ref()), Some(result))
            }
            _ => (None, None),
        };
        let preview = review.is_some();
        let compact_import = body_limit < 554. && importing.is_some();
        let wizard_limit = body_limit - if compact_import { 44. } else { 60. };
        let (title, body) = match panel {
            Panel::TeamConfirm(_, _, msg) => ("确认操作", col().gap_3().child(msg.clone())),
            Panel::Utility(u) => self.utility_body(u, wizard_limit, compact_import, cx),
            Panel::CloseMode => (
                "关闭窗口时怎么处理？",
                col().child("以后可以在设置中更改此选项。"),
            ),
            Panel::Task(e) => (
                if e.task.rev == 0 {
                    "新建任务"
                } else {
                    "任务详情"
                },
                self.editor(e, w, cx),
            ),
            Panel::Import(_, f) => (
                "批量添加",
                col()
                    .gap_3()
                    .child("每行一条任务，自动跳过本状态内的重复标题。")
                    .child(Textarea::new(f)),
            ),
            Panel::Discard(quit) => (
                "有尚未保存的修改",
                col().gap_3().child(if *quit {
                    "退出后会丢失本次修改。已保存的内容会保留。"
                } else {
                    "本次修改会丢失。已保存的内容会保留。"
                }),
            ),
            Panel::Confirm(msg, _) => ("确认操作", col().gap_3().child(msg.clone())),
            Panel::Lane(c, f) => {
                let existing = self.data.column(&c.id).is_ok();
                let id = &c.id;
                let bulk =
                    |key: &'static str, glyph, title: &'static str, enabled, message, command| {
                        if enabled {
                            btn(
                                key,
                                Some(glyph),
                                title,
                                Action::Confirm(message, command),
                                cx,
                            )
                            .justify_start()
                            .rounded(px(10.))
                            .h(px(34.))
                            .into_any_element()
                        } else {
                            row()
                                .h(px(34.))
                                .px_3()
                                .gap(px(6.))
                                .text_size(px(13.))
                                .text_color(rgb(p.dim))
                                .opacity(0.58)
                                .child(icon(glyph, 16., p.dim))
                                .child(title)
                                .into_any_element()
                        }
                    };
                let (count, done) = self
                    .task_view
                    .lanes
                    .get(id)
                    .map_or((0, 0), |lane| (lane.count, lane.done));
                (
                    if existing {
                        "管理状态"
                    } else {
                        "新增状态"
                    },
                    col()
                        .gap_4()
                        .child(
                            row()
                                .gap_3()
                                .p_3()
                                .rounded(px(14.))
                                .bg(rgb(p.bg))
                                .child(state_emblem(c, p, 26.))
                                .child(
                                    label(
                                        if read(f, cx).is_empty() {
                                            "新状态".into()
                                        } else {
                                            read(f, cx)
                                        },
                                        17.,
                                        p.text,
                                    )
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .min_w_0()
                                    .flex_1()
                                    .truncate(),
                                )
                                .child(
                                    label(if c.done { "默认完成" } else { "预览" }, 12., p.dim)
                                        .flex_shrink_0(),
                                ),
                        )
                        .child(
                            row()
                                .gap_3()
                                .child(label("名称", 13., p.dim).w(px(54.)))
                                .child(div().flex_1().child(Input::new(f))),
                        )
                        .child(
                            row()
                                .gap_2()
                                .child(label("颜色", 13., p.dim).w(px(58.)))
                                .children(
                                    [
                                        0x8290ab, 0x5069ed, 0x1ba883, 0xf09e34, 0xe9556b, 0x9755df,
                                        0x239ec3,
                                    ]
                                    .into_iter()
                                    .map(|color| {
                                        swatch(
                                            color,
                                            c.color == color,
                                            Action::SetColor(color),
                                            32.,
                                            cx,
                                        )
                                    }),
                                ),
                        )
                        .child(
                            row()
                                .child("新建或移入时标为已完成")
                                .child(gap())
                                .child(switch("default", "", c.done, Action::DefaultDone, cx)),
                        )
                        .when(existing, |d| {
                            d.child(div().h(px(1.)).bg(rgb(p.line)))
                                .child(
                                    row()
                                        .gap_2()
                                        .child(
                                            label("批量操作", 14., p.text)
                                                .font_weight(FontWeight::SEMIBOLD),
                                        )
                                        .child(gap())
                                        .child(label(
                                            format!("共 {count} 项，已完成 {done} 项"),
                                            12.,
                                            p.dim,
                                        )),
                                )
                                .child(
                                    row()
                                        .gap_2()
                                        .child(
                                            btn(
                                                "asc",
                                                Some(I::ArrowUp),
                                                "正序整理",
                                                Action::Run(Command::Sort(id.clone(), false)),
                                                cx,
                                            )
                                            .bg(rgb(p.bg)),
                                        )
                                        .child(
                                            btn(
                                                "desc",
                                                Some(I::ArrowDown),
                                                "倒序整理",
                                                Action::Run(Command::Sort(id.clone(), true)),
                                                cx,
                                            )
                                            .bg(rgb(p.bg)),
                                        ),
                                )
                                .child(
                                    btn(
                                        "bulk",
                                        Some(I::List),
                                        "批量粘贴任务",
                                        Action::Import(id.clone()),
                                        cx,
                                    )
                                    .justify_start(),
                                )
                                .child(bulk(
                                    "complete",
                                    I::CheckCheck,
                                    "全部完成",
                                    count > done,
                                    format!("「{}」中的 {count} 条任务将全部标为完成。", c.name),
                                    Command::Complete(id.clone(), true),
                                ))
                                .child(bulk(
                                    "reopen",
                                    I::RotateCcw,
                                    "全部设为未完成",
                                    done > 0,
                                    format!("「{}」中的 {count} 条任务将全部设为未完成。", c.name),
                                    Command::Complete(id.clone(), false),
                                ))
                                .child(bulk(
                                    "recycle",
                                    I::Trash,
                                    "回收已完成任务",
                                    done > 0,
                                    format!("「{}」中的 {done} 条已完成任务将移入回收站。", c.name),
                                    Command::RecycleDone(id.clone()),
                                ))
                                .child(div().h(px(1.)).bg(rgb(p.line)))
                                .child(
                                    row().child(
                                        Button::new("remove-lane")
                                            .ghost()
                                            .rounded(px(16.))
                                            .pl(px(12.))
                                            .pr(px(9.))
                                            .child(
                                                row()
                                                    .gap(px(6.))
                                                    .child(icon(I::Trash, 16., p.danger()))
                                                    .child(label("删除状态…", 13., p.danger()))
                                                    .child(icon(I::ChevronDown, 14., p.dim)),
                                            )
                                            .dropdown_menu_with_anchor(
                                                Anchor::BottomLeft,
                                                menus::remove_lane(cx, id.clone()),
                                            ),
                                    ),
                                )
                        }),
                )
            }
        };
        let t = if behind {
            1.
        } else {
            (self.panel_at.elapsed().as_secs_f32() / 0.22).min(1.)
        };
        if t < 1. {
            w.request_animation_frame();
        }
        let modal = matches!(
            panel,
            Panel::Discard(_) | Panel::Confirm(..) | Panel::CloseMode | Panel::TeamConfirm(..)
        );
        let secondary = self.secondary.is_some() && !modal;
        let available = f32::from(w.viewport_size().width);
        let task = matches!(panel, Panel::Task(_));
        let restore = matches!(panel, Panel::Utility(Utility::Restore(..)));
        let width = if modal {
            (available - 40.).min(384.)
        } else if secondary {
            available
        } else if matches!(panel, Panel::Utility(Utility::Shortcuts)) {
            (available - 48.).min(650.)
        } else if importing.is_some() {
            (available - 48.).min(838.)
        } else if restore {
            (available - 80.).min(796.)
        } else if task {
            (available * 0.45).clamp(458., 544.)
        } else {
            (available - 80.).min(530.)
        };
        let pictogram = match panel {
            Panel::Task(e) if e.task.rev == 0 => I::Plus,
            Panel::Task(_) => I::FileText,
            Panel::Lane(..) => I::Columns3,
            Panel::Import(..) | Panel::Utility(Utility::Mapping(..) | Utility::Preview(..)) => {
                I::Download
            }
            Panel::Utility(Utility::Shortcuts) => I::Keyboard,
            Panel::Utility(Utility::Team) => I::Layers,
            Panel::Utility(Utility::Version(..)) => I::Paperclip,
            Panel::Utility(Utility::Paste(..)) => I::Clipboard,
            Panel::Utility(Utility::Markers(_)) => I::Tag,
            Panel::Utility(Utility::Trash) => I::Trash,
            Panel::CloseMode => I::PanelTop,
            Panel::Utility(Utility::Restore(..)) => I::Undo,
            _ => I::CircleAlert,
        };
        let mut footer = row()
            .gap_2()
            .flex_shrink_0()
            .px_5()
            .h(px(if modal { 72. } else { 60. }))
            .when(!modal, |d| d.border_t_1().border_color(rgb(p.line)));
        if let Panel::Task(e) = panel
            && e.task.rev > 0
        {
            footer = footer
                .child(
                    btn(
                        "trash",
                        Some(I::Trash),
                        "",
                        Action::Confirm(
                            if self.dirty(cx) {
                                "未保存的修改会丢失。已保存的任务可从回收站恢复。".into()
                            } else {
                                format!("「{}」可从回收站恢复。", e.task.title)
                            },
                            Command::Trash(e.task.id.clone()),
                        ),
                        cx,
                    )
                    .text_color(rgb(p.dim)),
                )
                .child(btn(
                    "duplicate",
                    Some(I::Copy),
                    "",
                    Action::Run(Command::Copy(e.task.id.clone())),
                    cx,
                ));
        }
        let discard = matches!(panel, Panel::Discard(_));
        let confirm = matches!(panel, Panel::Confirm(..) | Panel::TeamConfirm(..));
        let replace = matches!(self.previous.as_ref(),Some(Panel::Utility(Utility::Restore(plan,..))) if plan.mode=="replace");
        let (verb, alert_glyph, destructive) = match panel {
            Panel::Confirm(_, cmd) => confirmation(cmd, replace),
            Panel::TeamConfirm(cmd, ..) => match cmd.as_str() {
                "team.leave" => ("退出团队", I::LogOut, true),
                "updates.install" => ("安装更新", I::Download, false),
                "team.revoke" => ("撤销授权", I::UserMinus, true),
                "team.rotate_key" => ("轮换密钥", I::KeyRound, false),
                _ => ("继续", I::CircleAlert, false),
            },
            Panel::Discard(true) => ("放弃修改并退出", I::PencilLine, true),
            Panel::Discard(false) => ("放弃修改", I::PencilLine, true),
            _ => ("确认", pictogram, false),
        };
        footer = footer
            .when(!modal, |d| d.child(gap()))
            .when(modal, |d| d.justify_center().gap_3())
            .child(
                button_if(
                    "cancel",
                    None,
                    if discard { "继续编辑" } else { "取消" },
                    Action::Cancel,
                    !self.pending,
                    cx,
                )
                .when(!self.pending, |d| secondary_button(d, p))
                .when(self.pending, |d| d.bg(rgb(p.line)))
                .min_w(px(if modal { 112. } else { 72. }))
                .px_4(),
            )
            .child(
                button_if(
                    "save",
                    None,
                    if self.pending {
                        "处理中…"
                    } else if confirm || discard {
                        verb
                    } else if matches!(panel, Panel::Import(..)) {
                        "添加任务"
                    } else if matches!(panel,Panel::Task(e) if e.task.rev==0) {
                        "创建"
                    } else {
                        "保存"
                    },
                    if discard {
                        Action::Discard
                    } else {
                        Action::Save
                    },
                    !self.pending,
                    cx,
                )
                .when(!self.pending, |d| prominent(d, p, destructive))
                .min_w(px(if modal { 112. } else { 72. }))
                .when(self.pending, |d| {
                    d.bg(rgb(p.line)).text_color(rgb(p.dim)).opacity(1.)
                })
                .px_5(),
            );
        let eased = ease(t);
        let close_mode = matches!(panel, Panel::CloseMode);
        let floating = !secondary && !modal;
        let new_task = matches!(panel,Panel::Task(e) if e.task.rev == 0);
        let center = floating && !task;
        let radius = platform::frame_radius(w);
        let card_radius = if modal { 24. } else { 20. };
        let scrim = match (p.dark, modal) {
            (true, true) => 0x0000006b,
            (true, false) => 0x0000004a,
            (false, true) => 0x11121b4d,
            (false, false) => 0x17192b26,
        };
        let standalone = matches!(panel, Panel::Utility(_));
        let markers = matches!(panel, Panel::Utility(Utility::Markers(_)));
        let wizard = importing.is_some() || markers || restore;
        let alert_title = if confirm {
            format!("{verb}？")
        } else {
            title.to_owned()
        };
        let alert_color = if destructive { p.danger() } else { p.accent };
        let card = col()
            .id("sheet")
            .occlude()
            .w(px(width))
            .min_h_0()
            .bg(rgb(if secondary { p.paper } else { p.elevated() }))
            .when(!secondary, |d| {
                d.rounded(px(card_radius))
                    .shadow(p.shadow(modal || center))
                    .border_1()
                    .border_color(rgba(if p.dark { 0xffffff20 } else { 0x0000000f }))
                    .opacity((t * 1.6).min(1.))
            })
            .when(secondary, |d| d.h_full().rounded_b(px(radius)))
            .when(task && floating && !new_task, |d| {
                d.absolute()
                    .top(px(CAPTION))
                    .bottom(px(INSET))
                    .right(px(INSET - 24. * (1. - eased)))
            })
            .when(new_task && floating, |d| {
                d.h(px((height - 2. * INSET).min(704.)))
                    .mt(px(16. * (1. - eased)))
            })
            .when(center, |d| {
                d.max_h(px(height - 60.)).mt(px(32. * (1. - eased)))
            })
            .when(modal, |d| {
                d.max_h(px(height - 48.)).mt(px(22. * (1. - eased))).child(
                    col()
                        .relative()
                        .items_center()
                        .gap_3()
                        .pt_6()
                        .px_6()
                        .flex_shrink_0()
                        .child(
                            row()
                                .size(px(48.))
                                .rounded_full()
                                .justify_center()
                                .bg(rgba((alert_color << 8) | 0x1d))
                                .child(icon(alert_glyph, 24., alert_color)),
                        )
                        .child(label(alert_title, 17., p.text).text_center().line_height(px(23.)).font_weight(FontWeight::SEMIBOLD))
                        .when(close_mode, |d| {
                            d.child(
                                btn("close-panel", Some(I::X), "", Action::Cancel, cx)
                                    .absolute()
                                    .right_3()
                                    .top_3()
                                    .text_color(rgb(p.dim)),
                            )
                        }),
                )
            })
            .when(floating, |d| {
                d.child(
                    row()
                        .h(px(if compact_import { 48. } else { 56. }))
                        .px_5()
                        .gap_2()
                        .flex_shrink_0()
                        .when(task, |d| {
                            d.child(task_heading(title, self.space_label(), self.dirty(cx), p))
                        })
                        .when(!task, |d| {
                            d.child(row().size(px(30.)).justify_center().rounded(px(10.)).flex_shrink_0()
                                .bg(rgba((p.accent<<8)|if p.dark {0x21}else{0x14})).child(icon(pictogram,18.,p.accent))).child(
                                label(title, 17., p.text)
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                        })
                        .when_some(importing, |r, sheet| {
                            let name = import_panel::source_name(sheet);
                            r.child(div().w(px(1.)).h(px(13.)).bg(rgb(p.line)))
                                .child(full_text(
                                    label(name.clone(), 13., p.dim).truncate().max_w(px(310.)).id("import-file"),
                                    &name, 13., 310.,
                                ))
                        })
                        .child(gap())
                        .when(importing.is_some(), |d| d.child(import_panel::progress(preview, p)))
                        .when(standalone && !wizard, |d| {
                            d.child(
                                btn("close-panel", Some(I::X), "", Action::Cancel, cx)
                                    .bg(rgb(p.bg))
                                    .text_color(rgb(p.dim)),
                            )
                        }),
                )
            })
            .when(!behind && !self.error.is_empty(), |d| {
                d.child(
                    row()
                        .mx_5()
                        .my_1()
                        .pl_3()
                        .pr_1()
                        .py_1()
                        .gap_2()
                        .flex_shrink_0()
                        .rounded(px(13.))
                        .bg(rgba((p.danger() << 8) | 0x16))
                        .child(icon(I::CircleAlert, 16., p.danger()))
                        .child(
                            div()
                                .id("sheet-error")
                                .min_w_0()
                                .flex_1()
                                .max_h(px(84.))
                                .overflow_y_scroll()
                                .child(label(self.error.clone(), 13., p.text)),
                        )
                        .child(
                            btn("dismiss", Some(I::X), "", Action::ClearError, cx)
                                .text_color(rgb(p.dim))
                                .tooltip(|w, cx| Tooltip::new("关闭提示").build(w, cx)),
                        ),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("edit-scroll-{title}-{preview}")))
                    .when(task, |d| d.flex().flex_col().overflow_hidden())
                    .when(!task, |d| d.overflow_y_scroll())
                    .min_h_0()
                    .when(!center && !modal, |d| d.flex_1())
                    .when(center, |d| {
                        d.max_h(px((if wizard { wizard_limit } else { body_limit }).max(80.)))
                    })
                    .when(modal, |d| {
                        d.max_h(px((height - 254.).clamp(68., 240.)))
                            .text_center()
                        .text_size(px(13.)).line_height(px(20.))
                            .text_color(rgb(p.dim))
                    })
                    .px(px(if modal { 24. } else { 20. }))
                    .pt(px(if task && floating || importing.is_some() { 0. } else { 8. }))
                    .pb(px(if modal { 0. } else { 16. }))
                    .child(body),
            )
            .when(close_mode, |d| {
                d.child(
                    row()
                        .gap_2()
                        .justify_center()
                        .h(px(72.))
                        .child(
                            btn("exit", None, "退出同页", Action::CloseMode(false), cx)
                                .map(|d| secondary_button(d, p))
                                .min_w(px(112.))
                                .px_4(),
                        )
                        .child(prominent(
                            btn("keep", None, "收起到托盘", Action::CloseMode(true), cx)
                                .min_w(px(112.))
                                .px_4(),
                            p,
                            false,
                        )),
                )
            })
            .when(markers || restore, |d| {
                let replace=matches!(panel,Panel::Utility(Utility::Restore(plan,..)) if plan.mode=="replace");
                let verb=if markers {"保存"}else if replace {"覆盖恢复"}else{"合并备份"};
                d.child(row().gap_2().h(px(60.)).flex_shrink_0().px_5().border_t_1().border_color(rgb(p.line))
                    .when(markers,|r|r.child(btn("add-marker",Some(I::Plus),"添加标识",action(Op::Marker(Some(0))),cx).text_color(rgb(p.accent))))
                    .child(gap())
                    .child(secondary_button(btn("utility-cancel",None,"取消",Action::Cancel,cx).min_w(px(72.)),p))
                    .child(button_if("utility-apply",None,verb,action(Op::Confirm),!self.pending,cx)
                        .when(!self.pending,|v|prominent(v,p,replace)).min_w(px(72.)).px_4()))
            })
            .when_some(importing, |d, sheet| {
                d.child(import_panel::footer(sheet, review, compact_import, self.pending, p, cx))
            })
            .when(!close_mode && !standalone, |d| d.child(footer));
        div()
            .id(if modal { "alert-layer" } else { "sheet-layer" })
            .absolute()
            .inset_0()
            .when(secondary, |d| d.top(px(DETAIL_CAPTION)))
            .occlude()
            .flex()
            .justify_center()
            .items_center()
            .when(!secondary, |d| {
                d.child(
                    div()
                        .id("mask")
                        .absolute()
                        .inset_0()
                        .rounded(px(radius))
                        .bg(rgba(scrim))
                        .opacity(eased)
                        .on_click(cx.listener(|s, _, w, cx| s.act(Action::Cancel, w, cx))),
                )
            })
            .child(if behind {
                card.into_any_element()
            } else {
                card.tab_group()
                    .focus_trap("active-sheet", &self.panel_focus)
                    .into_any_element()
            })
    }
}

#[cfg(test)]
mod feedback_tests {
    use super::{Command, confirmation, feedback_duration};

    #[test]
    fn only_replace_uses_destructive_restore() {
        let command = Command::RestoreBundle(
            Box::default(),
            Default::default(),
            String::new(),
            String::new(),
        );
        let (label, _, destructive) = confirmation(&command, true);
        assert_eq!((label, destructive), ("覆盖恢复", true));
        let (label, _, destructive) = confirmation(&command, false);
        assert_eq!((label, destructive), ("合并备份", false));
        assert!(confirmation(&Command::Purge("task".into()), false).2);
        assert!(!confirmation(&Command::Restore("task".into(), "lane".into()), false).2);
    }

    #[test]
    fn reading_time_is_bounded_and_uses_characters() {
        assert_eq!(feedback_duration("已保存", true).as_millis(), 2000);
        assert_eq!(feedback_duration("请先保存", false).as_millis(), 3200);
        assert_eq!(feedback_duration(&"字".repeat(40), true).as_millis(), 4400);
        assert_eq!(
            feedback_duration(&"字".repeat(200), false).as_millis(),
            8200
        );
    }
}
