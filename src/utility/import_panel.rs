//! File import sheet. The mapping and its sample share one set of field definitions.
use super::*;
use Op::*;
use gpui_kit::component::scroll::ScrollableElement;

const FIELDS: [(&str, &str); 10] = [
    ("title", "标题"),
    ("description", "内容"),
    ("tags", "标签"),
    ("state", "状态"),
    ("completed", "完成"),
    ("owner", "归属"),
    ("due", "截止日期"),
    ("marker", "排序标识"),
    ("files", "附件路径"),
    ("sourceId", "来源编号"),
];

fn selection<'a>(plan: &'a V, k: &str) -> impl Iterator<Item = usize> + 'a {
    let v = &plan[k];
    v.as_array()
        .map_or_else(|| std::slice::from_ref(v), Vec::as_slice)
        .iter()
        .filter_map(V::as_u64)
        .map(|i| i as usize)
}

fn sample_value(row: &[String], columns: impl Iterator<Item = usize>) -> String {
    columns
        .filter_map(|i| row.get(i))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("、")
}

pub fn source_name(sheet: &Sheet) -> String {
    let paths = sheet.options["paths"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    match paths {
        [path] => std::path::Path::new(text(path))
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        _ => format!("{} 个文件", paths.len()),
    }
}

pub fn progress(review: bool, p: Ink) -> Div {
    let step = |name: &'static str, number: usize, active: bool, done: bool| {
        row()
            .gap(px(6.))
            .child(
                row()
                    .size(px(19.))
                    .rounded_full()
                    .justify_center()
                    .bg(rgb(if active {
                        BLUE
                    } else if done {
                        p.soft
                    } else {
                        p.bg
                    }))
                    .child(if done {
                        icon(I::Check, 13., p.accent).into_any_element()
                    } else {
                        badge_text(
                            number.to_string(),
                            11.,
                            if active { 0xffffff } else { p.dim },
                        )
                        .into_any_element()
                    }),
            )
            .child(
                label(name, 13., if active { p.accent } else { p.dim }).font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                }),
            )
    };
    row()
        .flex_shrink_0()
        .gap_2()
        .child(step("字段映射", 1, !review, review))
        .child(icon(I::ChevronRight, 13., p.dim))
        .child(step("确认导入", 2, review, false))
}

pub fn footer(
    sheet: &Sheet,
    review: Option<&V>,
    compact: bool,
    pending: bool,
    p: Ink,
    cx: &Cx,
) -> Div {
    let (leading, caption, op, can_continue) = if let Some(result) = review {
        let back = btn("remap", Some(I::ChevronLeft), "返回映射", action(Remap), cx)
            .text_color(rgb(p.accent));
        (
            back.into_any_element(),
            "导入任务",
            Confirm,
            result["accepted"].as_u64().unwrap_or(0) > 0,
        )
    } else {
        let count = FIELDS
            .iter()
            .filter(|(key, _)| selection(&sheet.plan, key).next().is_some())
            .count();
        let summary = label(format!("已映射 {count} 个字段"), 13., p.dim);
        (summary.into_any_element(), "预览导入结果", Preview(0), true)
    };
    let enabled = !pending && can_continue;
    row()
        .h(px(if compact { 52. } else { 60. }))
        .flex_shrink_0()
        .px_5()
        .gap_2()
        .border_t_1()
        .border_color(rgb(p.line))
        .child(leading)
        .child(gap())
        .child(
            btn("import-cancel", None, "取消", Action::Cancel, cx)
                .map(|d| secondary_button(d, p))
                .min_w(px(80.))
                .px_4(),
        )
        .child(
            button_if(
                "import-next",
                None,
                if pending { "处理中…" } else { caption },
                action(op),
                enabled,
                cx,
            )
            .px_4()
            .when(enabled, |b| prominent(b, p, false))
            .when(!enabled, |b| b.bg(rgb(p.bg)).text_color(rgb(p.dim))),
        )
}

fn card(p: Ink) -> Div {
    col()
        .min_w_0()
        .flex_shrink_0()
        .rounded(px(14.))
        .bg(rgb(p.bg))
        .px(px(14.))
        .pb_2()
}

