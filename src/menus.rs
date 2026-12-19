use super::*;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

fn glyph(name: I) -> gpui_kit::component::Icon {
    gpui_kit::component::Icon::empty().path(name.path())
}

fn entry(
    desk: &WeakEntity<Desk>,
    title: impl Into<SharedString>,
    command: Action,
) -> PopupMenuItem {
    let symbol = match &command {
        Action::Edit(_) => Some(I::FileText),
        Action::CopyText(_) => Some(I::Clipboard),
        Action::Run(Command::Toggle(_)) => Some(I::CircleCheck),
        Action::Run(Command::Copy(_)) => Some(I::Copy),
        Action::Lane(id) => Some(if id.is_empty() {
            I::Columns3
        } else {
            I::Settings
        }),
        Action::New(_) => Some(I::Plus),
        Action::Confirm(_, Command::Trash(_) | Command::Purge(_)) => Some(I::Trash),
        Action::Confirm(_, Command::Restore(..)) => Some(I::Undo),
        Action::Kit(Op::Pick("table")) => Some(I::Download),
        Action::Kit(Op::Versions(_)) => Some(I::Layers),
        Action::Kit(Op::File(_, op, _)) => Some(match *op {
            "open" => I::ExternalLink,
            "save" => I::Download,
            _ => I::FolderOpen,
        }),
        _ => None,
    };
    let desk = desk.clone();
    let item = PopupMenuItem::new(title);
    let item = if let Some(icon) = symbol {
        item.icon(glyph(icon))
    } else {
        item
    };
    item.on_click(move |_, w, cx| {
        let desk = desk.clone();
        let command = command.clone();
        w.defer(cx, move |w, cx| {
            let _ = desk.update(cx, |s, cx| {
                if s.panel.is_none() || matches!((&s.panel,&command),(Some(Panel::Lane(col,_)),Action::Confirm(_,Command::RemoveColumn(id,_))) if &col.id==id) {
                    s.act(command, w, cx);
                }
            });
        });
    })
}

pub fn columns(
    cx: &Cx,
    visible: std::ops::Range<usize>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
    let desk = cx.weak_entity();
    move |mut menu, _, cx| {
        let Some(entity) = desk.upgrade() else {
            return menu;
        };
        menu = menu
            .scrollable(true)
            .min_w(px(196.))
            .max_w(px(400.))
            .max_h(px(350.));
        for (i, c) in entity.read(cx).data.settings.columns.iter().enumerate() {
            menu = menu.item(
                entry(
                    &desk,
                    format!("{}    {}", i + 1, c.name),
                    Action::ShowColumn(c.id.clone()),
                )
                .checked(visible.contains(&i)),
            );
        }
        menu
    }
}

pub fn filters(
    cx: &Cx,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
    let desk = cx.weak_entity();
    move |menu, w, cx| {
        let Some(entity) = desk.upgrade() else {
            return menu;
        };
        let s = entity.read(cx);
        let options = [
            (None, "全部标识".to_string()),
            (Some(String::new()), "无标识".to_string()),
        ]
        .into_iter()
        .chain(
            s.data
                .markers()
                .into_iter()
                .map(|(k, name, _)| (Some(k), name)),
        )
        .collect::<Vec<_>>();
        let selected = s.marker_filter.clone();
        let title = options
            .iter()
            .find(|(k, _)| *k == selected && k.is_some())
            .map_or("按标识筛选".to_string(), |(_, name)| {
                format!("标识 · {name}")
            });
        let source = desk.clone();
        menu.item(entry(&desk, "隐藏已完成", Action::Mode).checked(s.hide_done))
            .item(entry(&desk, "仅看有附件的任务", Action::OnlyFiles).checked(s.only_files))
            .submenu(title, w, cx, move |mut menu, _, _| {
                menu = menu.scrollable(true).max_w(px(332.)).max_h(px(330.));
                for (k, name) in &options {
                    menu = menu.item(
                        entry(&source, name.clone(), Action::FilterBy(k.clone()))
                            .checked(*k == selected),
                    );
                }
                menu
            })
            .separator()
            .item(entry(&desk, "清除筛选和搜索", Action::ClearFilters))
    }
}

