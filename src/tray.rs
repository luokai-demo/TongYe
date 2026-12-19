use super::*;
use ui::*;

const WIDTH: i32 = 246;
const HEIGHT: i32 = 296;
const COMMANDS: [i32; 6] = [1, 2, 3, 6, 4, 5];

struct TrayMenu {
    ink: Ink,
    island: bool,
    lan: bool,
    selected: Option<usize>,
    focus: FocusHandle,
}

impl TrayMenu {
    fn invoke(&self, index: usize, w: &mut Window) {
        w.remove_window();
        platform::tray_choice(COMMANDS[index]);
    }
}
impl Render for TrayMenu {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.ink;
        col()
            .id("tray-menu")
            .track_focus(&self.focus)
            .size_full()
            .rounded(px(platform::frame_radius(w)))
            .border_1()
            .border_color(rgba(if p.dark { 0xffffff25 } else { 0x00000022 }))
            .bg(rgb(p.elevated()))
            .font_family("Microsoft YaHei UI")
            .p(px(7.))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let count = COMMANDS.len();
                match e.keystroke.key.as_str() {
                    "escape" => w.remove_window(),
                    "enter" | "space" => {
                        if let Some(i) = s.selected {
                            s.invoke(i, w)
                        }
                    }
                    "down" | "tab" if !e.keystroke.modifiers.shift => {
                        s.selected = Some(s.selected.map_or(0, |i| (i + 1) % count))
                    }
                    "up" | "tab" => {
                        s.selected = Some((s.selected.unwrap_or(0) + count - 1) % count)
                    }
                    "home" => s.selected = Some(0),
                    "end" => s.selected = Some(count - 1),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify()
            }))
            .child(
                row()
                    .px_2()
                    .h(px(48.))
                    .gap_2()
                    .child(brand(26.))
                    .child(label("同页", 15., p.text).font_weight(FontWeight::SEMIBOLD))
                    .child(gap())
                    .child(dot(if self.lan { p.success() } else { p.dim }).size(px(6.)))
                    .child(label(
                        if self.lan {
                            "局域网已开启"
                        } else {
                            "局域网已关闭"
                        },
                        12.,
                        p.dim,
                    )),
            )
            .children(
                [
                    (I::PanelTop, "打开主窗口"),
                    (I::Plus, "快速添加…"),
                    (
                        I::Activity,
                        if self.island {
                            "隐藏灵动岛"
                        } else {
                            "显示灵动岛"
                        },
                    ),
                    (
                        I::Layers,
                        if self.lan {
                            "关闭局域网"
                        } else {
                            "开启局域网"
                        },
                    ),
                    (I::Settings, "设置…"),
                    (I::X, "退出同页"),
                ]
                .into_iter()
                .enumerate()
                .map(|(index, (glyph, text))| {
                    let selected = self.selected == Some(index);
                    let color = if selected { 0xffffff } else { p.text };
                    col()
                        .when(matches!(index, 0 | 3 | 5), |d| {
                            d.child(rule(p).mx_2().my(px(4.)))
                        })
                        .child(
                            row()
                                .id(index)
                                .h(px(34.))
                                .rounded(px(nested(platform::frame_radius(w), 8.)))
                                .px(px(13.))
                                .gap(px(13.))
                                .cursor_pointer()
                                .when(selected, |d| d.bg(rgb(BLUE)))
                                .active(|d| d.bg(rgb(0x005bbf)))
                                .child(if index == 2 {
                                    row()
                                        .w(px(16.))
                                        .justify_center()
                                        .child(signal(if selected { color } else { p.dim }))
                                        .into_any_element()
                                } else {
                                    icon(glyph, 16., if selected { color } else { p.dim })
                                        .into_any_element()
                                })
                                .child(label(text, 14., color))
                                .when(index == 2 && self.island, |d| {
                                    d.child(gap()).child(
                                        dot(if selected { color } else { p.accent }).size(px(6.)),
                                    )
                                })
                                .on_hover(cx.listener(move |s, over: &bool, _, cx| {
                                    if *over {
                                        s.selected = Some(index)
                                    } else if s.selected == Some(index) {
                                        s.selected = None
                                    }
                                    cx.notify();
                                }))
                                .on_click(cx.listener(move |s, _, w, _| s.invoke(index, w))),
                        )
                }),
            )
    }
}
impl Desk {
    pub fn show_tray_menu(&mut self, x: i32, y: i32, cx: &mut Cx) {
        if let Some(menu) = self.tray_menu.take() {
            let _ = menu.update(cx, |_, w, _| w.remove_window());
        }
        let ink = self.ink();
        let island = self.island.is_some();
        let lan = self.team["enabled"] == true;
        let open = open_surface(
            WindowOptions {
                titlebar: None,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_movable: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(WIDTH as f32), px(HEIGHT as f32)),
                    cx,
                ))),
                show: false,
                focus: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                cx.new(|cx: &mut Context<TrayMenu>| {
                    let focus = cx.focus_handle();
                    focus.focus(w, cx);
                    cx.observe_window_activation(w, |_, w, _| {
                        if !w.is_window_active() {
                            w.remove_window()
                        }
                    })
                    .detach();
                    TrayMenu {
                        ink,
                        lan,
                        island,
                        selected: None,
                        focus,
                    }
                })
            },
        );
        cx.spawn(async move |this, cx| match open.await {
            Ok((handle, _)) => {
                let _ = handle.update(cx, |_, w, _| platform::place_tray(w, x, y, WIDTH, HEIGHT));
                let _ = this.update(cx, |s, _| s.tray_menu = Some(handle));
            }
            Err(e) => {
                let _ = this.update(cx, |s, cx| {
                    s.error = e.to_string();
                    platform::tray_choice(1);
                    cx.notify()
                });
            }
        })
        .detach();
    }
}
