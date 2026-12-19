use super::*;
use automerge::{AutoCommit, ChangeHash, ROOT, ReadDoc, transaction::Transactable};
use rusqlite::OptionalExtension;
use serde_json::{Value as V, json};
use std::collections::{BTreeMap, HashSet};
type Fields = BTreeMap<String, String>;
fn flatten(b: &Board) -> Result<Fields> {
    let mut out = Fields::new();
    out.insert("space".into(), b.settings.space.clone());
    for (i, c) in b.settings.columns.iter().enumerate() {
        out.insert(format!("col/{}", c.id), json!([i, c]).to_string());
    }
    for (i, m) in b.markers().iter().enumerate() {
        out.insert(format!("mark/{}", m.0), json!([i, m]).to_string());
    }
    for (pos, t) in b.tasks.iter().enumerate() {
        let mut v = serde_json::to_value(t.as_ref())?;
        let obj = v.as_object_mut().unwrap();
        for k in [
            "rev",
            "mark",
            "checks",
            "check_ids",
            "comments",
            "comment_ids",
            "files",
            "trashed",
        ] {
            obj.remove(k);
        }
        obj.insert("position".into(), json!(pos));
        obj.insert(
            "marker".into(),
            json!(b.settings.mark_ids.get(t.mark.wrapping_sub(1))),
        );
        for (i, (k, val)) in t.check_ids.iter().zip(&t.checks).enumerate() {
            obj.insert(format!("check-{k}"), json!([i, val]));
        }
        for (i, (k, val)) in t.comment_ids.iter().zip(&t.comments).enumerate() {
            obj.insert(format!("comment-{k}"), json!([i, val]));
        }
        for f in t.files.iter().chain(&t.trashed) {
            obj.insert(format!("file-{}", f.id), json!(f));
        }
        for (k, v) in obj {
            out.insert(format!("task/{}/{k}", t.id), v.to_string());
        }
    }
    Ok(out)
}
fn delta(old: Fields, new: Fields, doc: &mut AutoCommit) -> Result<()> {
    for (k, val) in &new {
        if old.get(k) != Some(val) {
            doc.put(ROOT, k.as_str(), val.clone())?;
        }
    }
    for k in old.keys().filter(|k| !new.contains_key(*k)) {
        if let Some(key) = k.strip_prefix("task/").and_then(|v| v.strip_suffix("/id")) {
            doc.put(ROOT, format!("purge/{key}"), "1")?;
        }
        if let Some((task, file)) = k
            .strip_prefix("task/")
            .and_then(|tail| tail.split_once("/file-"))
        {
            doc.put(ROOT, format!("deleted-file/{task}/{file}"), "1")?;
        }
        doc.delete(ROOT, k.as_str())?;
    }
    Ok(())
}
fn project(old: &Board, doc: &AutoCommit) -> Result<Board> {
    let mut out = old.clone();
    out.tasks.clear();
    out.settings.columns.clear();
    let mut columns = vec![];
    let mut marks = vec![];
    let mut tasks = BTreeMap::new();
    let mut purged = HashSet::new();
    for key in doc.keys(ROOT) {
        let v = doc.get(ROOT, key.as_str())?.context("无效变更")?.0;
        let s = v.to_str().context("无效团队字段")?;
        if key == "space" {
            ensure!(s == old.settings.space, "其他团队的文档");
        } else if let Some(id) = key.strip_prefix("purge/") {
            purged.insert(id.to_owned());
        } else if key.starts_with("col/") {
            columns.push(serde_json::from_str::<(usize, Column)>(s)?);
        } else if key.starts_with("mark/") {
            marks.push(serde_json::from_str::<(usize, (Id, String, u32))>(s)?);
        } else if let Some((id, field)) = key.strip_prefix("task/").and_then(|k| k.split_once('/'))
        {
            let v = tasks.entry(id.to_string()).or_insert_with(|| json!({}));
            if let Some(file_id) = field.strip_prefix("file-") {
                if doc
                    .get(ROOT, format!("deleted-file/{id}/{file_id}"))?
                    .is_some()
                {
                    continue;
                }
                let mut selected: FileRef = serde_json::from_str(s)?;
                ensure!(selected.id == file_id, "附件编号不匹配");
                let siblings = doc.get_all(ROOT, key.as_str())?;
                if siblings.len() > 1 {
                    let mut versions = BTreeMap::new();
                    for (raw, _) in siblings {
                        let other: FileRef =
                            serde_json::from_str(raw.to_str().context("无效版本")?)?;
                        selected.deleted_at = selected.deleted_at.max(other.deleted_at);
                        let at = uuid::Uuid::parse_str(&other.version)?
                            .get_timestamp()
                            .map_or(0, |ts| ts.to_unix().0 as i64);
                        for version in other.history.into_iter().chain(std::iter::once(Version {
                            id: other.version,
                            sha: other.sha,
                            size: other.size,
                            at,
                        })) {
                            if version.id != selected.version {
                                versions.insert(version.id.clone(), version);
                            }
                        }
                    }
                    selected.history = versions.into_values().collect();
                    selected.history.sort_by_key(|v| v.at);
                }
                v[field] = serde_json::to_value(selected)?;
            } else if field == "deleted"
                && doc
                    .get_all(ROOT, key.as_str())?
                    .iter()
                    .any(|(v, _)| v.to_str() == Some("true"))
            {
                v[field] = json!(true);
            } else {
                v[field] = serde_json::from_str(s)?;
            }
        }
    }
    columns.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
    out.settings.columns = columns.into_iter().map(|v| v.1).collect();
    marks.sort();
    out.set_markers(marks.into_iter().map(|v| v.1).collect())?;
    let prev = old
        .tasks
        .iter()
        .map(|t| (&t.id, t))
        .collect::<BTreeMap<_, _>>();
    let mut sorted = vec![];
    for (id, mut v) in tasks {
        if purged.contains(&id) {
            continue;
        }
        let pos = v["position"].as_u64().unwrap_or_default();
        let mut checks = vec![];
        let mut comments = vec![];
        let mut files = vec![];
        let mut trashed = vec![];
        for (k, val) in v.as_object().unwrap() {
            if let Some(item) = k.strip_prefix("check-") {
                checks.push((val[0].as_u64(), item.to_string(), val[1].clone()));
            }
            if let Some(item) = k.strip_prefix("comment-") {
                comments.push((val[0].as_u64(), item.to_string(), val[1].clone()));
            }
            if k.starts_with("file-") {
                if val["deleted_at"] == 0 {
                    files.push(val.clone())
                } else {
                    trashed.push(val.clone())
                }
            }
        }
        checks.sort_by_key(|v| v.0);
        comments.sort_by_key(|v| v.0);
        for (key, ids, rows) in [
            ("checks", "check_ids", checks),
            ("comments", "comment_ids", comments),
        ] {
            v[key] = V::Array(rows.iter().map(|r| r.2.clone()).collect());
            v[ids] = V::Array(rows.into_iter().map(|r| V::String(r.1)).collect());
        }
        v["files"] = V::Array(files);
        v["trashed"] = V::Array(trashed);
        v["rev"] = json!(1);
        v["mark"] = json!(
            out.settings
                .mark_ids
                .iter()
                .position(|m| *m == v["marker"])
                .map_or(0, |i| i + 1)
        );
        let mut t: Item = serde_json::from_value(v)?;
        check_item(&t)?;
        ensure!(t.id == id, "索引不符");
        t.validate()?;
        if out.column(&t.col).is_err() {
            t.deleted = true;
        }
        if let Some(previous) = prev.get(&id) {
            t.rev = previous.rev;
            if t != ***previous {
                t.rev += 1;
            }
        }
        sorted.push((pos, id, Arc::new(t)));
    }
    sorted.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    out.tasks = sorted.into_iter().map(|v| v.2).collect();
    Ok(out)
}
pub(super) struct Replica {
    pub(super) data: Vec<u8>,
    history: Vec<String>,
}
impl Replica {
    fn save(mut doc: AutoCommit) -> Self {
        let data = doc.save();
        Self::snapshot(data, &mut doc)
    }
    // Include recent ancestors so two offline branches can still agree on a base.
    fn snapshot(data: Vec<u8>, doc: &mut AutoCommit) -> Self {
        let mut hashes = doc.get_heads();
        let mut index = 0;
        while index < hashes.len() && hashes.len() < 16 {
            if let Some(change) = doc.get_change_by_hash(&hashes[index]) {
                for dep in change.deps() {
                    if !hashes.contains(dep) {
                        hashes.push(*dep);
                    }
                }
            }
            index += 1;
        }
        Self {
            data,
            history: hashes.iter().map(ToString::to_string).collect(),
        }
    }
}
fn parse_history(history: &[String]) -> Result<Vec<ChangeHash>> {
    ensure!(history.len() <= 4096, "同步历史过长");
    Ok(history
        .iter()
        .map(|s| s.parse())
        .collect::<std::result::Result<_, _>>()?)
}
impl Store {
    pub(crate) fn history(&self) -> &[String] {
        self.replica.as_ref().map_or(&[], |r| r.history.as_slice())
    }
    pub(crate) fn changes_for(&self, history: &[String]) -> Result<Vec<u8>> {
        let replica = self.replica.as_ref().context("未加入团队")?;
        if history == replica.history {
            return Ok(Vec::new());
        }
        if history.is_empty() {
            return Ok(replica.data.clone());
        }
        let mut doc = AutoCommit::load(&replica.data)?;
        let mut known = parse_history(history)?;
        known.retain(|hash| ReadDoc::get_change_by_hash(&doc, hash).is_some());
        if !known.is_empty() {
            let bytes = doc.save_after(&known);
            if bytes.len() < replica.data.len() {
                return Ok(bytes);
            }
        }
        Ok(replica.data.clone())
    }
    fn apply_replica(&mut self, doc: AutoCommit, board: Board, message: &str) -> Result<()> {
        self.incoming = Some(Replica::save(doc));
        let result = self.execute(Command::Replace(Box::new(board), message.into()));
        self.incoming = None;
        result.map(|_| ())
    }
    pub fn enable_team(&mut self, space: &str, initial: Option<&[u8]>) -> Result<()> {
        ensure!(Uuid::parse_str(space).is_ok(), "团队编号无效");
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS pending_changes(
            digest TEXT NOT NULL, peer TEXT NOT NULL, epoch TEXT NOT NULL,
            history TEXT NOT NULL, body BLOB NOT NULL, PRIMARY KEY(peer,digest)
        )",
        )?;
        let existing = self
            .conn
            .query_row("SELECT value FROM meta WHERE key='document'", [], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()?;
        if let Some(data) = existing {
            ensure!(self.board.settings.space == space, "团队空间不匹配");
            let mut doc = AutoCommit::load(&data)?;
            self.replica = Some(Replica::snapshot(data, &mut doc));
            return Ok(());
        }
        let mut new_board = self.board.clone();
        new_board.settings.space = space.into();
        let doc = if let Some(bytes) = initial {
            ensure!(bytes.len() <= 64 * 1024 * 1024, "初始文档过大");
            let doc = AutoCommit::load(bytes)?;
            new_board = project(&new_board, &doc)?;
            doc
        } else {
            let mut doc = AutoCommit::new();
            delta(Fields::new(), flatten(&new_board)?, &mut doc)?;
            doc
        };
        self.apply_replica(doc, new_board, "团队已就绪")
    }
    pub(crate) fn sync_doc(
        &mut self,
        payload: &[u8],
        history: &[String],
        peer: &str,
        epoch: &str,
    ) -> Result<bool> {
        ensure!(
            !history.is_empty() && payload.len() <= 64 * 1024 * 1024,
            "同步文档无效或过大"
        );
        let expected = parse_history(history)?;
        let mut doc = AutoCommit::load(&self.replica.as_ref().context("未加入团队")?.data)?;
        let before = doc.get_heads();
        doc.load_incremental(payload)?;
        // Only replay packets from the currently authenticated device and key epoch.
        self.conn
            .execute("DELETE FROM pending_changes WHERE epoch<>?1", [epoch])?;
        if !doc.get_missing_deps(&[]).is_empty() {
            let history = serde_json::to_string(history)?;
            let (bytes,count):(usize,usize)=self.conn.query_row(
                "SELECT COALESCE(SUM(length(body)+length(history)),0),COUNT(*) FROM pending_changes",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
            ensure!(
                count < 512 && bytes + payload.len() + history.len() <= 64 * 1024 * 1024,
                "待同步变更已满，需要补齐依赖"
            );
            self.conn.execute(
                "INSERT OR IGNORE INTO pending_changes VALUES(?1,?2,?3,?4,?5)",
                params![sha256(payload), peer, epoch, history, payload],
            )?;
            return Ok(false);
        }
        ensure!(
            doc.get_missing_deps(&expected).is_empty(),
            "同步变更不完整，等待重传"
        );
        let replay = {
            let mut stmt = self
                .conn
                .prepare("SELECT history,body FROM pending_changes WHERE peer=?1 AND epoch=?2")?;
            let mut rows = stmt.query(params![peer, epoch])?;
            let mut pending = None;
            let mut heads = Vec::new();
            while let Some(row) = rows.next()? {
                let prior: Vec<String> = serde_json::from_str(&row.get::<_, String>(0)?)?;
                heads.extend(parse_history(&prior)?);
                let combined = pending.get_or_insert_with(|| doc.clone());
                combined.load_incremental(&row.get::<_, Vec<u8>>(1)?)?;
            }
            if let Some(combined) = pending
                && combined.get_missing_deps(&heads).is_empty()
            {
                doc = combined;
                true
            } else {
                false
            }
        };
        let changed = before != doc.get_heads();
        if changed {
            let next = project(&self.board, &doc)?;
            self.apply_replica(doc, next, "同步团队资料")?;
        }
        // A crash before cleanup only causes an idempotent replay.
        if replay {
            self.conn.execute(
                "DELETE FROM pending_changes WHERE peer=?1 AND epoch=?2",
                params![peer, epoch],
            )?;
        }
        Ok(changed)
    }
    pub(super) fn change_doc(&mut self, next: &Board) -> Result<Option<Replica>> {
        if self.incoming.is_some() {
            return Ok(self.incoming.take());
        }
        let Some(old) = self.replica.as_ref() else {
            return Ok(None);
        };
        let mut doc = AutoCommit::load(&old.data)?;
        delta(flatten(&self.board)?, flatten(next)?, &mut doc)?;
        Ok(Some(Replica::save(doc)))
    }
}
