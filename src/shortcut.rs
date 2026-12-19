use super::*;
use ui::*;

const DEFAULT: &str = "Ctrl+Shift+D";

pub fn binding(prefs: &V) -> &str {
    // An explicitly empty shortcut means the user disabled it.
    prefs["shortcut"].as_str().unwrap_or(DEFAULT).trim()
}

pub struct Recorder {
    focus: FocusHandle,
    id: i32,
    reserved: Option<i32>,
    pub draft: Option<String>,
}

impl Recorder {
    pub fn new(w: &mut Window, cx: &mut Cx) -> Self {
        cx.observe_window_activation(w, |s, w, cx| {
            if !w.is_window_active() && s.recording_shortcut(w) {
                s.focus.focus(w, cx);
                cx.notify();
            }
        })
        .detach();
        Self {
            focus: cx.focus_handle(),
            id: 0,
            reserved: None,
            draft: None,
        }
    }
    pub fn initialize(&mut self, w: &Window, prefs: &V) {
        self.id = platform::reserve_shortcut(w, 0, binding(prefs)).unwrap_or(0);
    }
    pub fn active(&self) -> bool {
        self.id != 0
    }
    // Keep the previous binding until the settings write has succeeded.
    pub fn finish(&mut self, w: &Window, saved: bool) -> Option<i32> {
        let next = self.reserved.take()?;
        let release = if saved {
            self.draft = None;
            std::mem::replace(&mut self.id, next)
        } else {
            next
        };
        platform::release_shortcut(w, release);
        saved.then_some(next)
    }
}

fn prefix(m: Modifiers) -> String {
    let mut keys = String::new();
    for (down, name) in [
        (m.control, "Ctrl+"),
        (m.alt, "Alt+"),
        (m.shift, "Shift+"),
        (m.platform, "Win+"),
    ] {
        if down {
            keys.push_str(name);
        }
    }
    keys
}

fn combination(key: &str, mut mods: Modifiers) -> Option<String> {
    // GPUI reports Shift + a top-row number as the corresponding punctuation.
    let ch = if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() {
        key.as_bytes()[0].to_ascii_uppercase() as char
    } else if key.len() == 1
        && let Some(i) = ")!@#$%^&*(".find(key)
    {
        mods.shift = true;
        (b'0' + i as u8) as char
    } else {
        return None;
    };
    let mut result = prefix(mods);
    if result.is_empty() {
        return None;
    }
    result.push(ch);
    Some(result)
}

impl Desk {
    pub fn recording_shortcut(&self, w: &Window) -> bool {
        self.page == Page::Settings && self.panel.is_none() && self.shortcut.focus.is_focused(w)
    }

    pub fn record_shortcut(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) -> bool {
        if !self.recording_shortcut(w) {
            if self.page == Page::Settings
                && self.panel.is_none()
                && self.shortcut.draft.is_some()
                && self.focus.is_focused(w)
            {
                if e.is_held {
                    return true;
                }
                match e.keystroke.key.as_str() {
                    "escape" => {
                        self.shortcut.draft = None;
                        self.error.clear();
                        cx.notify();
                    }
                    "enter" => self.act(
                        Action::Desktop("note.set_shortcut".into(), json!({})),
                        w,
                        cx,
                    ),
                    _ => return false,
                }
                return true;
            }
            return false;
        }
        if e.is_held {
            return true;
        }
        let k = &e.keystroke;
        match k.key.as_str() {
            "escape" => self.shortcut.draft = None,
            "backspace" | "delete" => self.shortcut.draft = Some(String::new()),
            _ => match combination(&k.key, k.modifiers) {
                Some(key) => self.shortcut.draft = Some(key),
                None => {
                    self.toast("请按住 Ctrl、Alt、Shift 或 Win，再按字母或数字".into(), cx);
                    return true;
                }
            },
        }
        self.notice = None;
        self.focus.focus(w, cx);
        cx.notify();
        true
    }

