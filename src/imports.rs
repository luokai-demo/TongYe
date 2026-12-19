use crate::store::*;
use anyhow::{Context, Result, ensure};
use calamine::{DataType, Reader, Xlsx};
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
pub struct Sheet {
    pub created: Instant,
    pub id: Id,
    rows: Vec<Vec<String>>,
    pub files: HashMap<usize, Vec<PathBuf>>,
    dir: PathBuf,
    pub options: V,
    pub plan: V,
    pub col: Id,
    pub names: Vec<String>,
    pub errors: Vec<(usize, String)>,
}
fn text(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn index(v: &V) -> usize {
    v.as_u64().map_or(usize::MAX, |n| n as usize)
}
fn paths(v: &V) -> Vec<PathBuf> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .map(PathBuf::from)
        .collect()
}
fn read_table(p: &Path, a: &V) -> Result<(Vec<Vec<String>>, Vec<String>)> {
    plain(p)?;
    ensure!(p.metadata()?.len() <= 64 * 1024 * 1024, "表格文件超出限制");
    let ext = p
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let mut rows = Vec::new();
    let mut names = vec![];
    let mut total = 0;
    let mut push = |r: Vec<String>| -> Result<()> {
        total += r.len();
        ensure!(
            rows.len() < 100000 && r.len() <= 100 && total <= 1000000,
            "表格行列或单元格超限"
        );
        rows.push(r);
        Ok(())
    };
    if ext == "xlsx" {
        let mut archive = zip::ZipArchive::new(fs::File::open(p)?)?;
        ensure!(archive.len() <= 10000, "工作簿文件过多");
        let mut size = 0u64;
        for i in 0..archive.len() {
            size = size.saturating_add(archive.by_index_raw(i)?.size());
            ensure!(size <= 128 * 1024 * 1024, "工作簿解压后过大");
        }
        let mut book: Xlsx<_> = calamine::open_workbook(p)?;
        names = book.sheet_names().to_vec();
        let sheet = book
            .worksheet_range_at(a["sheet"].as_u64().unwrap_or(0) as usize)
            .context("工作表不存在")??;
        for row in sheet.rows() {
            push(
                row.iter()
                    .map(|v| {
                        v.as_date()
                            .filter(|_| v.is_datetime())
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| v.to_string())
                    })
                    .collect(),
            )?;
        }
    } else {
        let bytes = fs::read(p)?;
        let codec = if let Some(c) = a["encoding"].as_str() {
            encoding_rs::Encoding::for_label(c.as_bytes()).context("编码无效")?
        } else if let Some((c, _)) = encoding_rs::Encoding::for_bom(&bytes) {
            c
        } else if std::str::from_utf8(&bytes).is_ok() {
            encoding_rs::UTF_8
        } else {
            encoding_rs::GB18030
        };
        let (s, _, bad) = codec.decode(&bytes);
        ensure!(!bad, "解码失败，请指定正确编码");
        let sep = match text(&a["delimiter"]) {
            "\\t" | "\t" => b'\t',
            "" if ext == "tsv" => b'\t',
            "" => b',',
            v => {
                ensure!(v.len() == 1, "分隔符无效");
                v.as_bytes()[0]
            }
        };
        let mut r = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .delimiter(sep)
            .from_reader(s.as_bytes());
        for rec in r.records() {
            push(rec?.iter().map(|s| s.trim().into()).collect())?;
        }
    }
    Ok((rows, names))
}
impl Sheet {
    pub fn read(a: &V, b: &Board) -> Result<Self> {
        let mut files = HashMap::new();
        let mut list = paths(&a["paths"]);
        if let Some(p) = a["path"].as_str() {
            list.push(p.into());
        }
        ensure!(!list.is_empty(), "请选择导入来源");
        let dir = list[0].parent().context("无效来源")?.to_owned();
        let ext = list[0]
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let (rows, names) = if list.len() == 1 && matches!(ext.as_str(), "xlsx" | "csv" | "tsv") {
            read_table(&list[0], a)?
        } else {
            let mut rows = vec![vec!["标题".into()]];
            for p in list {
                plain(&p)?;
                ensure!(p.is_file(), "请选择文件");
                rows.push(vec![
                    p.file_stem()
                        .context("文件名无效")?
                        .to_string_lossy()
                        .into_owned(),
                ]);
                files.insert(rows.len(), vec![p]);
            }
            (rows, vec![])
        };
        let h = a["header"].as_u64().unwrap_or(1) as usize;
        let header = rows.get(h - 1).context("表头行无效")?;
        let find = |names: &[&str]| {
            header
                .iter()
                .position(|s| names.contains(&s.to_lowercase().as_str()))
                .map(|n| n as i32)
                .unwrap_or(-1)
        };
        let many = |names: &[&str]| {
            header
                .iter()
                .enumerate()
                .filter_map(|(i, s)| names.contains(&s.to_lowercase().as_str()).then_some(i))
                .collect::<Vec<_>>()
        };
        let plan = json!({"header":h,"title":find(&["标题","任务","任务名称","title","名称"]).max(0),"description":many(&["描述","内容","说明","description"]),"state":find(&["状态","state","列"]),"due":find(&["截止日期","due","日期"]),"completed":find(&["完成","已完成","completed"]),"tags":many(&["标签","tags"]),"marker":find(&["排序标识","标识","marker"]),"owner":find(&["负责人","归属","owner"]),"sourceId":find(&["来源编号","sourceid"]),"states":[]});
        let col = if let Some(k) = a["columnId"].as_str() {
            b.column(k)?
        } else {
            b.settings.columns.first().context("请先新建状态")?
        };
        Ok(Self {
            created: Instant::now(),
            id: text(&a["importId"]).into(),
            rows,
            files,
            dir,
            options: a.clone(),
            plan,
            col: col.id.clone(),
            names,
            errors: vec![],
        })
    }
    // Borrow just the header and the requested sample instead of copying cells into JSON.
    pub fn table(&self) -> (&[String], &[Vec<String>]) {
        let h = index(&self.plan["header"]);
        let (head, rows) = self.rows.split_at(h);
        (&head[h - 1], rows)
    }
    pub fn info(&self) -> V {
        let h = index(&self.plan["header"]);
        json!({"importId":self.id,"columns":self.rows.get(h-1),"sheets":self.names,"rows":self.rows.len(),"sample":self.rows.iter().skip(h).take(5).collect::<Vec<_>>(),"plan":self.plan})
    }
    pub fn distinct(&self, key: &str) -> Vec<String> {
        let col = index(&self.plan[key]);
        let mut values = std::collections::BTreeSet::new();
        if col < 100 {
            for row in self.rows.iter().skip(index(&self.plan["header"])) {
                if let Some(value) = row.get(col)
                    && !value.is_empty()
                {
                    values.insert(value.clone());
                    if values.len() == 2000 {
                        break;
                    }
                }
            }
        }
        values.into_iter().collect()
    }
    pub fn assign(&mut self, row: usize, paths: &V) -> Result<()> {
        ensure!(row > 1 && row <= self.rows.len(), "没有该源行");
        let list = self.files.entry(row).or_default();
        if paths.as_array().is_some_and(Vec::is_empty) {
            list.clear();
        }
        for p in paths.as_array().into_iter().flatten() {
            let path = PathBuf::from(text(p));
            plain(&path)?;
            ensure!(path.is_file(), "分配的附件不存在");
            if !list.contains(&path) {
                list.push(path);
            }
        }
        self.created = Instant::now();
        Ok(())
    }
    pub fn evaluate(&mut self, b: &Board, plan: &V, offset: usize) -> Result<(V, Command)> {
        self.created = Instant::now();
        self.errors.clear();
        let h = index(&plan["header"]);
        ensure!(h > 0 && h <= self.rows.len(), "无效表头");
        let excluded = plan["excluded"]
            .as_array()
            .into_iter()
            .flatten()
            .map(index)
            .collect::<HashSet<_>>();
        let mut existing = b
            .tasks
            .iter()
            .filter(|t| !t.deleted)
            .map(|t| (t.col.clone(), t.title.clone()))
            .collect::<HashSet<_>>();
        let mut sources = b
            .tasks
            .iter()
            .filter(|t| !t.deleted && !t.source_id.is_empty())
            .map(|t| t.source_id.as_str())
            .collect::<HashSet<_>>();
        let mut page = Vec::new();
        let mut ready: Vec<(Item, Vec<PathBuf>)> = Vec::new();
        let mut state = String::new();
        let mut cols = b.settings.columns.clone();
        let mut marks = b.markers();
        let fingerprint = b.fingerprint()?;
        let mut commands = vec![Command::CheckSnapshot(fingerprint.clone())];
        for (i, row) in self.rows.iter().enumerate().skip(h) {
            let n = i + 1;
            let get = |k: &str| row.get(index(&plan[k])).map_or("", |s| s.trim());
            let fields = |k: &str| {
                plan[k]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| row.get(index(x)))
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let mapped = |k: &str, x: &str| {
                plan[k]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|m| m["value"] == x)
            };
            if !get("state").is_empty() || plan["fillState"] != true {
                state = get("state").into();
            }
            let title = plan["titles"][n.to_string()]
                .as_str()
                .unwrap_or_else(|| get("title"))
                .trim();
            let old = (cols.len(), marks.len(), commands.len());
            let result = (|| -> Result<(Item, Vec<PathBuf>)> {
                ensure!(!excluded.contains(&n), "已排除");
                if index(&plan["sourceId"]) != usize::MAX {
                    let key = get("sourceId");
                    ensure!(!key.is_empty() && sources.insert(key), "来源编号为空或重复");
                }
                let mapping = mapped("states", &state);
                ensure!(!mapping.is_some_and(|m| m["skip"] == true), "已跳过状态");
                let target = mapping
                    .and_then(|m| m["targetId"].as_str())
                    .unwrap_or(if state.is_empty() { &self.col } else { &state });
                if let Some(m) = mapping
                    && let Some(name) = m["name"].as_str()
                    && !cols.iter().any(|c| c.name == name)
                {
                    let c = Column::new(
                        name,
                        color(&m["color"]).unwrap_or(0x405ded),
                        m["completed"] == true,
                    );
                    cols.push(c.clone());
                    commands.push(Command::Column(c));
                }
                let c = cols
                    .iter()
                    .find(|c| {
                        c.id == target
                            || c.name == target
                            || mapping.is_some_and(|m| m["name"] == c.name)
                    })
                    .context("请映射状态")?;
                let mut t = Item::new(c, title);
                t.source_id = get("sourceId").into();
                let mut notes = fields("description");
                notes.extend(fields("extra"));
                t.notes = notes.join("\n");
                t.tags = fields("tags")
                    .iter()
                    .flat_map(|v| {
                        v.split(|c: char| {
                            plan["tagSeparator"]
                                .as_str()
                                .unwrap_or(",，;；")
                                .contains(c)
                        })
                    })
                    .map(|s| s.trim().into())
                    .collect();
                t.due = get("due").replace('/', "-");
                let owner = get("owner");
                let om = mapped("owners", owner);
                t.owner = om
                    .and_then(|v| v["targetId"].as_str())
                    .unwrap_or(owner)
                    .into();
                if om.is_some_and(|m| m["skip"] == true) {
                    t.owner.clear();
                }
                t.owner = b.resolve_owner(&t.owner)?;
                if !get("completed").is_empty() {
                    t.done = plan["completedValues"]
                        .as_str()
                        .unwrap_or("1,true,是,完成,已完成,yes")
                        .split([',', '，', ';'])
                        .any(|v| v.trim().eq_ignore_ascii_case(get("completed")));
                }
                let marker = get("marker");
                let mm = mapped("markers", marker);
                if !marker.is_empty() && !mm.is_some_and(|m| m["skip"] == true) {
                    if let Some(m) = mm
                        && let Some(name) = m["name"].as_str()
                        && !marks.iter().any(|x| x.1 == name)
                    {
                        marks.push((id(), name.into(), color(&m["color"]).unwrap_or(0x405ded)));
                    }
                    t.mark = 1 + marks
                        .iter()
                        .position(|(k, v, _)| {
                            marker == v
                                || mm.is_some_and(|m| m["targetId"] == *k || m["name"] == *v)
                        })
                        .context("请映射标识")?;
                }
                let mut files = self.files.get(&n).cloned().unwrap_or_default();
                for v in get("files")
                    .split(|c: char| {
                        plan["fileSeparator"]
                            .as_str()
                            .unwrap_or(";；\n")
                            .contains(c)
                    })
                    .filter(|v| !v.trim().is_empty())
                {
                    let p = self.dir.join(v.trim());
                    plain(&p)?;
                    if p.is_file() {
                        if !files.contains(&p) {
                            files.push(p);
                        }
                    } else {
                        ensure!(plan["allowMissing"] == true, "附件缺失");
                    }
                }
                t.validate()?;
                ensure!(
                    existing.insert((t.col.clone(), t.title.clone())),
                    "标题重复"
                );
                Ok((t, files))
            })();
            let err = result.as_ref().err().map(ToString::to_string);
            if i - h >= offset && page.len() < 50 {
                page.push(json!({"row":n,"title":title,"error":err,"files":result.as_ref().ok().map(|r|r.1.len())}));
            }
            if let Some(e) = err {
                cols.truncate(old.0);
                marks.truncate(old.1);
                commands.truncate(old.2);
                self.errors.push((n, e));
            }
            if let Ok((t, files)) = result {
                if plan["combineFiles"] == true && !files.is_empty() && !ready.is_empty() {
                    ready[0].1.extend(files);
                } else {
                    ready.push((t, files));
                }
            }
        }
        let total = self.rows.len() - h;
        let out = json!({"fingerprint":fingerprint,"rows":page,"total":total,"accepted":ready.len(),"errors":self.errors.len(),"nextOffset":(offset+50<total).then_some(offset+50)});
        if marks.len() != b.settings.marks.len() {
            commands.push(Command::Markers(marks));
        }
        commands.push(Command::Batch(ready));
        self.plan = plan.clone();
        Ok((out, Command::Composite(commands)))
    }
    pub fn errors_to(&self, p: &Path) -> Result<()> {
        plain(p)?;
        let mut w = csv::Writer::from_writer(fs::File::create_new(p)?);
        w.write_record(["源行", "原因"])?;
        for (n, e) in &self.errors {
            w.write_record([&n.to_string(), e])?;
        }
        w.flush()?;
        Ok(())
    }
}
pub fn color(v: &V) -> Result<u32> {
    let s = text(v);
    ensure!(s.len() == 7 && s.starts_with('#'), "颜色应为 #RRGGBB");
    Ok(u32::from_str_radix(&s[1..], 16)?)
}