pub fn remove_lane(
    cx: &Cx,
    id: Id,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
    let desk = cx.weak_entity();
    move |mut menu, _, cx| {
        let Some(entity) = desk.upgrade() else {
            return menu;
        };
        menu = menu
            .scrollable(true)
            .min_w(px(222.))
            .max_w(px(360.))
            .max_h(px(286.))
            .label("删除此状态后，如何处理任务？");
        for col in entity
            .read(cx)
            .data
            .settings
            .columns
            .iter()
            .filter(|col| col.id != id)
        {
            menu = menu.item(entry(
                &desk,
                format!("移入「{}」", col.name),
                Action::Confirm(
                    format!("任务将移到「{}」。删除的状态无法恢复。", col.name),
                    Command::RemoveColumn(id.clone(), Some(col.id.clone())),
                ),
            ));
        }
        menu.separator().item(
            entry(
                &desk,
                "一起移入回收站",
                Action::Confirm(
                    "所有关联任务将一起移入回收站。删除的状态无法恢复。".into(),
                    Command::RemoveColumn(id.clone(), None),
                ),
            )
            .danger(),
        )
    }
}
pub fn lane(
    cx: &Cx,
    id: Id,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
    let desk = cx.weak_entity();
    move |menu, _, _| {
        menu.min_w(px(196.))
            .item(entry(
                &desk,
                "管理状态与批量处理…",
                Action::Lane(id.clone()),
            ))
            .item(entry(&desk, "在此状态新建任务…", Action::New(id.clone())))
    }
}

pub fn more(
    cx: &Cx,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
    let desk = cx.weak_entity();
    move |menu, _, _| {
        menu.min_w(px(156.))
            .item(entry(&desk, "新建状态…", Action::Lane(String::new())))
            .item(entry(&desk, "导入表格…", action(Op::Pick("table"))))
    }
}

pub fn task(
    key: Id,
    cx: &Cx,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
    let desk = cx.weak_entity();
    move |menu, w, cx| {
        let Some(entity) = desk.upgrade() else {
            return menu;
        };
        let s = entity.read(cx);
        let Ok(t) = s.data.item(&key) else {
            return menu;
        };
        if s.panel.is_some() {
            return menu;
        }
        if t.deleted {
            let menu = menu.min_w(px(174.));
            let menu = if let Some(dest) = s
                .data
                .column(&t.col)
                .ok()
                .or_else(|| s.data.settings.columns.first())
            {
                menu.item(entry(
                    &desk,
                    "恢复任务",
                    Action::Confirm(
                        format!("将「{}」恢复至「{}」。", t.title, dest.name),
                        Command::Restore(key.clone(), dest.id.clone()),
                    ),
                ))
                .separator()
            } else {
                menu
            };
            return menu.item(
                entry(
                    &desk,
                    "彻底删除…",
                    Action::Confirm(
                        format!("「{}」和相关附件将被永久删除，无法撤销。", t.title),
                        Command::Purge(key.clone()),
                    ),
                )
                .danger(),
            );
        }
        let column = t.col.clone();
        let title = t.title.clone();
        let done = t.done;
        let target = key.clone();
        let source = desk.clone();
        let menu = menu
            .min_w(px(184.))
            .item(entry(&desk, "打开详情", Action::Edit(key.clone())))
            .item(entry(
                &desk,
                if done {
                    "标记为未完成"
                } else {
                    "标记为已完成"
                },
                Action::Run(Command::Toggle(key.clone())),
            ));
        let menu = if s.data.settings.columns.len() > 1 {
            menu.submenu_with_icon(
                Some(glyph(I::FolderInput)),
                "移动到",
                w,
                cx,
                move |mut menu, _, cx| {
                    menu = menu.scrollable(true).max_w(px(332.)).max_h(px(330.));
                    if let Some(handle) = source.upgrade() {
                        for c in &handle.read(cx).data.settings.columns {
                            if c.id != column {
                                menu = menu.item(entry(
                                    &source,
                                    c.name.clone(),
                                    Action::Run(Command::Move(target.clone(), c.id.clone(), None)),
                                ));
                            }
                        }
                    }
                    menu
                },
            )
        } else {
            menu
        };
        menu.separator()
            .item(entry(&desk, "复制标题", Action::CopyText(title.clone())))
            .item(entry(
                &desk,
                "复制任务",
                Action::Run(Command::Copy(key.clone())),
            ))
            .separator()
            .item(
                entry(
                    &desk,
                    "移入回收站…",
                    Action::Confirm(
                        format!("「{title}」可从回收站恢复。"),
                        Command::Trash(key.clone()),
                    ),
                )
                .danger(),
            )
    }
}

pub fn attachment(
    key: Id,
    cx: &Cx,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
    let desk = cx.weak_entity();
    move |menu, _, cx| {
        let Some(entity) = desk.upgrade() else {
            return menu;
        };
        let s = entity.read(cx);
        let Ok((task, _)) = s.data.file(&key) else {
            return menu;
        };
        let verb =
            |name: &'static str, op| entry(&desk, name, action(Op::File(key.clone(), op, None)));
        menu.min_w(px(192.))
            .item(entry(
                &desk,
                "快速查看",
                action(Op::File(key.clone(), "look", None)),
            ))
            .item(verb("用其他应用打开", "open"))
            .item(verb("在文件夹中显示", "reveal"))
            .item(verb("另存为…", "save"))
            .separator()
            .item(entry(&desk, "附件版本", action(Op::Versions(key.clone()))))
            .item(entry(&desk, "打开所属任务", Action::Edit(task.id.clone())))
    }
}