    pub fn apply_shortcut(
        &mut self,
        value: Option<&str>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> anyhow::Result<()> {
        let current = binding(&self.data.settings.prefs);
        let key = value
            .or(self.shortcut.draft.as_deref())
            .unwrap_or(current)
            .trim()
            .to_owned();
        let changed = !key.eq_ignore_ascii_case(current);
        if changed || !self.shortcut.active() && !key.is_empty() {
            let next = platform::reserve_shortcut(w, self.shortcut.id, &key)?;
            self.shortcut.reserved = Some(next);
            if changed {
                self.run(Command::Pref(json!({"shortcut":key})));
                if !self.pending {
                    self.shortcut.finish(w, false);
                }
            } else {
                self.shortcut.finish(w, true);
                self.feedback("快捷键已启用".into(), true, cx);
            }
        } else {
            self.shortcut.draft = None;
        }
        Ok(())
    }

    pub fn shortcut_row(&self, w: &Window, cx: &Cx) -> Div {
        let p = self.ink();
        let current = binding(&self.data.settings.prefs);
        let key = self.shortcut.draft.as_deref().unwrap_or(current);
        let recording = self.recording_shortcut(w);
        let conflict = !self.shortcut.active() && !current.is_empty();
        let enabled = !self.pending && !recording && (key != current || conflict);
        let display = if recording {
            let keys = prefix(w.modifiers());
            if keys.is_empty() {
                "请按组合键".to_owned()
            } else {
                format!("{keys}…")
            }
        } else if key.is_empty() {
            "未设置".into()
        } else {
            key.to_owned()
        };
        row()
            .gap_3()
            .child("灵动岛快捷键")
            .child(gap())
            .when(recording, |d| {
                d.child(label("Esc 取消 · 退格清除", 12., p.dim))
            })
            .when(!recording && conflict && key == current, |d| {
                d.child(label("未生效", 12., p.danger()))
            })
            .child(
                row()
                    .id("island-shortcut")
                    .track_focus(&self.shortcut.focus)
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(if recording { p.accent } else { p.line }))
                    .rounded(px(9.))
                    .h(px(32.))
                    .min_w(px(168.))
                    .px_3()
                    .bg(rgb(if recording { p.soft } else { p.bg }))
                    .justify_center()
                    .gap_2()
                    .hover(move |d| d.border_color(rgb(p.accent)))
                    .child(icon(
                        I::Keyboard,
                        16.,
                        if recording { p.accent } else { p.dim },
                    ))
                    .child(
                        label(display, 13., if recording { p.accent } else { p.text })
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.error.clear();
                        s.shortcut.focus.focus(w, cx);
                        cx.notify();
                    }))
                    .on_mouse_down_out(cx.listener(|s, _, w, cx| {
                        if s.recording_shortcut(w) {
                            s.focus.focus(w, cx);
                            cx.notify();
                        }
                    }))
                    .when(recording, |d| {
                        d.on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
                    }),
            )
            .child(
                button_if(
                    "register",
                    None,
                    "应用",
                    Action::Desktop("note.set_shortcut".into(), json!({})),
                    enabled,
                    cx,
                )
                .when(enabled, |d| tinted(d, p))
                .when(!enabled, |d| d.text_color(rgb(p.dim)).opacity(0.6)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Modifiers, binding, combination};
    use serde_json::json;

    #[test]
    fn default_preserves_disabled_and_custom_bindings() {
        assert_eq!(binding(&json!({})), "Ctrl+Shift+D");
        assert_eq!(binding(&json!({"shortcut":""})), "");
        assert_eq!(binding(&json!({"shortcut":"Ctrl+Alt+N"})), "Ctrl+Alt+N");
    }
    #[test]
    fn records_modified_letters_and_digits_only() {
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        let both = Modifiers {
            shift: true,
            ..ctrl
        };
        assert_eq!(combination("d", both).as_deref(), Some("Ctrl+Shift+D"));
        assert_eq!(combination("!", ctrl).as_deref(), Some("Ctrl+Shift+1"));
        assert_eq!(combination("v", ctrl).as_deref(), Some("Ctrl+V"));
        assert!(combination("d", Modifiers::default()).is_none());
        assert!(combination("enter", both).is_none());
    }
}
