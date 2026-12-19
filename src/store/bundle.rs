use super::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: String,
    columns: Vec<Column>,
    markers: Vec<(Id, String, u32)>,
    items: Vec<Item>,
}
impl Board {
    pub fn markers(&self) -> Vec<(Id, String, u32)> {
        let s = &self.settings;
        s.mark_ids
            .iter()
            .zip(&s.marks)
            .zip(&s.colors)
            .map(|((k, n), c)| (k.clone(), n.clone(), *c))
            .collect()
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            format: "tongye-rust-backup/1".into(),
            columns: self.settings.columns.clone(),
            markers: self.markers(),
            items: self.tasks.iter().map(|r| r.as_ref().clone()).collect(),
        }
    }
    pub fn fingerprint(&self) -> Result<String> {
        Ok(sha256(&serde_json::to_vec(&self.snapshot())?))
    }
}
impl Store {
    pub(super) fn backup(&self, parent: &Path) -> Result<String> {
        let target = parent.join(format!("同页备份-{}", id()));
        self.export(&target)?;
        Ok("备份已保存".into())
    }
    pub fn export(&self, target: &Path) -> Result<()> {
        plain(target)?;
        ensure!(
            !target.exists()
                && !target
                    .parent()
                    .context("目标无效")?
                    .canonicalize()?
                    .starts_with(self.root.canonicalize()?),
            "目标需在资料目录以外且不存在"
        );
        let temp = target.with_file_name(format!("{}.partial", id()));
        fs::create_dir(&temp)?;
        let files = temp.join("attachments");
        fs::create_dir(&files)?;
        let result = (|| -> Result<()> {
            let mut staged = Staged::default();
            copy_blobs(
                &self.board,
                &self.board.blobs(&self.root),
                &files,
                &mut staged,
            )?;
            let buf = serde_json::to_vec(&self.board.snapshot())?;
            ensure!(buf.len() <= 256 * 1024 * 1024, "备份元数据过大");
            fs::write(temp.join("snapshot.json"), &buf)?;
            fs::write(temp.join("sha256"), sha256(&buf))?;
            read_bundle(&temp)?;
            fs::rename(&temp, target)?;
            staged.0.clear();
            Ok(())
        })();
        if result.is_err() {
            for n in ["snapshot.json", "sha256"] {
                let _ = fs::remove_file(temp.join(n));
            }
            let _ = fs::remove_dir(files);
            let _ = fs::remove_dir(temp);
        }
        result
    }
    pub fn state_hash(&self) -> Result<String> {
        let mut hash = Sha256::new_with_prefix(self.board.fingerprint()?);
        for f in self
            .board
            .tasks
            .iter()
            .flat_map(|t| t.files.iter().chain(&t.trashed))
        {
            let path = f.local(&self.root);
            plain(&path)?;
            if path.is_file() {
                hash.update(f.id.as_bytes());
                let mut file = fs::File::open(path)?;
                let mut buf = vec![0; 65536];
                loop {
                    let n = file.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    hash.update(&buf[..n]);
                }
            }
        }
        Ok(digest(hash))
    }
}
pub fn read_bundle(source: &Path) -> Result<(Board, String)> {
    plain(source)?;
    let root = source.join("attachments");
    let meta = source.join("snapshot.json");
    let key = source.join("sha256");
    for path in [&root, &meta, &key] {
        plain(path)?;
    }
    ensure!(
        fs::read_dir(source)?.count() == 3
            && fs::metadata(&meta)?.len() <= 256 * 1024 * 1024
            && fs::metadata(&key)?.len() == 64,
        "备份结构无效"
    );
    let buf = fs::read(meta)?;
    let fingerprint = sha256(&buf);
    ensure!(fs::read_to_string(key)? == fingerprint, "备份摘要不符");
    let value: Snapshot = serde_json::from_slice(&buf)?;
    ensure!(
        value.format == "tongye-rust-backup/1" && serde_json::to_vec(&value)? == buf,
        "格式不兼容或存在多余内容"
    );
    let mut board = Board::default();
    board.settings.columns = value.columns;
    board.set_markers(value.markers)?;
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for c in &board.settings.columns {
        ensure!(
            Uuid::parse_str(&c.id).is_ok()
                && ids.insert(c.id.clone())
                && c.color <= 0xffffff
                && !c.name.trim().is_empty()
                && names.insert(c.name.clone()),
            "无效或重复状态"
        );
    }
    for mut t in value.items {
        check_item(&t)?;
        t.validate()?;
        ensure!(
            t.rev > 0
                && t.rev < i64::MAX as u64
                && t.mark <= board.settings.marks.len()
                && ids.insert(t.id.clone())
                && (t.deleted || board.column(&t.col).is_ok()),
            "任务标识或所属状态无效"
        );
        for k in t.check_ids.iter().chain(&t.comment_ids) {
            ensure!(
                Uuid::parse_str(k).is_ok() && ids.insert(k.clone()),
                "重复子项"
            );
        }
        for f in t.files.iter().chain(&t.trashed) {
            ensure!(
                ids.insert(f.id.clone()) && ids.insert(f.version.clone()),
                "重复附件"
            );
            for v in &f.history {
                ensure!(ids.insert(v.id.clone()), "重复版本");
            }
        }
        board.tasks.push(Arc::new(t));
    }
    let refs = board.refs();
    ensure!(
        fs::read_dir(&root)?.count() == refs.len(),
        "备份有多余或缺失附件"
    );
    for (k, n) in refs {
        let p = root.join(&k);
        plain(&p)?;
        verify(&p, &k, n)?;
    }
    Ok((board, fingerprint))
}
pub struct RestorePlan {
    pub id: Id,
    pub source: PathBuf,
    pub snapshot: String,
    pub current: String,
    pub mode: String,
    pub incoming: Board,
    pub conflicts: Vec<Value>,
}
impl RestorePlan {
    pub fn preview(store: &Store, source: &Path, mode: &str) -> Result<Self> {
        ensure!(matches!(mode, "merge" | "replace"), "恢复模式无效");
        let (incoming, snapshot) = read_bundle(source)?;
        let mut plan = Self {
            id: id(),
            source: source.into(),
            current: store.state_hash()?,
            snapshot,
            mode: mode.into(),
            incoming,
            conflicts: Vec::new(),
        };
        let (_, conflicts) = plan.combine(store, &json!({}), Some("current"))?;
        plan.conflicts = conflicts;
        Ok(plan)
    }
    pub fn page(&self, offset: usize) -> Value {
        json!({"restoreId":self.id,"mode":self.mode,"fingerprint":self.snapshot,"count":self.incoming.tasks.len(),"total":self.conflicts.len(),"conflicts":self.conflicts.iter().skip(offset).take(50).collect::<Vec<_>>(),"nextOffset":(offset+50<self.conflicts.len()).then_some(offset+50)})
    }
    fn combine(
        &self,
        store: &Store,
        choices: &Value,
        default: Option<&str>,
    ) -> Result<(Board, Vec<Value>)> {
        let mut b = store.board.clone();
        let mut conflicts = Vec::new();
        let replace = self.mode == "replace";
        if replace {
            b.tasks.clear();
            b.settings.columns.clear();
            b.set_markers(vec![])?;
        }
        let mut cols = HashMap::new();
        for c in &self.incoming.settings.columns {
            let hit = b
                .settings
                .columns
                .iter()
                .find(|x| c.id == x.id)
                .or_else(|| b.settings.columns.iter().find(|x| x.name == c.name));
            let key = if let Some(c) = hit {
                c.id.clone()
            } else {
                b.settings.columns.push(c.clone());
                c.id.clone()
            };
            cols.insert(c.id.clone(), key);
        }
        let mut marks = b.markers();
        let mut index = vec![0];
        for m in self.incoming.markers() {
            let i = marks
                .iter()
                .position(|x| x.0 == m.0)
                .or_else(|| marks.iter().position(|x| x.1 == m.1))
                .unwrap_or_else(|| {
                    marks.push(m);
                    marks.len() - 1
                });
            index.push(i + 1);
        }
        b.set_markers(marks)?;
        let tombstones = store
            .conn
            .prepare("SELECT id FROM tombstones")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        let mut names = HashMap::<_, Vec<usize>>::new();
        let mut exact = HashMap::new();
        for (i, t) in b.tasks.iter().enumerate() {
            names
                .entry((t.col.clone(), t.title.clone()))
                .or_default()
                .push(i);
            exact.insert(t.id.clone(), i);
        }
        for row in &self.incoming.tasks {
            let mut t = (**row).clone();
            if let Some(key) = cols.get(&t.col) {
                t.col = key.clone();
            }
            t.mark = index[t.mark];
            if tombstones.contains(&t.id) {
                t.id = id();
            }
            let matches = names.get(&(t.col.clone(), t.title.clone()));
            let pos = exact
                .get(&t.id)
                .copied()
                .or_else(|| matches.filter(|m| m.len() == 1).map(|m| m[0]));
            if let Some(i) = pos {
                let old = &b.tasks[i];
                t.id = old.id.clone();
                t.rev = old.rev;
                if t == **old {
                    continue;
                }
                conflicts.push(json!({"key":row.id,"title":t.title,"currentTitle":old.title}));
                let choice = choices[&row.id]
                    .as_str()
                    .or(default)
                    .context("请明确选择冲突的处理方式")?;
                ensure!(matches!(choice, "current" | "backup"), "无效的冲突选择");
                if choice == "current" {
                    continue;
                }
                t.rev += 1;
                b.tasks[i] = Arc::new(t);
            } else {
                if matches.is_some_and(|m| m.len() > 1) {
                    conflicts.push(json!({"key":row.id,"title":t.title,"ambiguous":true}));
                    if choices[&row.id]
                        .as_str()
                        .or(default)
                        .context("请明确处理同名任务")?
                        == "current"
                    {
                        continue;
                    }
                }
                if let Ok(old) = store.board.item(&t.id) {
                    t.rev = old.rev + 1;
                }
                b.tasks.push(Arc::new(t));
            }
        }
        Ok((b, conflicts))
    }
    pub fn command(
        &self,
        store: &Store,
        choices: &Value,
        default: Option<&str>,
        confirm: bool,
    ) -> Result<Command> {
        ensure!(self.mode != "replace" || confirm, "覆盖恢复必须确认");
        ensure!(
            self.current == store.state_hash()?,
            "当前资料已变化，请重新预览"
        );
        let (b, _) = self.combine(store, choices, default)?;
        Ok(Command::RestoreBundle(
            Box::new(b),
            self.source.clone(),
            self.snapshot.clone(),
            self.current.clone(),
        ))
    }
}
