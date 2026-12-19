use super::*;
use std::{fs, path::Path};

pub enum ClipboardFiles {
    Paths(Vec<PathBuf>),
    Picture(Vec<u8>),
}
impl ClipboardFiles {
    pub(super) fn read(item: ClipboardItem) -> Option<Self> {
        let mut paths = vec![];
        let mut picture = None;
        for entry in item.into_entries() {
            match entry {
                ClipboardEntry::ExternalPaths(files) => paths.extend_from_slice(files.paths()),
                ClipboardEntry::Image(image) => picture = Some(image.bytes),
                _ => {}
            }
        }
        // Explorer may advertise both a file list and a bitmap representation.
        if paths.is_empty() {
            picture.map(Self::Picture)
        } else {
            Some(Self::Paths(paths))
        }
    }
}

pub(super) fn stage(root: &Path, bytes: &[u8]) -> anyhow::Result<PathBuf> {
    let image = content::decode(bytes)?;
    let dir = root.join("drafts/clipboard").join(store::id());
    store::plain(&dir)?;
    fs::create_dir_all(&dir)?;
    let name = jiff::Zoned::now()
        .strftime("粘贴图片 %Y-%m-%d %H-%M-%S.png")
        .to_string();
    let path = dir.join(name);
    if let Err(err) = image.save_with_format(&path, image::ImageFormat::Png) {
        clear_staged(root, &path);
        return Err(err.into());
    }
    Ok(path)
}
pub fn clear_staged(root: &Path, path: &Path) {
    let Some(dir) = path.parent() else { return };
    if dir.parent() == Some(root.join("drafts/clipboard").as_path())
        && dir
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        && path
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|name| name.starts_with("粘贴图片 ") && name.ends_with(".png"))
        && store::plain(path).is_ok()
    {
        let _ = fs::remove_file(path);
        let _ = fs::remove_dir(dir);
    }
}

impl Desk {
    pub fn paste_files(&mut self, explicit: bool, w: &mut Window, cx: &mut Cx) -> bool {
        let editor = matches!(self.panel, Some(Panel::Task(_)));
        if self.look.is_some()
            || self.pending
            || self.splash.is_some()
            || !(editor
                || self.panel.is_none()
                    && matches!(self.page, Page::Files | Page::Board)
                    && (explicit || !self.search.focus_handle(cx).is_focused(w)))
        {
            return false;
        }
        let Some(files) = cx.read_from_clipboard().and_then(ClipboardFiles::read) else {
            if explicit {
                self.feedback("请先复制文件或截图".into(), false, cx);
            }
            return false;
        };
        if editor {
            self.add_clip(files, w, cx)
        } else {
            let filter = field("", "搜索任务", w, cx);
            self.subscription = Some(cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()));
            filter.update(cx, |v, cx| v.focus(w, cx));
            self.panel = Some(Panel::Utility(Utility::Paste(filter, files)));
            self.panel_at = Instant::now();
        }
        cx.notify();
        true
    }
    pub fn paste_picker(&self, filter: &Field, files: &ClipboardFiles, cx: &Cx) -> Div {
        let p = self.ink();
        let query = read(filter, cx).to_lowercase();
        let tasks = self
            .data
            .tasks
            .iter()
            .filter(|t| !t.deleted && t.title.to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        let summary = match files {
            ClipboardFiles::Picture(_) => "粘贴剪贴板中的图片".to_string(),
            ClipboardFiles::Paths(paths) => format!("粘贴 {} 个文件", paths.len()),
        };
        col()
            .gap_2()
            .child(label(summary, 13., p.dim))
            .child(Input::new(filter))
            .when(tasks.is_empty(), |d| {
                d.child(
                    btn(
                        "paste-new",
                        Some(I::Plus),
                        "新建任务并粘贴",
                        Action::PasteTo(String::new()),
                        cx,
                    )
                    .justify_start()
                    .w_full()
                    .text_color(rgb(p.accent)),
                )
            })
            .children(tasks.into_iter().map(|t| {
                btn(
                    t.id.clone(),
                    Some(I::ListChecks),
                    "",
                    Action::PasteTo(t.id.clone()),
                    cx,
                )
                .justify_start()
                .w_full()
                .gap_2()
                .h(px(38.))
                .child(
                    label(t.title.clone(), 14., p.text)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(icon(I::ChevronRight, 14., p.dim))
            }))
    }
    pub fn paste_to(&mut self, id: &str, w: &mut Window, cx: &mut Cx) {
        let task = if id.is_empty() {
            let Some(column) = self.data.settings.columns.first() else {
                return;
            };
            Item::new(column, "")
        } else {
            let Ok(task) = self.data.item(id) else { return };
            task.clone()
        };
        if let Some(Panel::Utility(Utility::Paste(_, files))) = self.panel.take() {
            self.task(task, w, cx);
            self.add_clip(files, w, cx);
        }
    }
    fn add_clip(&mut self, files: ClipboardFiles, w: &mut Window, cx: &mut Cx) {
        match files {
            ClipboardFiles::Paths(paths) => {
                let valid = paths
                    .into_iter()
                    .filter(|path| path.is_file())
                    .collect::<Vec<_>>();
                if valid.is_empty() {
                    self.feedback("仅支持粘贴文件，请不要选择文件夹".into(), false, cx);
                } else {
                    self.attach_paths(valid, w, cx)
                }
            }
            ClipboardFiles::Picture(bytes) => {
                let root = self.root.clone();
                self.job(
                    w,
                    cx,
                    move |_| stage(&root, &bytes),
                    |s, path, w, cx| s.attach_paths(vec![path], w, cx),
                );
            }
        }
    }
    fn attach_paths(&mut self, paths: Vec<PathBuf>, w: &mut Window, cx: &mut Cx) {
        if let Some(Panel::Task(edit)) = &mut self.panel {
            edit.paths.extend(paths);
            edit.page = TaskPage::Files;
            edit.calendar_open = false;
            self.panel_focus.focus(w, cx);
            self.schedule_draft(cx);
            cx.notify();
        } else {
            for path in paths {
                clear_staged(&self.root, &path)
            }
        }
    }
}