fn section(name: &'static str, p: Ink) -> Div {
    label(name, 14., p.text).font_weight(FontWeight::SEMIBOLD)
}

fn data_bar(d: &Sheet, p: Ink, cx: &Cx) -> Div {
    let (headers, rows) = d.table();
    let mut bar = row().gap_2().flex_shrink_0().h(px(36.));
    let opts = d.options.clone();
    let head = d.plan["header"].as_u64().unwrap_or(1);
    let file = source_name(d);
    let ext = std::path::Path::new(&file)
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if !d.names.is_empty() {
        let sheets = d.names.clone();
        let current = opts["sheet"].as_u64().unwrap_or(0) as usize;
        bar = bar.child(label("工作表", 13., p.dim)).child(mapping_menu(
            "sheet-name",
            sheets.get(current).cloned().unwrap_or_default(),
            168.,
            p,
            move || {
                sheets
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let mut next = opts.clone();
                        next["sheet"] = json!(i);
                        next["header"] = json!(1);
                        (name.clone(), i == current, ReadTable(next))
                    })
                    .collect()
            },
            cx,
        ));
    } else if matches!(ext.as_str(), "csv" | "tsv") {
        for (field, name, items, default) in [
            (
                "encoding",
                "编码",
                [("自动", ""), ("UTF-8", "utf-8"), ("GB 18030", "gb18030")],
                "",
            ),
            (
                "delimiter",
                "分隔符",
                [("逗号", ","), ("制表符", "\t"), ("分号", ";")],
                if ext == "tsv" { "\t" } else { "," },
            ),
        ] {
            let current = d.options[field].as_str().unwrap_or(default).to_owned();
            let selected = items
                .iter()
                .find(|(_, key)| *key == current)
                .map_or(items[0].0, |v| v.0);
            let opts = d.options.clone();
            bar = bar.child(label(name, 13., p.dim)).child(mapping_menu(
                field,
                selected.into(),
                if field == "encoding" { 112. } else { 92. },
                p,
                move || {
                    items
                        .iter()
                        .map(|&(title, key)| {
                            let mut next = opts.clone();
                            next[field] = if key.is_empty() { V::Null } else { json!(key) };
                            (title.into(), key == current, ReadTable(next))
                        })
                        .collect()
                },
                cx,
            ));
        }
    }
    let mut less = d.options.clone();
    less["header"] = json!(head.saturating_sub(1).max(1));
    let mut more = d.options.clone();
    more["header"] = json!(head + 1);
    bar.child(label(
        format!("{} 行数据 · {} 列", rows.len(), headers.len()),
        13.,
        p.dim,
    ))
    .child(gap())
    .when(
        !d.names.is_empty() || matches!(ext.as_str(), "csv" | "tsv"),
        |b| {
            b.child(label("表头行", 13., p.dim)).child(
                row()
                    .rounded_full()
                    .bg(rgb(p.bg))
                    .child(button_if(
                        "header-minus",
                        Some(I::Minus),
                        "",
                        action(ReadTable(less)),
                        head > 1,
                        cx,
                    ))
                    .child(
                        label(head.to_string(), 13., p.text)
                            .min_w(px(22.))
                            .text_center(),
                    )
                    .child(button_if(
                        "header-plus",
                        Some(I::Plus),
                        "",
                        action(ReadTable(more)),
                        rows.len() > 1,
                        cx,
                    )),
            )
        },
    )
}

