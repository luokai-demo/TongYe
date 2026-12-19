use super::*;
use ui::*;
// Earlier drafts are single-line titles. The newline distinguishes a saved
// selection from a title that happens to look like JSON or contain punctuation.
fn quick_draft(title: &str, column: &str) -> Option<String> {
    if title.is_empty() {
        return None;
    }
    if column.is_empty() {
        return Some(title.to_owned());
    }
    Some(format!("{column}\n{title}"))
}

fn resume_quick(body: &str, board: &Board) -> (String, Id) {
    let (column, title) = body.split_once('\n').unwrap_or(("", body));
    let selected = board
        .column(column)
        .map(|c| c.id.clone())
        .unwrap_or_default();
    (title.to_owned(), selected)
}

fn resume_typing(input: &mut InputState, w: &mut Window, cx: &mut Context<InputState>) {
    let end = input.value().len();
    input.set_selected_range_with_direction(end..end, false, cx);
    input.focus(w, cx);
}

struct Quick {
    desk: Entity<Desk>,
    team: bool,
    column: Id,
    input: Field,
    sending: bool,
    opened: Instant,
    error: String,
    focus: FocusHandle,
}
impl Quick {
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        let title = read(&self.input, cx);
        if title.is_empty() {
            self.error = "请输入任务标题".into();
            cx.notify();
            return;
        }
        let d = self.desk.read(cx);
        let b = d.space_board(self.team);
        let Ok(col) = b.column(&self.column) else {
            self.error = "请选择状态".into();
            cx.notify();
            return;
        };
        let task = Item::new(col, &title);
        let (tx, rx) = async_channel::bounded(1);
        let sent = d.send.try_send(Request::Job(
            b.settings.space.clone(),
            Box::new(move |s| {
                let res = s
                    .store
                    .execute(Command::Save(Box::new(task), vec![]))
                    .map(|_| Arc::new(s.store.board.clone()))
                    .map_err(|e| e.to_string());
                let _ = tx.try_send(res);
            }),
        ));
        if sent.is_err() {
            self.error = "资料服务繁忙".into();
            cx.notify();
            return;
        }
        self.sending = true;
        let desk = self.desk.clone();
        let team = self.team;
        cx.spawn_in(w, async move |this, cx| match rx.recv().await {
            Ok(Ok(data)) => {
                desk.update(cx, |d, cx| {
                    d.quick_drafts[team as usize].clear();
                    let _ = d.send.try_send(Request::Draft(
                        data.settings.space.clone(),
                        "quick".into(),
                        None,
                    ));
                    d.cache_space(&data);
                    if data.settings.space == d.data.settings.space {
                        d.data = data;
                    }
                    cx.notify();
                });
                let _ = this.update_in(cx, |_, w, _| w.remove_window());
            }
            result => {
                let _ = this.update(cx, |s, cx| {
                    s.sending = false;
                    s.error = result
                        .ok()
                        .and_then(|v| v.err())
                        .unwrap_or_else(|| "无法保存到该空间".into());
                    cx.notify()
                });
            }
        })
        .detach();
        cx.notify();
    }
    fn remember(&self, cx: &mut Context<Self>) {
        let body = quick_draft(&read(&self.input, cx), &self.column);
        let team = self.team;
        self.desk.update(cx, |d, cx| {
            d.quick_drafts[team as usize] = body.clone().unwrap_or_default();
            let space = d.space_board(team).settings.space.clone();
            if d.send
                .try_send(Request::Draft(space, "quick".into(), body))
                .is_err()
            {
                d.error = "快速添加草稿只保留在本次运行中".into();
            }
            cx.notify()
        });
    }
}
impl Render for Quick {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = (self.opened.elapsed().as_secs_f32() / 0.18).min(1.);
        if t < 1. {
            w.request_animation_frame();
        }
        let d = self.desk.read(cx);
        let p = d.ink();
        let board = d.space_board(self.team);
        col()
            .id("quick")
            .track_focus(&self.focus)
            .tab_group()
            .size_full()
            .font_family("Microsoft YaHei UI")
            .text_color(rgb(p.text))
            .text_size(px(13.))
            .bg(rgb(p.paper))
            .rounded(px(platform::frame_radius(w)))
            .border_1()
            .border_color(rgba(if p.dark { 0xffffff21 } else { 0x00000012 }))
            .px_5()
            .pt(px(16. + (1. - t).powi(3) * 8.))
            .gap_3()
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && !s.sending {
                    s.remember(cx);
                    w.remove_window();
                }
            }))
            .child(
                row()
                    .gap_2()
                    .child(
                        task_heading(
                            "快速添加",
                            if d.team_cache.is_some() {
                                ""
                            } else {
                                "个人空间"
                            },
                            false,
                            p,
                        )
                        .flex_1()
                        .h(px(28.))
                        .window_control_area(WindowControlArea::Drag),
                    )
                    .children(
                        [false, true]
                            .into_iter()
                            .filter(|_| d.team_cache.is_some())
                            .map(|team| {
                                row()
                                    .id(if team { "team" } else { "personal" })
                                    .when(!self.sending, |d| key_stop(d).cursor_pointer())
                                    .px_2()
                                    .py_1()
                                    .rounded_full()
                                    .active(|d| d.opacity(0.82))
                                    .when(team != self.team, |s| {
                                        s.hover(move |d| d.bg(rgb(p.hover)))
                                    })
                                    .when(team == self.team, |s| tinted(s, p))
                                    .child(if team { "团队空间" } else { "个人空间" })
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if s.sending || s.team == team {
                                            return;
                                        }
                                        s.remember(cx);
                                        s.team = team;
                                        s.error.clear();
                                        let desk = s.desk.read(cx);
                                        let (title, column) = resume_quick(
                                            &desk.quick_drafts[team as usize],
                                            desk.space_board(team),
                                        );
                                        s.column = column;
                                        s.input.update(cx, |v, cx| {
                                            v.set_value(title, w, cx);
                                            resume_typing(v, w, cx);
                                        });
                                        cx.notify();
                                    }))
                            }),
                    ),
            )
            .child(
                row()
                    .id("quick-input")
                    .h(px(44.))
                    .w_full()
                    .px_3()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.bg))
                    .rounded(px(12.))
                    .gap_1()
                    .when(self.input.focus_handle(cx).is_focused(w), |d| {
                        d.border_color(rgba((p.accent << 8) | 0x9c))
                    })
                    .when(!self.error.is_empty(), |d| d.border_color(rgb(p.danger())))
                    .child(icon(I::PencilLine, 16., p.dim))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.input)
                                .disabled(self.sending)
                                .appearance(false)
                                .aria_label("任务标题"),
                        ),
                    ),
            )
            .child(if use_status_menu(&board.settings.columns) {
                row()
                    .h_9()
                    .gap_2()
                    .child(icon(I::Columns3, 16., p.dim))
                    .child(status_menu(
                        &board.settings.columns,
                        &self.column,
                        p,
                        cx,
                        |s, id, w, cx| {
                            if s.sending {
                                return;
                            }
                            s.column = id;
                            s.error.clear();
                            s.input.update(cx, |v, cx| v.focus(w, cx));
                            cx.notify();
                        },
                    ))
                    .into_any_element()
            } else {
                row()
                    .id("quick-lanes")
                    .overflow_x_scroll()
                    .gap_1()
                    .h_9()
                    .children(board.settings.columns.iter().map(|c| {
                        let key = c.id.clone();
                        row()
                            .id(SharedString::from(c.id.clone()))
                            .when(!self.sending, |d| key_stop(d).cursor_pointer())
                            .flex_shrink_0()
                            .gap(px(6.))
                            .px_2()
                            .h(px(32.))
                            .rounded_full()
                            .active(|d| d.opacity(0.82))
                            .when(c.id == self.column, |d| tinted(d, p))
                            .when(c.id != self.column, |d| {
                                d.hover(move |d| d.bg(rgb(p.hover)))
                            })
                            .child(lane_symbol(c, p))
                            .child(c.name.clone())
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if s.sending {
                                    return;
                                }
                                s.error.clear();
                                s.column = key.clone();
                                s.input.update(cx, |v, cx| v.focus(w, cx));
                                cx.notify();
                            }))
                    }))
                    .into_any_element()
            })
            .child(
                row()
                    .gap_2()
                    .when(!self.error.is_empty(), |r| {
                        r.child(icon(I::CircleAlert, 16., p.danger()))
                    })
                    .child(
                        label(
                            if self.error.is_empty() {
                                if self.column.is_empty() {
                                    "选择状态后添加".into()
                                } else {
                                    String::new()
                                }
                            } else {
                                self.error.clone()
                            },
                            12.,
                            if self.error.is_empty() {
                                p.dim
                            } else {
                                p.danger()
                            },
                        )
                        .truncate()
                        .id("quick-feedback")
                        .min_w_0()
                        .when(!self.error.is_empty(), |v| {
                            v.tooltip({
                                let msg = self.error.clone();
                                move |w, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(msg.clone())
                                        .max_w(px(320.))
                                        .build(w, cx)
                                }
                            })
                        })
                        .flex_1(),
                    )
                    .child(
                        row()
                            .id("submit")
                            .rounded_full()
                            .h(px(32.))
                            .px_4()
                            .when(self.column.is_empty() || self.sending, |d| {
                                d.bg(rgb(p.bg)).text_color(rgb(p.dim))
                            })
                            .when(!self.column.is_empty() && !self.sending, |d| {
                                prominent(key_stop(d).cursor_pointer(), p, false)
                                    .on_click(cx.listener(|s, _, w, cx| s.save(w, cx)))
                            })
                            .justify_center()
                            .min_w(px(80.))
                            .child(if self.sending { "保存中" } else { "添加" }),
                    ),
            )
    }
}
impl Desk {
    pub fn quick_add(&mut self, cx: &mut Cx) {
        self.quick_add_for(self.team_view, cx);
    }
    pub fn quick_add_for(&mut self, team: bool, cx: &mut Cx) {
        if let Some(h) = self.quick
            && h.update(cx, |_, w, _| w.activate_window()).is_ok()
        {
            return;
        }
        let desk = cx.entity();
        let (title, column) =
            resume_quick(&self.quick_drafts[team as usize], self.space_board(team));
        let bounds = Bounds::centered(None, size(px(474.), px(218.)), cx);
        let task = open_surface(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                kind: WindowKind::PopUp,
                titlebar: None,
                is_resizable: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                cx.new(|cx: &mut Context<Quick>| {
                    let input = cx.new(|cx| {
                        InputState::new(w, cx)
                            .placeholder("记录一件事")
                            .default_value(title)
                    });
                    cx.subscribe_in(&input, w, |s, _, e: &InputEvent, w, cx| match e {
                        InputEvent::PressEnter { .. } => s.save(w, cx),
                        InputEvent::Change if !s.error.is_empty() => {
                            s.error.clear();
                            cx.notify()
                        }
                        _ => {}
                    })
                    .detach();
                    cx.observe_window_activation(w, |s, w, cx| {
                        if !w.is_window_active() && !s.sending {
                            s.remember(cx);
                            w.remove_window();
                        }
                    })
                    .detach();
                    input.update(cx, |s, cx| resume_typing(s, w, cx));
                    Quick {
                        desk,
                        team,
                        column,
                        input,
                        sending: false,
                        opened: Instant::now(),
                        error: String::new(),
                        focus: cx.focus_handle(),
                    }
                })
            },
        );
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok((h, _)) => s.quick = Some(h),
                    Err(e) => s.error = e.to_string(),
                }
                cx.notify()
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Board, quick_draft, resume_quick};

    #[test]
    fn resume_only_the_status_explicitly_chosen_for_this_draft() {
        let mut b = Board::default();
        let id = b.settings.columns[1].id.clone();
        let title = "核对字幕 🎬";
        assert_eq!(quick_draft("", &id), None);
        assert_eq!(resume_quick(title, &b), (title.into(), String::new()));
        let body = quick_draft(title, &id).unwrap();
        assert_eq!(resume_quick(&body, &b), (title.into(), id));
        b.settings.columns.remove(1);
        assert_eq!(resume_quick(&body, &b), (title.into(), String::new()));
    }
}
