use super::*;
use anyhow::bail;
use std::collections::{BTreeMap, HashSet};
use std::os::windows::fs::MetadataExt;
pub fn plain(p: &Path) -> Result<()> {
    ensure!(
        p.is_absolute()
            && !p
                .components()
                .any(|x| matches!(x, std::path::Component::ParentDir)),
        "需要绝对路径，不能包含上级跳转"
    );
    for a in p.ancestors() {
        match fs::symlink_metadata(a) {
            Ok(m) => ensure!(
                m.file_attributes() & 0x400 == 0,
                "路径包含目录链接或重解析点"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
pub fn sha256(b: &[u8]) -> String {
    digest(Sha256::new_with_prefix(b))
}
pub fn check_storage(dir: &Path, space: &str) -> Result<()> {
    let key = dir.join(".tongye-storage");
    plain(&key)?;
    ensure!(fs::read_to_string(key)? == space, "外置附件目录归属不符");
    Ok(())
}
pub fn check_item(t: &Item) -> Result<()> {
    ensure!(
        Uuid::parse_str(&t.id).is_ok() && Uuid::parse_str(&t.col).is_ok(),
        "无效的任务编号"
    );
    for f in t.files.iter().chain(&t.trashed) {
        ensure!(
            !f.name.is_empty()
                && !f.name.contains(['/', '\\', ':', '\0'])
                && f.name != "."
                && f.name != ".."
                && Uuid::parse_str(&f.id).is_ok()
                && Uuid::parse_str(&f.version).is_ok()
                && valid_digest(&f.sha)
                && f.history
                    .iter()
                    .all(|v| valid_digest(&v.sha) && Uuid::parse_str(&v.id).is_ok()),
            "无效的附件记录"
        );
    }
    Ok(())
}
#[derive(Clone)]
pub enum FileOp {
    Remove,
    Restore,
    Purge,
    Publish(PathBuf),
    Revert(Id),
}
impl FileRef {
    pub fn revision(&self, key: Option<&str>) -> Result<(&str, u64)> {
        if let Some(k) = key
            && k != self.version
        {
            let v = self
                .history
                .iter()
                .find(|v| v.id == k)
                .context("版本不存在")?;
            return Ok((&v.sha, v.size));
        }
        Ok((&self.sha, self.size))
    }
    pub fn local(&self, root: &Path) -> PathBuf {
        root.join("working").join(&self.id).join(&self.name)
    }
    fn publish(&mut self, sha: String, size: u64) {
        self.history.push(Version {
            id: self.version.clone(),
            sha: self.sha.clone(),
            size: self.size,
            at: seconds(),
        });
        self.sha = sha;
        self.size = size;
        self.version = id();
    }
}
impl Board {
    pub fn file(&self, key: &str) -> Result<(&Item, &FileRef)> {
        self.tasks
            .iter()
            .find_map(|t| {
                t.files
                    .iter()
                    .chain(&t.trashed)
                    .find(|f| f.id == key)
                    .map(|f| (t.as_ref(), f))
            })
            .context("附件不存在")
    }
    pub fn refs(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for f in self
            .tasks
            .iter()
            .flat_map(|t| t.files.iter().chain(&t.trashed))
        {
            out.insert(f.sha.clone(), f.size);
            for v in &f.history {
                out.insert(v.sha.clone(), v.size);
            }
        }
        out
    }
    pub(super) fn obsolete(&self, next: &Board, root: &Path, moving: bool) -> Vec<PathBuf> {
        let refs = next.refs();
        let dir = self.blobs(root);
        let mut old = Vec::new();
        for (hash, size) in self.refs() {
            if !valid_digest(&hash) || (!moving && refs.contains_key(&hash)) {
                continue;
            }
            let p = dir.join(&hash);
            if plain(&p).is_ok() && verify(&p, &hash, size).is_ok() {
                old.push(p);
            }
            if !moving {
                let views = root.join("views").join(&hash);
                if plain(&views).is_ok()
                    && let Ok(files) = fs::read_dir(&views)
                {
                    for f in files.flatten() {
                        let p = f.path();
                        if plain(&p).is_ok() && verify(&p, &hash, size).is_ok() {
                            old.push(p);
                        }
                    }
                }
            }
        }
        if !moving {
            let keep = next
                .tasks
                .iter()
                .flat_map(|t| t.files.iter().chain(&t.trashed))
                .map(|f| &f.id)
                .collect::<HashSet<_>>();
            for f in self
                .tasks
                .iter()
                .flat_map(|t| t.files.iter().chain(&t.trashed))
            {
                let p = f.local(root);
                if !keep.contains(&f.id) && plain(&p).is_ok() && verify(&p, &f.sha, f.size).is_ok()
                {
                    old.push(p);
                }
            }
        }
        old
    }
    pub(super) fn file_op(
        &mut self,
        root: &Path,
        staged: &mut Staged,
        key: &str,
        op: FileOp,
    ) -> Result<String> {
        let dir = self.blobs(root);
        let (task, f) = self.file(key)?;
        ensure!(!task.deleted, "请先恢复任务");
        let name = f.name.clone();
        let i = self.index(&task.id)?;
        let t = Arc::make_mut(&mut self.tasks[i]);
        let active = t.files.iter().position(|f| f.id == key);
        let recycled = t.trashed.iter().position(|f| f.id == key);
        match op {
            FileOp::Remove => {
                let mut f = t.files.remove(active.context("附件已回收")?);
                f.deleted_at = seconds();
                t.trashed.push(f);
            }
            FileOp::Restore | FileOp::Purge => {
                let mut f = t.trashed.remove(recycled.context("仅能处理回收附件")?);
                if matches!(op, FileOp::Restore) {
                    f.deleted_at = 0;
                    t.files.push(f);
                }
            }
            FileOp::Publish(p) => {
                let f = &mut t.files[active.context("附件已回收")?];
                plain(&p)?;
                let v = stage(&dir, &p, staged)?;
                ensure!(v.sha != f.sha, "文件内容没有改变");
                f.publish(v.sha, v.size);
            }
            FileOp::Revert(version) => {
                let f = &mut t.files[active.context("附件已回收")?];
                let (hash, len) = f.revision(Some(&version))?;
                verify(&dir.join(hash), hash, len)?;
                f.publish(hash.to_string(), len);
            }
        }
        t.rev += 1;
        Ok(format!("更新附件「{name}」"))
    }
    pub(super) fn set_markers(&mut self, rows: Vec<(Id, String, u32)>) -> Result<String> {
        let mut keys = HashSet::new();
        let mut names = HashSet::new();
        let s = &mut self.settings;
        ensure!(
            rows.len() <= 1000
                && rows.iter().all(|(k, n, c)| Uuid::parse_str(k).is_ok()
                    && keys.insert(k)
                    && !n.trim().is_empty()
                    && n.chars().count() <= 30
                    && names.insert(n.trim())
                    && *c <= 0xffffff),
            "标识名称、颜色或编号无效"
        );
        for t in &mut self.tasks {
            if let Some(k) = s.mark_ids.get(t.mark.wrapping_sub(1)) {
                let value = rows.iter().position(|v| v.0 == *k).map_or(0, |i| i + 1);
                if t.mark != value {
                    let t = Arc::make_mut(t);
                    t.mark = value;
                    t.rev += 1;
                }
            }
        }
        s.marks.clear();
        s.mark_ids.clear();
        s.colors.clear();
        for (k, n, c) in rows {
            s.mark_ids.push(k);
            s.marks.push(n.trim().into());
            s.colors.push(c);
        }
        Ok("已更新排序标识".into())
    }
    pub(super) fn clean(&mut self, kind: &str, cutoff: i64) -> Result<String> {
        match kind {
            "trash" => {
                self.tasks.retain(|t| !t.deleted || t.deleted_at > cutoff);
                for row in &mut self.tasks {
                    if row.trashed.iter().any(|f| f.deleted_at <= cutoff) {
                        let t = Arc::make_mut(row);
                        t.trashed.retain(|f| f.deleted_at > cutoff);
                        t.rev += 1;
                    }
                }
            }
            "attachments" => {
                for row in &mut self.tasks {
                    if row
                        .files
                        .iter()
                        .chain(&row.trashed)
                        .any(|f| f.history.iter().any(|v| v.at <= cutoff))
                    {
                        let t = Arc::make_mut(row);
                        for f in t.files.iter_mut().chain(&mut t.trashed) {
                            f.history.retain(|v| v.at > cutoff);
                        }
                        t.rev += 1;
                    }
                }
            }
            "logs" => self.log.retain(|(ts, _)| {
                ts.replace(' ', "T")
                    .parse::<jiff::civil::DateTime>()
                    .ok()
                    .and_then(|t| t.to_zoned(jiff::tz::TimeZone::system()).ok())
                    .is_some_and(|t| t.timestamp().as_second() > cutoff)
            }),
            _ => bail!("未知清理种类"),
        }
        Ok("清理完成".into())
    }
    pub(super) fn batch(
        &mut self,
        root: &Path,
        staged: &mut Staged,
        rows: Vec<(Item, Vec<PathBuf>)>,
    ) -> Result<String> {
        ensure!(
            !rows.is_empty() && rows.len() <= 100000,
            "没有可导入行或行数超限"
        );
        let mut seen = self
            .tasks
            .iter()
            .filter(|t| !t.deleted)
            .map(|t| (t.col.clone(), t.title.clone()))
            .collect::<HashSet<_>>();
        let mut ids = self
            .tasks
            .iter()
            .map(|t| t.id.clone())
            .collect::<HashSet<_>>();
        let dir = self.blobs(root);
        let mut n = 0;
        for (mut t, files) in rows {
            t.validate()?;
            self.column(&t.col)?;
            ensure!(
                ids.insert(t.id.clone())
                    && t.files.is_empty()
                    && t.trashed.is_empty()
                    && !t.deleted
                    && t.rev == 0,
                "无效导入记录"
            );
            if !seen.insert((t.col.clone(), t.title.clone())) {
                continue;
            }
            for path in files {
                t.files.push(stage(&dir, &path, staged)?);
            }
            t.rev = 1;
            self.tasks.push(Arc::new(t));
            n += 1;
        }
        Ok(format!("导入 {n} 条任务"))
    }
    pub(super) fn migrate(
        &mut self,
        root: &Path,
        parent: &Path,
        staged: &mut Staged,
    ) -> Result<String> {
        plain(parent)?;
        ensure!(
            parent.is_dir() && !parent.canonicalize()?.starts_with(root.canonicalize()?),
            "请选择资料目录以外的位置"
        );
        let dir = parent.join(format!("同页附件-{}", id()));
        fs::create_dir(&dir)?;
        let key = dir.join(".tongye-storage");
        fs::write(&key, &self.settings.space)?;
        staged.0.push(key);
        copy_blobs(self, &self.blobs(root), &dir, staged)?;
        self.settings.storage = Some(dir);
        Ok("附件目录已迁移".into())
    }
}
pub fn copy_new(source: &Path, dest: &Path, hash: &str, size: u64) -> Result<()> {
    plain(source)?;
    plain(dest)?;
    verify(source, hash, size)?;
    fs::create_dir_all(dest.parent().context("目标位置无效")?)?;
    let mut output = fs::File::create_new(dest)?;
    let result = (|| -> Result<()> {
        std::io::copy(&mut fs::File::open(source)?, &mut output)?;
        output.sync_all()?;
        verify(dest, hash, size)
    })();
    drop(output);
    if result.is_err() {
        let _ = fs::remove_file(dest);
    }
    result
}
pub(super) fn copy_blobs(board: &Board, from: &Path, to: &Path, staged: &mut Staged) -> Result<()> {
    for (hash, size) in board.refs() {
        ensure!(valid_digest(&hash), "无效附件编号");
        let dest = to.join(&hash);
        if dest.exists() {
            verify(&dest, &hash, size)?;
        } else {
            copy_new(&from.join(&hash), &dest, &hash, size)?;
            staged.0.push(dest);
        }
    }
    Ok(())
}