// Build long sheet and member lists only when the person opens the menu.
fn mapping_menu(
    key: &'static str,
    title: String,
    width: f32,
    p: Ink,
    options: impl Fn() -> Vec<(String, bool, Op)> + 'static,
    cx: &Cx,
) -> AnyElement {
    use gpui_kit::component::{
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
    };
    let desk = cx.weak_entity();
    Button::new(key)
        .ghost()
        .rounded(px(8.))
        .w(px(width))
        .h(px(29.))
        .px(px(9.))
        .child(
            row()
                .w(px(width - 20.))
                .gap_1()
                .child(full_text(
                    label(
                        title.clone(),
                        13.,
                        if title == "跳过" { p.dim } else { p.text },
                    )
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .id("value"),
                    &title,
                    13.,
                    width - 40.,
                ))
                .child(icon(I::ChevronDown, 13., p.dim)),
        )
        .dropdown_menu(move |mut menu, w, _| {
            menu = menu
                .scrollable(true)
                .max_h(px((f32::from(w.viewport_size().height) * 0.55).min(332.)))
                .min_w(px(190.))
                .max_w(px(390.));
            for (name, selected, op) in options() {
                let view = desk.clone();
                menu = menu.item(PopupMenuItem::new(name).checked(selected).on_click(
                    move |_, w, cx| {
                        let view = view.clone();
                        let op = op.clone();
                        w.defer(cx, move |w, cx| {
                            let _ = view.update(cx, |s, cx| {
                                if matches!(s.panel, Some(Panel::Utility(Utility::Mapping(..)))) {
                                    s.act(action(op), w, cx);
                                }
                            });
                        });
                    },
                ));
            }
            menu
        })
        .into_any_element()
}
fn fields(d: &Sheet, compact: bool, p: Ink, cx: &Cx) -> Div {
    let headers = Arc::new(
        d.table()
            .0
            .iter()
            .enumerate()
            .map(|(i, col)| {
                let name = if col.trim().is_empty() {
                    "未命名列"
                } else {
                    col.trim()
                };
                format!("{}   {name}", i + 1)
            })
            .collect::<Vec<_>>(),
    );
    card(p)
        .w(px(386.))
        .child(
            row()
                .h(px(40.))
                .child(section("任务字段", p).w(px(117.)))
                .child(section("表格列", p)),
        )
        .children(FIELDS.map(|(k, name)| {
            let columns = headers.clone();
            let selected = selection(&d.plan, k).collect::<Vec<_>>();
            let summary = selected
                .iter()
                .filter_map(|i| columns.get(*i).map(String::as_str))
                .collect::<Vec<_>>()
                .join("、");
            row()
                .id(k)
                .h(px(if compact { 32. } else { 38. }))
                .flex_shrink_0()
                .border_t_1()
                .border_color(rgb(p.line))
                .child(
                    row()
                        .w(px(107.))
                        .gap(px(7.))
                        .child(label(name, 13., p.text))
                        .when(matches!(k, "description" | "tags"), |r| {
                            r.child(label("多选", 11., p.dim))
                        }),
                )
                .child(mapping_menu(
                    "source",
                    if summary.is_empty() {
                        "跳过".into()
                    } else {
                        summary
                    },
                    250.,
                    p,
                    move || {
                        std::iter::once(("跳过".to_string(), selected.is_empty(), Map(k, -1)))
                            .chain(
                                columns.iter().enumerate().map(|(i, s)| {
                                    (s.clone(), selected.contains(&i), Map(k, i as i64))
                                }),
                            )
                            .collect()
                    },
                    cx,
                ))
        }))
}

