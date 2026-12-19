use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

pub type Id = String;
pub fn id() -> Id {
    Uuid::now_v7().to_string()
}
pub fn now() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S").to_string()
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Column {
    pub id: Id,
    pub name: String,
    pub color: u32,
    pub done: bool,
    pub desc: bool,
}
impl Column {
    pub fn new(name: &str, color: u32, done: bool) -> Self {
        Self {
            id: id(),
            name: name.into(),
            color,
            done,
            desc: false,
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FileRef {
    #[serde(default = "id")]
    pub id: Id,
    #[serde(default = "id")]
    pub version: Id,
    #[serde(default)]
    pub history: Vec<Version>,
    #[serde(default)]
    pub deleted_at: i64,
    pub name: String,
    pub sha: String,
    pub size: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Version {
    pub id: Id,
    pub sha: String,
    pub size: u64,
    pub at: i64,
}
pub fn seconds() -> i64 {
    jiff::Timestamp::now().as_second()
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: Id,
    pub rev: u64,
    pub col: Id,
    pub title: String,
    pub notes: String,
    pub tags: Vec<String>,
    pub due: String,
    pub owner: String,
    #[serde(default)]
    pub source_id: String,
    pub done: bool,
    pub deleted: bool,
    pub mark: usize,
    pub checks: Vec<(String, bool)>,
    pub comments: Vec<(String, String, String)>,
    pub files: Vec<FileRef>,
    #[serde(default)]
    pub trashed: Vec<FileRef>,
    #[serde(default)]
    pub check_ids: Vec<Id>,
    #[serde(default)]
    pub comment_ids: Vec<Id>,
    #[serde(default)]
    pub deleted_at: i64,
}
impl Item {
    pub fn new(col: &Column, title: &str) -> Self {
        Self {
            id: id(),
            col: col.id.clone(),
            title: title.into(),
            done: col.done,
            ..Self::default()
        }
    }
    pub fn normalize(&mut self) {
        self.check_ids.resize_with(self.checks.len(), id);
        self.comment_ids.resize_with(self.comments.len(), id);
        if !self.deleted {
            self.deleted_at = 0;
        } else if self.deleted_at == 0 {
            self.deleted_at = seconds();
        }
    }
    pub fn has_valid_due_date(&self) -> bool {
        self.due.is_empty()
            || self
                .due
                .parse::<jiff::civil::Date>()
                .is_ok_and(|d| d.to_string() == self.due)
    }
    pub fn validate(&mut self) -> Result<()> {
        self.normalize();
        ensure!(
            self.checks
                .iter()
                .all(|x| !x.0.trim().is_empty() && x.0.chars().count() <= 500)
                && self
                    .comments
                    .iter()
                    .all(|x| !x.2.trim().is_empty() && x.2.chars().count() <= 10000),
            "清单或讨论长度无效"
        );
        self.title = self.title.trim().to_string();
        ensure!(
            !self.title.is_empty() && self.title.chars().count() <= 160,
            "标题应为 1 至 160 个字符"
        );
        ensure!(self.notes.chars().count() <= 200000, "描述超过 20 万字");
        ensure!(
            self.has_valid_due_date(),
            "请输入有效的截止日期，例如 2026-12-31"
        );
        self.tags.retain(|s| !s.trim().is_empty());
        self.tags.sort();
        self.tags.dedup();
        Ok(())
    }
    pub fn matches(&self, q: &str, files: bool) -> bool {
        (!files || !self.files.is_empty())
            && (q.is_empty()
                || matches_lower(&self.title, q)
                || self.tags.iter().any(|t| matches_lower(t, q)))
    }
}
// The query is folded once by the caller. Keep Unicode contextual casing
// (including Greek final sigma) for strings that need it.
fn matches_lower(text: &str, query: &str) -> bool {
    if query.is_ascii() && !query.is_empty() {
        let bytes = text.as_bytes();
        let first = query.as_bytes()[0];
        if bytes.iter().enumerate().any(|(i, b)| {
            b.eq_ignore_ascii_case(&first)
                && bytes[i..]
                    .get(..query.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(query.as_bytes()))
        }) {
            return true;
        }
        // U+0130 and the Kelvin sign can lowercase to ASCII.
        if (!query.contains('i') || !text.contains('İ'))
            && (!query.contains('k') || !text.contains('K'))
        {
            return false;
        }
    }
    // Han ideographs are unchanged by case conversion. For short literal
    // queries, search UTF-8 directly without lowercasing every title and tag.
    if query.len() <= 96
        && query
            .chars()
            .all(|c| matches!(c, '\u{3400}'..='\u{9fff}' | ' ' | '0'..='9'))
    {
        return text.contains(query);
    }
    text.to_lowercase().contains(query)
}
#[cfg(windows)]
fn natural(a: &str, b: &str) -> Ordering {
    #[link(name = "shlwapi")]
    unsafe extern "system" {
        fn StrCmpLogicalW(a: *const u16, b: *const u16) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (a, b) = (wide(a), wide(b));
    // The UTF-16 buffers live until the call returns and both end with NUL.
    unsafe { StrCmpLogicalW(a.as_ptr(), b.as_ptr()) }.cmp(&0)
}
#[cfg(not(windows))]
fn natural(a: &str, b: &str) -> Ordering {
    a.cmp(b)
}
fn compare(a: &Item, b: &Item, desc: bool) -> Ordering {
    let key = |x: &Item| (!x.done, x.mark == 0, x.mark, x.tags.is_empty());
    let order = key(a)
        .cmp(&key(b))
        .then_with(|| a.tags.cmp(&b.tags))
        .then_with(|| {
            (a.due.is_empty(), &a.due, a.files.is_empty()).cmp(&(
                b.due.is_empty(),
                &b.due,
                b.files.is_empty(),
            ))
        })
        .then_with(|| natural(&a.title, &b.title));
    if desc { order.reverse() } else { order }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(skip)]
    pub members: Vec<(String, String)>,
    pub dark: bool,
    pub name: String,
    pub columns: Vec<Column>,
    pub marks: Vec<String>,
    #[serde(default)]
    pub mark_ids: Vec<Id>,
    #[serde(default)]
    pub colors: Vec<u32>,
    #[serde(default = "id")]
    pub space: Id,
    #[serde(default)]
    pub storage: Option<PathBuf>,
    #[serde(default)]
    pub prefs: serde_json::Value,
    #[serde(default)]
    pub cleanup: serde_json::Value,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: false,
            name: "我".into(),
            members: vec![],
            columns: vec![
                Column::new("待处理", 0x8290ab, false),
                Column::new("进行中", 0x5069ed, false),
                Column::new("已完成", 0x1ba883, true),
            ],
            marks: vec!["紧急".into(), "重要".into(), "普通".into()],
            mark_ids: (0..3).map(|_| id()).collect(),
            colors: vec![0xd4384f, 0xb46b13, 0x405ded],
            space: id(),
            storage: None,
            prefs: Default::default(),
            cleanup: Default::default(),
        }
    }
}
#[derive(Clone, Default)]
pub struct Board {
    pub settings: Settings,
    pub tasks: Vec<Arc<Item>>,
    pub log: Vec<(String, String)>,
}
impl Board {
    pub fn owners(&self) -> Vec<(String, String)> {
        if self.settings.members.is_empty() {
            vec![(
                sha256(self.settings.space.as_bytes())[..32].to_owned(),
                self.settings.name.clone(),
            )]
        } else {
            self.settings.members.clone()
        }
    }
    pub fn resolve_owner(&self, value: &str) -> Result<String> {
        if value.is_empty() {
            return Ok(String::new());
        }
        let owners = self.owners();
        if let Some((k, _)) = owners.iter().find(|(k, _)| k == value) {
            return Ok(k.clone());
        }
        let mut matches = owners.iter().filter(|(_, name)| name == value);
        let hit = matches.next().context("未找到归属成员，请按成员列表选择")?;
        ensure!(matches.next().is_none(), "存在同名成员，请选择具体账号");
        Ok(hit.0.clone())
    }
    pub fn owner_label(&self, key: &str) -> String {
        if key.is_empty() {
            return String::new();
        }
        self.owners()
            .into_iter()
            .find(|(k, _)| k == key)
            .map_or_else(
                || format!("{}（历史）", key.chars().take(10).collect::<String>()),
                |(_, s)| s,
            )
    }
    pub fn completion(&self) -> (usize, usize) {
        self.tasks
            .iter()
            .filter(|t| !t.deleted)
            .fold((0, 0), |(done, all), t| {
                (done + usize::from(t.done), all + 1)
            })
    }
    pub fn column(&self, id: &str) -> Result<&Column> {
        self.settings
            .columns
            .iter()
            .find(|c| c.id == id)
            .context("状态不存在")
    }
    pub fn item(&self, id: &str) -> Result<&Item> {
        self.tasks
            .iter()
            .find(|t| t.id == id)
            .map(AsRef::as_ref)
            .context("任务不存在")
    }
    fn index(&self, id: &str) -> Result<usize> {
        self.tasks
            .iter()
            .position(|t| t.id == id)
            .context("任务不存在")
    }
    fn put(&mut self, t: Item, before: Option<&str>) -> Result<()> {
        let col = self.column(&t.col)?;
        let i = if let Some(anchor) = before {
            if anchor.is_empty() {
                self.tasks.len()
            } else {
                ensure!(self.item(anchor)?.col == t.col, "目标状态已变化");
                self.index(anchor)?
            }
        } else {
            self.tasks
                .iter()
                .position(|s| s.col == t.col && !s.deleted && compare(&t, s, col.desc).is_lt())
                .unwrap_or(self.tasks.len())
        };
        self.tasks.insert(i, Arc::new(t));
        Ok(())
    }
}
#[derive(Clone)]
pub enum Command {
    Save(Box<Item>, Vec<PathBuf>),
    Move(Id, Id, Option<Id>),
    Toggle(Id),
    Trash(Id),
    Restore(Id, Id),
    Purge(Id),
    Copy(Id),
    Column(Column),
    Reorder(Id, Id),
    RemoveColumn(Id, Option<Id>),
    Sort(Id, bool),
    Complete(Id, bool),
    RecycleDone(Id),
    Profile(String, bool),
    Import(Vec<Item>),
    Backup(PathBuf),
    Markers(Vec<(Id, String, u32)>),
    File(Id, FileOp),
    Pref(serde_json::Value),
    Rules(serde_json::Value),
    Clean(String, i64),
    ColumnAt(Column, usize),
    Migrate(PathBuf),
    Replace(Box<Board>, String),
    RestoreBundle(Box<Board>, PathBuf, String, String),
    Batch(Vec<(Item, Vec<PathBuf>)>),
    Composite(Vec<Command>),
    CheckSnapshot(String),
}
// Only remove bytes this transaction installed. Identical, pre-existing content is shared.
#[derive(Default)]
struct Staged(Vec<PathBuf>);
impl Drop for Staged {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}
fn stage(dir: &Path, p: &Path, staged: &mut Staged) -> Result<FileRef> {
    let name = p
        .file_name()
        .and_then(|v| v.to_str())
        .context("无效文件名")?
        .to_string();
    let mut input = fs::File::open(p)?;
    ensure!(input.metadata()?.is_file(), "只能添加文件");
    plain(dir)?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{}.part", id()));
    let transfer = (|| -> Result<_> {
        let mut out = fs::File::create_new(&tmp)?;
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut buf = vec![0; 256 * 1024];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            size += n as u64;
        }
        out.sync_all()?;
        drop(out);
        let sha = digest(hash);
        let target = dir.join(&sha);
        if target.exists() {
            verify(&target, &sha, size)?;
        } else {
            fs::rename(&tmp, &target)?;
            staged.0.push(target);
        }
        Ok(FileRef {
            id: id(),
            version: id(),
            name,
            sha,
            size,
            ..Default::default()
        })
    })();
    if tmp.exists() {
        let _ = fs::remove_file(&tmp);
    }
    transfer
}
fn digest(h: Sha256) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in h.finalize() {
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}
fn valid_digest(sha: &str) -> bool {
    sha.len() == 64 && sha.bytes().all(|c| c.is_ascii_hexdigit())
}
pub fn verify(path: &Path, sha: &str, size: u64) -> Result<()> {
    ensure!(valid_digest(sha), "无效附件编号");
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    let mut n = 0;
    loop {
        let k = f.read(&mut buf)?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    ensure!(n == size && digest(h) == sha, "附件校验失败");
    Ok(())
}
impl Command {
    pub fn is_gesture(&self) -> bool {
        matches!(self, Self::Toggle(_) | Self::Move(..))
    }
}

impl Board {
    // Only these three commands are pure in-memory edits. They never stage files.
    pub fn preview_gestures<'a>(
        &self,
        commands: impl IntoIterator<Item = &'a Command>,
    ) -> Result<Self> {
        let mut next = self.clone();
        for command in commands {
            ensure!(command.is_gesture(), "该操作不能预览");
            next.apply(command.clone(), Path::new(""), &mut Staged::default())?;
        }
        Ok(next)
    }
    pub fn blobs(&self, root: &Path) -> PathBuf {
        self.settings
            .storage
            .clone()
            .unwrap_or_else(|| root.join("attachments"))
    }
    fn apply(&mut self, cmd: Command, root: &Path, staged: &mut Staged) -> Result<String> {
        use Command::*;
        let trash = matches!(cmd, Trash(_));
        let complete = if let Complete(_, done) = cmd {
            Some(done)
        } else {
            None
        };
        Ok(match cmd {
            Markers(rows) => self.set_markers(rows)?,
            File(key, op) => self.file_op(root, staged, &key, op)?,
            Pref(patch) => {
                for (k, v) in patch.as_object().context("偏好无效")? {
                    self.settings.prefs[k] = v.clone();
                }
                String::new()
            }
            Rules(rules) => {
                self.settings.cleanup = rules;
                "已保存清理设置".into()
            }
            Clean(kind, cutoff) => self.clean(&kind, cutoff)?,
            ColumnAt(c, i) => {
                let k = c.id.clone();
                let msg = self.apply(Column(c), root, staged)?;
                let cols = &mut self.settings.columns;
                let pos = cols.iter().position(|v| v.id == k).unwrap();
                let row = cols.remove(pos);
                cols.insert(i.min(cols.len()), row);
                msg
            }
            Migrate(path) => self.migrate(root, &path, staged)?,
            RestoreBundle(board, source, fingerprint, _) => {
                ensure!(
                    read_bundle(&source)?.1 == fingerprint,
                    "备份发生变化，请重新预览"
                );
                copy_blobs(
                    &board,
                    &source.join("attachments"),
                    &self.blobs(root),
                    staged,
                )?;
                *self = *board;
                "已恢复备份".into()
            }
            Replace(board, msg) => {
                *self = *board;
                msg
            }
            CheckSnapshot(hash) => {
                ensure!(hash == self.fingerprint()?, "当前资料已变化，请重新预览");
                String::new()
            }
            Composite(cmds) => {
                let mut msg = String::new();
                for cmd in cmds {
                    msg = self.apply(cmd, root, staged)?;
                }
                msg
            }
            Batch(rows) => self.batch(root, staged, rows)?,
            Save(t, files) => {
                let mut t = *t;
                ensure!(
                    !t.deleted && t.mark <= self.settings.marks.len(),
                    "任务或标识已变化"
                );
                t.validate()?;
                let col = self.column(&t.col)?.clone();
                let prev = if t.rev > 0 {
                    let i = self.index(&t.id)?;
                    let old = &self.tasks[i];
                    ensure!(old.rev == t.rev && !old.deleted, "任务已经变化，请重新打开");
                    ensure!(t.files.iter().all(|f| old.files.contains(f)), "未知附件");
                    t.trashed.clone_from(&old.trashed);
                    for file in old.files.iter().filter(|f| !t.files.contains(f)) {
                        let mut f = file.clone();
                        f.deleted_at = seconds();
                        t.trashed.push(f);
                    }
                    Some(i)
                } else {
                    ensure!(
                        self.item(&t.id).is_err() && t.files.is_empty() && t.trashed.is_empty(),
                        "任务编号重复或附件无效"
                    );
                    None
                };
                if prev.is_none_or(|i| self.tasks[i].owner != t.owner) {
                    t.owner = self.resolve_owner(&t.owner)?;
                }
                for p in files {
                    let file = stage(&self.blobs(root), &p, staged)?;
                    if !t
                        .files
                        .iter()
                        .any(|f| f.sha == file.sha && f.name == file.name)
                    {
                        t.files.push(file);
                    }
                }
                let label = if prev.is_some() { "编辑" } else { "新建" };
                let msg = format!("{label}任务「{}」", t.title);
                t.rev += 1;
                if let Some(i) = prev {
                    if self.tasks[i].col == col.id {
                        self.tasks[i] = Arc::new(t);
                    } else {
                        let source = self.column(&self.tasks[i].col)?.done;
                        self.tasks.remove(i);
                        if source || col.done {
                            t.done = col.done;
                        }
                        self.put(t, None)?;
                    }
                } else {
                    self.put(t, None)?;
                }
                msg
            }
            Move(key, col, before) => {
                let i = self.index(&key)?;
                ensure!(!self.tasks[i].deleted, "已回收");
                let mut t = (*self.tasks.remove(i)).clone();
                if t.col != col {
                    let target = self.column(&col)?.done;
                    if self.column(&t.col)?.done || target {
                        t.done = target;
                    }
                    t.col = col;
                }
                t.rev += 1;
                let msg = format!("移动任务「{}」", t.title);
                self.put(t, before.as_deref())?;
                msg
            }
            Toggle(key) | Trash(key) => {
                let i = self.index(&key)?;
                let t = Arc::make_mut(&mut self.tasks[i]);
                ensure!(!t.deleted, "已回收");
                t.rev += 1;
                let op = if trash {
                    t.deleted = true;
                    t.deleted_at = seconds();
                    "回收"
                } else {
                    t.done = !t.done;
                    if t.done { "完成" } else { "重新打开" }
                };
                format!("{op}任务「{}」", t.title)
            }
            Restore(key, col) => {
                self.column(&col)?;
                let i = self.index(&key)?;
                let t = Arc::make_mut(&mut self.tasks[i]);
                ensure!(t.deleted, "任务未被回收");
                t.deleted = false;
                t.deleted_at = 0;
                t.col = col;
                t.rev += 1;
                format!("恢复任务「{}」", t.title)
            }
            Purge(key) => {
                let i = self.index(&key)?;
                ensure!(self.tasks[i].deleted, "只可彻底删除已回收任务");
                self.tasks.remove(i);
                "彻底删除回收任务".into()
            }
            Copy(key) => {
                let mut t = self.item(&key)?.clone();
                ensure!(!t.deleted, "已回收");
                t.id = id();
                t.rev = 1;
                t.source_id.clear();
                t.title.push_str("（副本）");
                t.validate()?;
                t.files.clear();
                t.trashed.clear();
                t.check_ids.clear();
                t.comment_ids.clear();
                t.comments.clear();
                for check in &mut t.checks {
                    check.1 = false;
                }
                t.normalize();
                self.put(t, None)?;
                "复制任务".into()
            }
            Column(mut c) => {
                c.name = c.name.trim().to_string();
                ensure!(
                    !c.name.is_empty() && c.name.chars().count() <= 40,
                    "状态名称应为 1 至 40 个字符"
                );
                let cols = &mut self.settings.columns;
                ensure!(
                    !cols.iter().any(|x| x.name == c.name && x.id != c.id),
                    "已有同名状态"
                );
                let msg = format!("保存状态「{}」", c.name);
                if let Some(old) = cols.iter_mut().find(|x| x.id == c.id) {
                    *old = c;
                } else {
                    cols.push(c);
                }
                msg
            }
            Reorder(a, b) => {
                let cols = &mut self.settings.columns;
                let i = cols.iter().position(|c| c.id == a).context("状态不存在")?;
                let j = cols.iter().position(|c| c.id == b).context("状态不存在")?;
                let c = cols.remove(i);
                cols.insert(j, c);
                "调整状态顺序".into()
            }
            RemoveColumn(key, to) => {
                let source = self.column(&key)?.done;
                if let Some(target) = &to {
                    self.column(target)?;
                    ensure!(target != &key, "不能移入自身");
                }
                let target = to.as_deref().map(|k| self.column(k).cloned()).transpose()?;
                let mut moved = Vec::new();
                self.tasks.retain_mut(|row| {
                    if row.deleted || row.col != key {
                        return true;
                    }
                    let t = Arc::make_mut(row);
                    t.rev += 1;
                    if let Some(dest) = &target {
                        t.col = dest.id.clone();
                        if source || dest.done {
                            t.done = dest.done;
                        }
                        moved.push(row.clone());
                        false
                    } else {
                        t.deleted = true;
                        t.deleted_at = seconds();
                        true
                    }
                });
                if let Some(dest) = target {
                    moved.sort_by(|a, b| compare(a, b, dest.desc));
                    self.tasks.extend(moved);
                }
                self.settings.columns.retain(|c| c.id != key);
                "删除状态".into()
            }
            Sort(col, desc) => {
                self.settings
                    .columns
                    .iter_mut()
                    .find(|x| x.id == col)
                    .context("状态不存在")?
                    .desc = desc;
                let mut rows = self
                    .tasks
                    .iter()
                    .filter(|t| !t.deleted && t.col == col)
                    .cloned()
                    .collect::<Vec<_>>();
                rows.sort_by(|a, b| compare(a, b, desc));
                self.tasks.retain(|t| t.deleted || t.col != col);
                self.tasks.extend(rows);
                "整理任务顺序".into()
            }
            Complete(col, _) | RecycleDone(col) => {
                self.column(&col)?;
                for row in self.tasks.iter_mut().filter(|t| !t.deleted && t.col == col) {
                    let t = Arc::make_mut(row);
                    match complete {
                        Some(done) => t.done = done,
                        _ => t.deleted = t.done,
                    }
                    t.normalize();
                    t.rev += 1;
                }
                "批量处理任务".into()
            }
            Profile(name, dark) => {
                ensure!(!name.trim().is_empty(), "请输入昵称");
                self.settings.dark = dark;
                self.settings.name = name.trim().into();
                "更新个人偏好".into()
            }
            Import(items) => {
                let mut seen = self
                    .tasks
                    .iter()
                    .filter(|t| !t.deleted)
                    .map(|t| (t.col.clone(), t.title.trim().to_string()))
                    .collect::<std::collections::HashSet<_>>();
                ensure!(
                    !items.is_empty() && items.len() <= 50_000,
                    "每次请导入 1 至 50000 行"
                );
                let mut ids = self
                    .tasks
                    .iter()
                    .map(|t| t.id.clone())
                    .collect::<std::collections::HashSet<_>>();
                let mut count = 0;
                for mut item in items {
                    item.validate()?;
                    self.column(&item.col)?;
                    if !seen.insert((item.col.clone(), item.title.clone())) {
                        continue;
                    }
                    ensure!(
                        ids.insert(item.id.clone())
                            && item.files.is_empty()
                            && item.rev == 0
                            && !item.deleted,
                        "导入记录无效"
                    );
                    item.rev = 1;
                    self.tasks.push(Arc::new(item));
                    count += 1;
                }
                format!("导入 {count} 条任务")
            }
            Backup(_) => unreachable!(),
        })
    }
}

mod bundle;
pub use bundle::*;
mod extras;
mod replica;
pub use extras::*;
const APP_ID: i64 = 0x54595231;
// A drop normally changes just one position. Fold the bounded journal into
// the existing snapshot when it fills, or when a structural edit changes IDs.
const MAX_ORDER_MOVES: usize = 128;
pub struct Store {
    pub(crate) conn: Connection,
    pub root: PathBuf,
    pub board: Board,
    pub sequence: u64,
    replica: Option<replica::Replica>,
    incoming: Option<replica::Replica>,
    _lock: fs::File,
}
impl Store {
    pub fn conn(&self) -> &Connection {
        &self.conn
    }
    pub fn open(root: &Path) -> Result<Self> {
        plain(root)?;
        fs::create_dir_all(root)?;
        for name in [
            "tongye-rust.json",
            "personal.sqlite",
            "personal.sqlite-wal",
            "personal.sqlite-shm",
            "session.lock",
            "attachments",
            "drafts",
            "working",
        ] {
            plain(&root.join(name))?;
        }
        let marker = root.join("tongye-rust.json");
        let initializing = !marker.exists();
        if initializing {
            ensure!(
                fs::read_dir(root)?.next().is_none(),
                "资料目录中已有其他文件，请使用空目录"
            );
            let mut f = fs::File::create_new(&marker)?;
            f.write_all(b"{\"product\":\"tongye-rust\",\"schema\":1}")?;
            f.sync_all()?;
        }
        ensure!(
            fs::read(&marker)? == b"{\"product\":\"tongye-rust\",\"schema\":1}",
            "资料不属于当前版本"
        );
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("session.lock"))?;
        lock.try_lock().context("此空间已在运行，请返回原窗口")?;
        let file = root.join("personal.sqlite");
        let fresh = !file.exists();
        ensure!(!fresh || initializing, "资料库缺失，请从备份恢复");
        let mut conn = Connection::open(file)?;
        if fresh {
            let tx = conn.transaction()?;
            tx.pragma_update(None, "application_id", APP_ID)?;
            tx.execute_batch(
                "PRAGMA user_version=1;
              CREATE TABLE items(id TEXT PRIMARY KEY, body TEXT NOT NULL);
              CREATE TABLE meta(key TEXT PRIMARY KEY,value TEXT NOT NULL);
              CREATE TABLE events(ts TEXT NOT NULL,msg TEXT NOT NULL);",
            )?;
            tx.execute(
                "INSERT INTO meta VALUES('settings',?1),('order','[]')",
                [serde_json::to_string(&Settings::default())?],
            )?;
            tx.commit()?;
        }
        let pragma = |q| conn.query_row(q, [], |r| r.get::<_, i64>(0));
        ensure!(
            pragma("PRAGMA application_id")? == APP_ID && pragma("PRAGMA user_version")? == 1,
            "无法识别数据库版本"
        );
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;",
        )?;
        let meta = |k: &str| {
            conn.query_row("SELECT value FROM meta WHERE key=?1", [k], |r| {
                r.get::<_, String>(0)
            })
        };
        let mut settings: Settings = serde_json::from_str(&meta("settings")?)?;
        settings.mark_ids.resize_with(settings.marks.len(), id);
        settings.colors.resize(settings.marks.len(), 0x405ded);
        if let Some(storage) = &settings.storage {
            check_storage(storage, &settings.space)?;
        }
        let mut upgraded = Vec::new();
        let mut order: Vec<Id> = serde_json::from_str(&meta("order")?)?;
        let moves = meta("order_moves").optional()?;
        if let Some(raw) = moves {
            let changes: Vec<(usize, usize)> = serde_json::from_str(&raw)?;
            ensure!(changes.len() <= MAX_ORDER_MOVES, "排序记录异常");
            for (from, to) in changes {
                ensure!(from < order.len() && to < order.len(), "排序记录越界");
                let key = order.remove(from);
                order.insert(to, key);
            }
        }
        let mut rows = std::collections::HashMap::with_capacity(order.len());
        let mut encoded = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT body FROM items")?;
            let mut records = stmt.query([])?;
            while let Some(record) = records.next()? {
                let body = record.get_ref(0)?.as_str()?;
                let mut item: Item = serde_json::from_str(body)?;
                item.normalize();
                check_item(&item)?;
                encoded.clear();
                serde_json::to_writer(&mut encoded, &item)?;
                if encoded != body.as_bytes() {
                    upgraded.push((
                        item.id.clone(),
                        String::from_utf8(std::mem::take(&mut encoded))?,
                    ));
                }
                ensure!(
                    item.files.iter().all(|f| valid_digest(&f.sha)
                        && Path::new(&f.name).file_name().and_then(|n| n.to_str())
                            == Some(&f.name)),
                    "损坏的附件记录"
                );
                rows.insert(item.id.clone(), Arc::new(item));
            }
        }
        let tasks = order
            .into_iter()
            .map(|id| rows.remove(&id).context("任务记录缺失"))
            .collect::<Result<Vec<_>>>()?;
        ensure!(rows.is_empty(), "任务索引不完整");
        let tx = conn.transaction()?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS requests(id TEXT PRIMARY KEY,stamp INTEGER NOT NULL,fingerprint TEXT NOT NULL,result TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS drafts(id TEXT PRIMARY KEY,body TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS tombstones(id TEXT PRIMARY KEY);")?;
        for (k, text) in upgraded {
            tx.execute("UPDATE items SET body=?2 WHERE id=?1", params![k, text])?;
        }
        tx.execute(
            "UPDATE meta SET value=?1 WHERE key='settings' AND value<>?1",
            [serde_json::to_string(&settings)?],
        )?;
        tx.commit()?;
        let log = conn
            .prepare("SELECT ts,msg FROM events ORDER BY rowid DESC LIMIT 300")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Self {
            board: Board {
                settings,
                tasks,
                log,
            },
            conn,
            root: root.into(),
            sequence: 0,
            replica: None,
            incoming: None,
            _lock: lock,
        })
    }
    pub fn execute(&mut self, cmd: Command) -> Result<String> {
        self.commit(cmd, None, None)
    }
    pub fn commit(
        &mut self,
        cmd: Command,
        request: Option<(&str, &str, &str)>,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<String> {
        self.commit_inner(cmd, request, cancel, &[])
    }
    pub fn execute_gestures(&mut self, cmds: &[Command]) -> Result<String> {
        let (first, tail) = cmds.split_first().context("没有待处理的操作")?;
        ensure!(cmds.iter().all(Command::is_gesture), "不支持的连续操作");
        self.commit_inner(first.clone(), None, None, tail)
    }
    fn commit_inner(
        &mut self,
        cmd: Command,
        request: Option<(&str, &str, &str)>,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        tail: &[Command],
    ) -> Result<String> {
        if let Command::Backup(parent) = cmd {
            return self.backup(&parent);
        }
        if let Command::RestoreBundle(_, _, _, current) = &cmd {
            ensure!(*current == self.state_hash()?, "资料已更改，请重新预览");
        }
        let mut next = self.board.clone();
        let mut staged = Staged::default();
        let clean_logs = match &cmd {
            Command::Clean(k, at) if k == "logs" => Some(*at),
            _ => None,
        };
        let moving = matches!(cmd, Command::Migrate(_));
        let sweeping = matches!(
            cmd,
            Command::File(_, FileOp::Purge)
                | Command::Purge(_)
                | Command::Clean(..)
                | Command::Replace(..)
                | Command::RestoreBundle(..)
        );
        let gestures = cmd.is_gesture();
        let mut changes = Vec::new();
        let mut touched = Vec::new();
        let mut messages = Vec::with_capacity(1 + tail.len());
        for action in std::iter::once(cmd).chain(tail.iter().cloned()) {
            if let Command::Toggle(key) | Command::Move(key, ..) = &action {
                touched.push(key.clone());
            }
            let moved = match &action {
                Command::Move(id, ..) => Some((id.clone(), next.index(id)?)),
                _ => None,
            };
            let message = next.apply(action, &self.root, &mut staged)?;
            if !message.is_empty() {
                messages.push(message);
            }
            if let Some((id, from)) = moved {
                let to = next.index(&id)?;
                if from != to {
                    changes.push((from, to));
                }
            }
        }
        let garbage = if moving || sweeping {
            self.board.obsolete(&next, &self.root, moving)
        } else {
            vec![]
        };
        let doc = self.change_doc(&next)?;
        // Unchanged rows share the same allocation across snapshots. Edits, toggles
        // and preference changes preserve order, so they need no ID hash table.
        let before = &self.board.tasks;
        let same_order = !gestures
            && before.len() == next.tasks.len()
            && before
                .iter()
                .zip(&next.tasks)
                .all(|(a, b)| Arc::ptr_eq(a, b) || a.id == b.id);
        let mut previous = if gestures || same_order {
            std::collections::HashMap::new()
        } else {
            before.iter().map(|row| (&row.id, row)).collect()
        };
        let tx = self.conn.transaction()?;
        if let Some(bytes) = &doc {
            tx.execute(
                "INSERT OR REPLACE INTO meta VALUES(\'document\',?1)",
                [&bytes.data],
            )?;
        }
        if next.settings != self.board.settings {
            tx.execute(
                "UPDATE meta SET value=?1 WHERE key='settings'",
                [serde_json::to_string(&next.settings)?],
            )?;
        }
        let mut snapshot = !gestures && !same_order;
        if !changes.is_empty() {
            let raw: Option<String> = tx
                .query_row(
                    "SELECT value FROM meta WHERE key='order_moves'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            let mut journal: Vec<(usize, usize)> =
                serde_json::from_str(raw.as_deref().unwrap_or("[]"))?;
            journal.extend(changes);
            snapshot = next.tasks.len() < 256 || journal.len() > MAX_ORDER_MOVES;
            if !snapshot {
                tx.execute(
                    "INSERT OR REPLACE INTO meta VALUES('order_moves',?1)",
                    [serde_json::to_string(&journal)?],
                )?;
            }
        }
        if snapshot {
            tx.execute("DELETE FROM meta WHERE key='order_moves'", [])?;
            let order = next.tasks.iter().map(|t| &t.id).collect::<Vec<_>>();
            tx.execute(
                "UPDATE meta SET value=?1 WHERE key='order'",
                [serde_json::to_string(&order)?],
            )?;
        }
        {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO items VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET body=excluded.body",
            )?;
            if gestures {
                // Shifted rows keep their payloads. Write only the edited tasks.
                touched.sort_unstable();
                touched.dedup();
                for id in touched {
                    let item = next.item(&id)?;
                    upsert.execute(params![id, serde_json::to_string(item)?])?;
                }
            } else {
                for (index, row) in next.tasks.iter().enumerate() {
                    let unchanged = if same_order {
                        Arc::ptr_eq(row, &before[index])
                    } else {
                        previous
                            .remove(&row.id)
                            .is_some_and(|old| Arc::ptr_eq(row, old))
                    };
                    if unchanged {
                        continue;
                    }
                    upsert.execute(params![row.id, serde_json::to_string(row.as_ref())?])?;
                }
            }
        }
        for key in previous.keys() {
            tx.execute("DELETE FROM items WHERE id=?1", [key])?;
            tx.execute("INSERT OR IGNORE INTO tombstones VALUES(?1)", [key])?;
        }
        if let Some(cut) = clean_logs {
            tx.execute(
                "DELETE FROM events WHERE strftime('%s',ts,'utc')+0 <= ?1",
                [cut],
            )?;
        }
        if let Some((key, fingerprint, result)) = request {
            tx.execute(
                "DELETE FROM requests WHERE stamp<?1",
                [seconds() - 30 * 86400],
            )?;
            tx.execute(
                "INSERT INTO requests VALUES(?1,?2,?3,?4)",
                params![key, seconds(), fingerprint, result],
            )?;
        }
        ensure!(
            !cancel.is_some_and(|v| v.load(std::sync::atomic::Ordering::Acquire)),
            "已取消"
        );
        let ts = now();
        if !messages.is_empty() {
            let mut insert = tx.prepare_cached("INSERT INTO events VALUES(?1,?2)")?;
            for msg in &messages {
                insert.execute(params![ts, msg])?;
            }
        }
        tx.commit()?;
        staged.0.clear();
        for path in garbage {
            if plain(&path).is_ok() {
                let _ = fs::remove_file(path);
            }
        }
        let msg = messages.last().cloned().unwrap_or_default();
        for entry in messages {
            next.log.insert(0, (ts.clone(), entry));
        }
        next.log.truncate(300);
        self.sequence = self.sequence.wrapping_add(1);
        self.replica = doc;
        self.board = next;
        Ok(msg)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("tongye-test-{}", id())))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            if self.0.starts_with(std::env::temp_dir())
                && self
                    .0
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("tongye-test-")
            {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }
    #[test]
    fn queued_edits_rollback_and_order_survive_reopen() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        let lane = s.board.settings.columns[0].clone();
        let rows = (0..300).map(|i| Item::new(&lane, &i.to_string())).collect();
        s.execute(Command::Import(rows))?;
        let key = s.board.tasks[0].id.clone();
        let end = s.board.tasks[299].id.clone();
        let old = s.board.tasks[0].done;
        let actions = [
            Command::Toggle(key.clone()),
            Command::Move(key.clone(), lane.id.clone(), Some(end)),
            Command::Toggle(key.clone()),
        ];
        let preview = s.board.preview_gestures(&actions)?;
        let same = |a: &Board, b: &Board| {
            a.tasks
                .iter()
                .map(|t| (&t.id, t.done, t.rev))
                .eq(b.tasks.iter().map(|t| (&t.id, t.done, t.rev)))
        };
        let logs = s.board.log.len();
        s.execute_gestures(&actions)?;
        assert_eq!(s.board.log.len(), logs + 3);
        assert!(same(&s.board, &preview));
        assert_eq!(s.board.tasks[298].id, key);
        // The drag target uses an empty anchor for the end of the lane.
        let reorder =
            |before: &str| Command::Move(key.clone(), lane.id.clone(), Some(before.into()));
        let bad = [Command::Toggle(key.clone()), reorder("missing")];
        assert!(s.execute_gestures(&bad).is_err());
        assert_eq!(s.board.item(&key)?.done, old);
        let cancel = std::sync::atomic::AtomicBool::new(true);
        assert!(s.commit(reorder(""), None, Some(&cancel)).is_err());
        drop(s);
        let mut s = Store::open(&tmp.0)?;
        assert!(same(&s.board, &preview));
        let mut changes = Vec::new();
        for i in 0..MAX_ORDER_MOVES {
            changes.push(reorder(if i % 2 == 0 { "" } else { &preview.tasks[0].id }));
        }
        s.execute_gestures(&changes)?;
        let folded = s.board.clone();
        assert_eq!(folded.tasks[0].id, key);
        drop(s);
        let mut s = Store::open(&tmp.0)?;
        assert!(same(&s.board, &folded));
        s.execute(reorder(""))?;
        s.execute(Command::Save(Box::new(Item::new(&lane, "extra")), vec![]))?;
        let expected = s.board.clone();
        drop(s);
        assert!(same(&Store::open(&tmp.0)?.board, &expected));
        Ok(())
    }
    #[test]
    fn searches_keep_unicode_lowercase_semantics() {
        for s in [
            "任务 Test123",
            "İstanbul",
            "Kelvin",
            "ΕΛΛΗΝΟΣ",
            "ǅ中文",
            "项目 123 中文A",
            "MIXED🌲",
        ] {
            for q in [
                "test",
                "123",
                "i",
                "k",
                "ς",
                "ǆ",
                "中文",
                "xed",
                "🌲",
                "missing",
                "项目 123",
                "中文a",
            ] {
                assert_eq!(matches_lower(s, q), s.to_lowercase().contains(q));
            }
        }
    }
    #[test]
    fn incremental_replication_is_atomic_and_idempotent() -> Result<()> {
        let tmp = Temp::new();
        let space = id();
        let mut a = Store::open(&tmp.0.join("a"))?;
        let task = Item::new(&a.board.settings.columns[0], "变更传输");
        let key = task.id.clone();
        a.execute(Command::Save(Box::new(task), vec![]))?;
        a.enable_team(&space, None)?;
        let mut b = Store::open(&tmp.0.join("b"))?;
        b.enable_team(&space, Some(&a.changes_for(&[])?))?;
        assert!(a.changes_for(b.history())?.is_empty());
        a.execute(Command::Toggle(key.clone()))?;
        let patch = a.changes_for(b.history())?;
        assert!(!patch.is_empty() && patch.len() < a.changes_for(&[])?.len());
        let before = b.sequence;
        assert!(
            b.sync_doc(&patch[..patch.len() - 1], a.history(), "a", "e")
                .is_err()
        );
        assert_eq!(b.sequence, before);
        assert!(!b.board.item(&key)?.done);
        assert!(b.sync_doc(&patch, a.history(), "a", "e")?);
        assert!(!b.sync_doc(&patch, a.history(), "a", "e")?);
        drop(b);
        let mut b = Store::open(&tmp.0.join("b"))?;
        b.enable_team(&space, None)?;
        assert!(b.board.item(&key)?.done);
        assert!(b.changes_for(a.history())?.is_empty());
        // Receive the second change first. It must stay invisible until the parent arrives.
        a.execute(Command::Toggle(key.clone()))?;
        let parent = a.changes_for(b.history())?;
        let history = a.history().to_vec();
        a.execute(Command::Toggle(key.clone()))?;
        let child = a.changes_for(&history)?;
        assert!(child.len() < a.changes_for(&[])?.len());
        let sequence = b.sequence;
        assert!(!b.sync_doc(&child, a.history(), "a", "e")?);
        assert!(!b.sync_doc(&child, a.history(), "a", "e")?);
        assert_eq!(b.sequence, sequence);
        drop(b);
        let mut b = Store::open(&tmp.0.join("b"))?;
        b.enable_team(&space, None)?;
        assert!(b.sync_doc(&parent, &history, "a", "e")?);
        assert!(b.board.item(&key)?.done);
        assert!(b.changes_for(a.history())?.is_empty());
        Ok(())
    }
    #[test]
    fn restore_rechecks_both_sides_and_rolls_back_on_cancel() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0.join("资料"))?;
        let col = s.board.settings.columns[0].clone();
        let task = Item::new(&col, "待核对");
        let key = task.id.clone();
        s.execute(Command::Save(Box::new(task), vec![]))?;
        let path = tmp.0.join("快照");
        s.export(&path)?;
        let plan = RestorePlan::preview(&s, &path, "replace")?;
        let apply = plan.command(&s, &serde_json::json!({}), None, true)?;
        s.execute(Command::Toggle(key.clone()))?;
        assert!(s.execute(apply).is_err());
        let plan = RestorePlan::preview(&s, &path, "replace")?;
        let apply = plan.command(&s, &serde_json::json!({}), None, true)?;
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        assert!(s.commit(apply.clone(), None, Some(&cancelled)).is_err());
        fs::write(path.join("snapshot.json"), b"wrong")?;
        assert!(s.execute(apply).is_err());
        assert!(s.board.item(&key)?.done);
        Ok(())
    }
    #[test]
    fn done_state_across_columns() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        let cols = s.board.settings.columns.clone();
        let mut t = Item::new(&cols[0], "已处理");
        t.done = true;
        let key = t.id.clone();
        s.execute(Command::Save(Box::new(t), vec![]))?;
        for (i, done) in [(1, true), (2, true), (0, false)] {
            s.execute(Command::Move(key.clone(), cols[i].id.clone(), None))?;
            assert_eq!(s.board.item(&key)?.done, done);
        }
        Ok(())
    }
    #[test]
    fn lane_reorder_preserves_completion_and_rejects_foreign_anchors() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        let cols = s.board.settings.columns.clone();
        let a = Item::new(&cols[0], "计划");
        let mut b = Item::new(&cols[0], "录制");
        b.done = true;
        let c = Item::new(&cols[1], "剪辑");
        let (first, other, foreign) = (a.id.clone(), b.id.clone(), c.id.clone());
        s.execute(Command::Import(vec![a, b, c]))?;
        let reorder = |before: Id| Command::Move(other.clone(), cols[0].id.clone(), Some(before));
        s.execute(reorder(first.clone()))?;
        assert_eq!(s.board.tasks[0].id, other);
        for invalid in [foreign, id()] {
            assert!(s.execute(reorder(invalid)).is_err());
            assert_eq!(s.board.tasks[0].id, other);
        }
        s.execute(reorder(String::new()))?;
        drop(s);
        let s = Store::open(&tmp.0)?;
        let order: Vec<_> = s
            .board
            .tasks
            .iter()
            .filter(|t| t.col == cols[0].id)
            .map(|t| &t.id)
            .collect();
        assert_eq!(order, [&first, &other]);
        assert!(s.board.item(&other)?.done);
        Ok(())
    }
    #[test]
    fn due_dates_accept_calendar_dates_or_empty() {
        let mut task = Item::new(&Column::new("待处理", 0, false), "日期检查");
        for date in ["", "2028-02-29", "2026-12-31"] {
            task.due = date.into();
            assert!(task.validate().is_ok());
        }
        for date in ["2026-02-30", "2026-2-3", "2026/01/01"] {
            task.due = date.into();
            assert!(task.validate().is_err());
        }
    }

    #[test]
    fn roundtrip_and_rollback() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        assert!(Store::open(&tmp.0).is_err());
        let c = s.board.settings.columns[0].clone();
        let end = s.board.settings.columns[2].clone();
        let a = Item::new(&c, "计划 10");
        let b = Item::new(&c, "计划 2");
        let k = b.id.clone();
        s.execute(Command::Import(vec![a.clone(), b.clone(), a]))?;
        assert_eq!(s.board.tasks.len(), 2);
        s.execute(Command::Sort(c.id.clone(), false))?;
        assert_eq!(s.board.tasks[0].id, k);
        s.execute(Command::Move(k.clone(), end.id.clone(), None))?;
        assert!(s.board.item(&k)?.done);
        let old = s.board.item(&k)?.clone();
        s.execute(Command::Toggle(k.clone()))?;
        assert!(s.execute(Command::Save(Box::new(old), vec![])).is_err());
        s.execute(Command::Move(k.clone(), end.id.clone(), None))?;
        assert!(!s.board.item(&k)?.done);
        s.execute(Command::Trash(k.clone()))?;
        assert!(s.execute(Command::Restore(k.clone(), id())).is_err());
        drop(s);
        let mut s = Store::open(&tmp.0)?;
        assert!(s.board.item(&k)?.deleted);
        s.execute(Command::Restore(k.clone(), c.id))?;
        assert!(s.execute(Command::Purge(k.clone())).is_err());
        s.execute(Command::Copy(k))?;
        assert_eq!(s.board.tasks.len(), 3);
        Ok(())
    }
    #[test]
    fn failure_preserves_shared_files_and_removes_new_bytes() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        let c = s.board.settings.columns[0].clone();
        let a = tmp.0.join("中文图片.png");
        let b = tmp.0.join("另一个文件");
        let lost = tmp.0.join("已移走");
        fs::write(&a, b"shared")?;
        fs::write(&b, b"new")?;
        s.execute(Command::Save(
            Box::new(Item::new(&c, "原任务")),
            vec![a.clone()],
        ))?;
        assert!(
            s.execute(Command::Save(
                Box::new(Item::new(&c, "失败")),
                vec![a, b, lost]
            ))
            .is_err()
        );
        assert_eq!(s.board.tasks.len(), 1);
        let dir = tmp.0.join("attachments");
        assert_eq!(fs::read_dir(&dir)?.count(), 1);
        assert_eq!(
            fs::read(dir.join(&s.board.tasks[0].files[0].sha))?,
            b"shared"
        );
        Ok(())
    }
    #[test]
    fn column_migration_and_history() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        let from = s.board.settings.columns[0].clone();
        let to = s.board.settings.columns[2].clone();
        let mut t = Item::new(&from, "确认时间");
        t.due = "2026-02-29".into();
        assert!(
            s.execute(Command::Save(Box::new(t.clone()), vec![]))
                .is_err()
        );
        t.due = "2028-02-29".into();
        t.checks.push(("已通知".into(), true));
        t.comments.push(("我".into(), now(), "已核对".into()));
        let key = t.id.clone();
        s.execute(Command::Save(Box::new(t), vec![]))?;
        s.execute(Command::Copy(key.clone()))?;
        assert_eq!(s.board.completion(), (0, 2));
        let copy = s.board.tasks.iter().find(|x| x.id != key).unwrap();
        assert!(copy.comments.is_empty() && !copy.checks[0].1);
        s.execute(Command::RemoveColumn(from.id, Some(to.id.clone())))?;
        assert_eq!(s.board.completion(), (2, 2));
        s.execute(Command::RecycleDone(to.id.clone()))?;
        assert_eq!(s.board.completion(), (0, 0));
        s.execute(Command::Restore(key.clone(), to.id))?;
        drop(s);
        let s = Store::open(&tmp.0)?;
        assert_eq!(s.board.completion(), (1, 1));
        assert_eq!(s.board.item(&key)?.comments[0].2, "已核对");
        assert_eq!(s.board.log.len(), 5);
        Ok(())
    }
    #[test]
    fn refuse_other_products() -> Result<()> {
        let tmp = Temp::new();
        fs::create_dir(&tmp.0)?;
        fs::write(tmp.0.join("existing.txt"), "keep")?;
        assert!(Store::open(&tmp.0).is_err());
        assert_eq!(fs::read_dir(&tmp.0)?.count(), 1);
        assert_eq!(fs::read_to_string(tmp.0.join("existing.txt"))?, "keep");
        Ok(())
    }
    #[test]
    fn ten_thousand_and_invalid_batch() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        let c = s.board.settings.columns[0].clone();
        let rows = (0..10000)
            .map(|i| Item::new(&c, &format!("任务{i}")))
            .collect();
        s.execute(Command::Import(rows))?;
        assert!(
            s.execute(Command::Import(vec![
                Item::new(&c, "追加"),
                Item::new(&c, " ")
            ]))
            .is_err()
        );
        let id = s.board.tasks[9999].id.clone();
        s.execute(Command::Toggle(id.clone()))?;
        drop(s);
        let s = Store::open(&tmp.0)?;
        assert_eq!(s.board.tasks.len(), 10000);
        assert!(s.board.item(&id)?.done);
        Ok(())
    }
    #[test]
    fn files_and_snapshot() -> Result<()> {
        let tmp = Temp::new();
        let mut s = Store::open(&tmp.0)?;
        let c = &s.board.settings.columns[0];
        let t = Item::new(c, "附件");
        let f = tmp.0.join("a.txt");
        assert!(
            s.execute(Command::Save(Box::new(t.clone()), vec![f.clone()]))
                .is_err()
        );
        assert!(s.board.tasks.is_empty());
        fs::write(&f, "真实字节")?;
        s.execute(Command::Save(Box::new(t.clone()), vec![f]))?;
        let bak = Temp::new();
        fs::create_dir(&bak.0)?;
        s.execute(Command::Backup(bak.0.clone()))?;
        let (copy, _) = read_bundle(&fs::read_dir(&bak.0)?.next().unwrap()?.path())?;
        assert_eq!(copy.item(&t.id)?.files[0].size, 12);
        assert_eq!(copy.tasks, s.board.tasks);
        Ok(())
    }
}