fn sample(d: &Sheet, index: usize, compact: bool, p: Ink, cx: &Cx) -> Div {
    let (_, rows) = d.table();
    let row_num = d.plan["header"].as_u64().unwrap_or(1) as usize + index + 1;
    let sample = rows.get(index);
    let data = sample.map(Vec::as_slice).unwrap_or_default();
    let values = FIELDS
        .iter()
        .filter_map(|&(field, name)| {
            let mut selected = selection(&d.plan, field).peekable();
            selected.peek()?;
            Some((field, name, sample_value(data, selected)))
        })
        .collect::<Vec<_>>();
    let nav = |id: &'static str, i, n, enabled| {
        button_if(id, Some(i), "", action(Sample(n)), enabled, cx)
            .size(px(27.))
            .text_color(rgb(if enabled { p.accent } else { p.dim }))
            .when(!enabled, |b| b.opacity(0.4))
    };
    card(p)
        .h(px(if compact { 176. } else { 220. }))
        .child(
            row()
                .h(px(if compact { 38. } else { 42. }))
                .flex_shrink_0()
                .child(section("数据样例", p))
                .child(gap())
                .when(sample.is_some(), |r| {
                    r.child(nav(
                        "previous-sample",
                        I::ChevronLeft,
                        index.saturating_sub(1),
                        index > 0,
                    ))
                    .child(
                        label(format!("第 {row_num} 行"), 12., p.dim)
                            .min_w(px(56.))
                            .text_center(),
                    )
                    .child(nav(
                        "next-sample",
                        I::ChevronRight,
                        index + 1,
                        index + 1 < rows.len(),
                    ))
                }),
        )
        .child(
            col()
                .flex_1()
                .min_h_0()
                .when(sample.is_none() || values.is_empty(), |c| {
                    c.items_center().justify_center().child(label(
                        if sample.is_none() {
                            "表头下方没有数据"
                        } else {
                            "选择表格列后可查看样例"
                        },
                        13.,
                        p.dim,
                    ))
                })
                .when(sample.is_some(), |c| {
                    c.children(values.into_iter().map(|(field, name, value)| {
                        let empty = value.is_empty();
                        let size = if field == "title" { 15. } else { 13. };
                        let display = if empty {
                            "空白".to_owned()
                        } else {
                            value.replace(['\n', '\r'], " ")
                        };
                        row()
                            .h(px(match (compact, field) {
                                (true, "title") => 34.,
                                (true, _) => 32.,
                                (false, "title") => 38.,
                                _ => 33.,
                            }))
                            .flex_shrink_0()
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .gap_2()
                            .child(label(name, 12., p.dim).w(px(58.)).flex_shrink_0())
                            .child(full_text(
                                label(display, size, if empty { p.dim } else { p.text })
                                    .when(field == "title" && !empty, |l| {
                                        l.font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .id(field),
                                &value,
                                size,
                                215.,
                            ))
                    }))
                })
                .overflow_y_scrollbar()
                .id(("sample-values", index)),
        )
}
impl Desk {
    pub(super) fn import_mapping(&self, d: &Sheet, index: usize, compact: bool, cx: &Cx) -> Div {
        let p = self.ink();
        let option_height = px(if compact { 32. } else { 36. });
        let options = card(p)
            .child(row().h(px(40.)).child(section("导入选项", p)))
            .child(
                row()
                    .h(option_height)
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(label("默认状态", 13., p.text))
                    .child(gap())
                    .child(status_menu(
                        &self.data.settings.columns,
                        &d.col,
                        p,
                        cx,
                        |s, id, w, cx| {
                            if let Some(index) =
                                s.data.settings.columns.iter().position(|c| c.id == id)
                            {
                                s.act(action(Map("column", index as i64)), w, cx);
                            }
                        },
                    )),
            )
            .children(
                [
                    ("fillState", "沿用上行状态"),
                    ("combineFiles", "合并附件"),
                    ("allowMissing", "允许缺失附件"),
                ]
                .map(|(k, name)| {
                    row()
                        .h(option_height)
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .child(label(name, 13., p.text))
                        .child(gap())
                        .child(switch(k, "", d.plan[k] == true, action(Map(k, 0)), cx))
                }),
            );
        col()
            .gap_3()
            .child(data_bar(d, p, cx))
            .child(
                row()
                    .items_start()
                    .gap_4()
                    .flex_shrink_0()
                    .child(fields(d, compact, p, cx))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .gap_4()
                            .child(sample(d, index, compact, p, cx))
                            .child(options),
                    ),
            )
            .children(
                [
                    ("state", "states", "状态"),
                    ("marker", "markers", "标识"),
                    ("owner", "owners", "归属"),
                ]
                .into_iter()
                .filter_map(|(field, group, title)| {
                    let values = d.distinct(field);
                    if values.is_empty() {
                        return None;
                    }
                    let choices = match group {
                        "states" => self
                            .data
                            .settings
                            .columns
                            .iter()
                            .map(|c| (c.id.clone(), c.name.clone()))
                            .collect::<Vec<_>>(),
                        "markers" => self
                            .data
                            .markers()
                            .into_iter()
                            .map(|(k, n, _)| (k, n))
                            .collect(),
                        _ => self.data.owners(),
                    };
                    let choices = Arc::new(
                        choices
                            .into_iter()
                            .map(|(id, name)| {
                                let label = if group == "owners" && self.team_view {
                                    format!("{name} · {}", id.chars().take(5).collect::<String>())
                                } else {
                                    name.clone()
                                };
                                (id, name, label)
                            })
                            .collect::<Vec<_>>(),
                    );
                    Some(
                        card(p)
                            .child(row().h(px(38.)).child(section(title, p)).child(
                                label("对应关系", 14., p.text).font_weight(FontWeight::SEMIBOLD),
                            ))
                            .child(
                                col()
                                    .id(group)
                                    .gap_1()
                                    .max_h(px(160.))
                                    .overflow_y_scroll()
                                    .children(values.into_iter().enumerate().map(|(i, value)| {
                                        let chosen = d.plan[group]
                                            .as_array()
                                            .into_iter()
                                            .flatten()
                                            .find(|m| m["value"] == value);
                                        let options = choices.clone();
                                        let selection = options.iter().position(|(id, name, _)| {
                                            chosen.map_or(*name == value, |m| m["targetId"] == *id)
                                        });
                                        let new_allowed = group != "owners"
                                            && !options.iter().any(|(_, n, _)| *n == value);
                                        let create = chosen.is_some_and(|m| m["name"] == value);
                                        let skip = chosen.is_some_and(|m| m["skip"] == true);
                                        let summary = selection
                                            .map(|n| options[n].2.clone())
                                            .unwrap_or_else(|| {
                                                if create {
                                                    "新建"
                                                } else if skip {
                                                    "跳过"
                                                } else {
                                                    "选择对应项"
                                                }
                                                .to_owned()
                                            });
                                        row()
                                            .id(i)
                                            .gap_2()
                                            .child(
                                                label(value.clone(), 13., p.dim)
                                                    .truncate()
                                                    .min_w_0()
                                                    .flex_1(),
                                            )
                                            .child(mapping_menu(
                                                "binding",
                                                summary,
                                                244.,
                                                p,
                                                move || {
                                                    let bind = |v| Bind(group, value.clone(), v);
                                                    let mut items = options
                                                        .iter()
                                                        .enumerate()
                                                        .map(|(n, (id, _, name))| {
                                                            (
                                                                name.clone(),
                                                                Some(n) == selection,
                                                                bind(json!({"targetId":id})),
                                                            )
                                                        })
                                                        .collect::<Vec<_>>();
                                                    if new_allowed {
                                                        items.push((
                                                            "新建".into(),
                                                            create,
                                                            bind(json!({"name":value})),
                                                        ));
                                                    }
                                                    items.push((
                                                        "跳过".into(),
                                                        skip,
                                                        bind(json!({"skip":true})),
                                                    ));
                                                    items
                                                },
                                                cx,
                                            ))
                                    })),
                            ),
                    )
                }),
            )
    }

    pub(super) fn import_review(&self, v: &V, off: usize, limit: f32, cx: &Cx) -> Div {
        let p = self.ink();
        let errors = v["errors"].as_u64().unwrap_or_default();
        let total = v["total"].as_u64().unwrap_or_default() as usize;
        let rows = v["rows"].as_array().map(Vec::as_slice).unwrap_or_default();
        let next = v["nextOffset"].as_u64().map(|n| n as usize);
        // Leave room for the summary, column headings, gaps and bottom insets.
        let available = (limit - 106.).clamp(132., 450.);
        let list_height = if errors == 0 {
            (available / 44.).floor() * 44.
        } else {
            available
        };
        let stats = row()
            .gap_2()
            .h(px(38.))
            .flex_shrink_0()
            .child(icon(I::CircleCheck, 17., p.success()))
            .child(
                label(format!("可导入 {} 条", v["accepted"]), 14., p.text)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .when(errors > 0, |r| {
                r.child(label(format!("已跳过 {errors} 行"), 13., p.dim))
                    .child(button("errors", "导出错误", Errors, cx).text_color(rgb(p.accent)))
            })
            .child(gap())
            .when(total > 50, |r| {
                r.child(label(
                    format!("{}–{} / {total}", off + 1, off + rows.len()),
                    12.,
                    p.dim,
                ))
                .child(button_if(
                    "prev-page",
                    Some(I::ChevronLeft),
                    "",
                    action(Preview(off.saturating_sub(50))),
                    off > 0,
                    cx,
                ))
                .child(button_if(
                    "next-page",
                    Some(I::ChevronRight),
                    "",
                    action(Preview(next.unwrap_or(off))),
                    next.is_some(),
                    cx,
                ))
            });
        col().gap_2().child(stats).child(
            card(p)
                .child(
                    row()
                        .h(px(36.))
                        .flex_shrink_0()
                        .gap_2()
                        .child(label("源行", 12., p.dim).w(px(52.)).text_center())
                        .child(label("任务标题", 12., p.dim).pl(px(40.)).flex_1())
                        .child(label("附件", 12., p.dim).w(px(66.)).text_center()),
                )
                .child(
                    col()
                        .max_h(px(list_height))
                        .when(total > 50, |c| c.h(px(list_height)))
                        .children(rows.iter().map(|r| {
                            let n = r["row"].as_u64().unwrap_or_default() as usize;
                            let valid = r["error"].is_null();
                            let reason = text(&r["error"]);
                            let excluded = reason == "已排除";
                            let title = text(&r["title"]);
                            let count = r["files"].as_u64().unwrap_or(0);
                            row()
                                .id(n)
                                .gap_2()
                                .flex_shrink_0()
                                .min_h(px(44.))
                                .py_1()
                                .border_t_1()
                                .border_color(rgb(p.line))
                                .when(valid, |item| {
                                    item.drag_over::<ExternalPaths>(move |style, _, _, _| {
                                        style.bg(rgb(p.soft))
                                    })
                                    .on_drop(cx.listener(
                                        move |s, paths: &ExternalPaths, w, cx| {
                                            s.act(
                                                action(AssignPaths(n, paths.paths().to_vec())),
                                                w,
                                                cx,
                                            )
                                        },
                                    ))
                                })
                                .child(label(n.to_string(), 12., p.dim).w(px(52.)).text_center())
                                .child(
                                    btn(
                                        "include",
                                        Some(if valid { I::CircleCheck } else { I::Circle }),
                                        "",
                                        action(Exclude(n)),
                                        cx,
                                    )
                                    .text_color(rgb(if valid { p.success() } else { p.dim })),
                                )
                                .child(
                                    col()
                                        .min_w_0()
                                        .flex_1()
                                        .gap_1()
                                        .child(full_text(
                                            label(
                                                if title.is_empty() { "无标题" } else { title }
                                                    .to_owned(),
                                                14.,
                                                if excluded { p.dim } else { p.text },
                                            )
                                            .truncate()
                                            .id("task-name"),
                                            title,
                                            14.,
                                            480.,
                                        ))
                                        .when(!valid, |c| {
                                            c.child(label(
                                                reason.to_owned(),
                                                12.,
                                                if excluded { p.dim } else { p.danger() },
                                            ))
                                        }),
                                )
                                .child(
                                    btn(
                                        "assign",
                                        Some(I::Paperclip),
                                        count.to_string(),
                                        action(Assign(n)),
                                        cx,
                                    )
                                    .min_w(px(66.))
                                    .text_color(rgb(if count > 0 { p.accent } else { p.dim })),
                                )
                        }))
                        .overflow_y_scrollbar()
                        .id(("review-rows", off)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{sample_value, selection};
    use serde_json::json;
    #[test]
    fn mapped_sample_respects_column_order_and_empty_cells() {
        let plan = json!({"title":0,"description":[2,1,3,7],"tags":[],"due":-1});
        let data = vec!["任务".into(), "  内容  ".into(), "备注".into(), " ".into()];
        assert_eq!(sample_value(&data, selection(&plan, "title")), "任务");
        assert_eq!(
            sample_value(&data, selection(&plan, "description")),
            "备注、内容"
        );
        for field in ["due", "tags", "owner"] {
            assert!(selection(&plan, field).next().is_none());
        }
    }
}
