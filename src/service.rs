use crate::{
    imports::{Sheet, color},
    protocol,
    store::*,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use rusqlite::OptionalExtension;
use serde_json::{Value as V, json};
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use uuid::Uuid;
pub fn text(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn num(v: &V, d: usize) -> usize {
    v.as_u64().map_or(d, |n| n as usize)
}
fn page(items: impl Iterator<Item = V>, args: &V, max: usize) -> V {
    let offset = num(&args["offset"], 0);
    let limit = num(&args["limit"], max).min(max);
    let mut rows = items.skip(offset).take(limit + 1).collect::<Vec<_>>();
    let more = rows.len() > limit;
    rows.truncate(limit);
    json!({"items":rows,"nextOffset":more.then_some(offset+limit)})
}
fn column(b: &Board, c: &Column, ids: bool) -> V {
    let mut data = json!({"id":c.id,"name":c.name,"color":format!("#{:06x}",c.color),"defaultCompleted":c.done,"descending":c.desc,"position":b.settings.columns.iter().position(|x|x.id==c.id)});
    if ids {
        data["taskIds"] = json!(
            b.tasks
                .iter()
                .filter(|t| t.col == c.id && !t.deleted)
                .map(|t| &t.id)
                .collect::<Vec<_>>()
        );
    }
    data
}
fn task(b: &Board, t: &Item, detail: bool) -> V {
    let mut data = json!({"id":t.id,"rev":t.rev,"title":t.title,"columnId":t.col,"markerId":b.settings.mark_ids.get(t.mark.wrapping_sub(1)).map_or("",String::as_str),"ownerId":t.owner,"ownerName":b.owner_label(&t.owner),"tags":t.tags,"due":t.due,"completed":t.done,"deleted":t.deleted,"attachmentCount":t.files.len()});
    if detail {
        data["description"] = json!(t.notes);
        data["attachments"] = json!(t.files);
    }
    data
}
pub fn image_preview(path: &Path) -> Result<Vec<u8>> {
    ensure!(path.metadata()?.len() <= 64 * 1024 * 1024, "图片文件过大");
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(12000);
    reader.limits(limits);
    let img = reader.decode()?.thumbnail(512, 512);
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}
pub fn rules(b: &Board) -> V {
    let mut current = b.settings.cleanup.clone();
    for key in ["trash", "attachments", "logs"] {
        if current[key].is_null() {
            current[key] = json!({"enabled":true,"days":30});
        }
    }
    current
}
pub fn open_path(path: &Path, reveal: bool) -> Result<()> {
    use std::os::windows::process::CommandExt;
    plain(path)?;
    let mut cmd = std::process::Command::new("explorer.exe");
    cmd.creation_flags(0x08000000);
    if reveal {
        cmd.arg("/select,");
    }
    if path.is_file() && !reveal {
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        ensure!(
            matches!(
                ext.as_str(),
                "txt"
                    | "pdf"
                    | "md"
                    | "csv"
                    | "xlsx"
                    | "docx"
                    | "pptx"
                    | "jpg"
                    | "jpeg"
                    | "png"
                    | "gif"
                    | "webp"
                    | "mp4"
                    | "mp3"
                    | "wav"
                    | "bmp"
                    | "log"
                    | "json"
                    | "tsv"
            ),
            "请在文件夹内自行选择打开方式"
        );
    }
    cmd.arg(path).spawn()?;
    Ok(())
}
pub fn prepare(
    s: &Store,
    f: &FileRef,
    version: Option<&str>,
    action: &str,
    target: Option<&Path>,
    open: bool,
) -> Result<PathBuf> {
    let (hash, size) = f.revision(version)?;
    let src = s.board.blobs(&s.root).join(hash);
    plain(&src)?;
    verify(&src, hash, size)?;
    let path = match action {
        "save" => target.context("另存需指定目标路径")?.to_owned(),
        "edit" => {
            ensure!(version.is_none_or(|v| v == f.version), "请先恢复历史版本");
            f.local(&s.root)
        }
        "open" | "reveal" => s.root.join("views").join(hash).join(&f.name),
        _ => bail!("无效文件操作"),
    };
    plain(&path)?;
    if !path.exists() || action == "save" {
        copy_new(&src, &path, hash, size)?;
    } else if action != "edit" {
        verify(&path, hash, size)?;
    }
    if open && action != "save" {
        open_path(&path, action == "reveal")?;
    }
    Ok(path)
}
pub struct Service {
    pub store: Store,
    pub imports: HashMap<Id, Sheet>,
    pub restore: Option<RestorePlan>,
}
impl Service {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            imports: HashMap::new(),
            restore: None,
        }
    }
    pub fn call(&mut self, name: &str, a: &V, cancel: &AtomicBool) -> Result<V> {
        protocol::validate(name, a)?;
        let s = &self.store;
        let b = &s.board;
        let settings = &b.settings;
        if name == "workspaces.list" {
            return Ok(
                json!({"workspaces":[{"workspaceId":settings.space,"type":"personal","name":"个人空间"}]}),
            );
        }
        ensure!(a["workspaceId"] == settings.space, "目标空间不可用");
        let fingerprint = sha256(&serde_json::to_vec(&(name, a))?);
        let req = a["requestId"].as_str();
        if let Some(key) = req {
            let u = Uuid::parse_str(key)?;
            ensure!(u.get_version_num() == 7, "需要 UUIDv7 请求编号");
            let at = u.get_timestamp().context("无效请求编号")?.to_unix().0 as i64;
            ensure!(
                (seconds() - 30 * 86400..=seconds() + 60).contains(&at),
                "请求编号已过期或来自未来"
            );
            if let Some((before, result)) = s
                .conn
                .query_row(
                    "SELECT fingerprint,result FROM requests WHERE id=?1",
                    [key],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?
            {
                ensure!(before == fingerprint, "请求编号已用于不同参数");
                return Ok(serde_json::from_str(&result)?);
            }
        }
        let key = text(&a["id"]);
        let col = text(&a["columnId"]);
        let query = text(&a["query"]).to_lowercase();
        let off = num(&a["offset"], 0);
        let deleted = a["deleted"] == true;
        let sid = text(&a["importId"]);
        let path = Path::new(text(&a["target"]));
        let source = Path::new(text(&a["source"]));
        let get_plan = || {
            self.restore
                .as_ref()
                .filter(|p| p.id == a["restoreId"])
                .context("恢复预览已失效")
        };
        self.imports
            .retain(|_, d| d.created.elapsed().as_secs() < 1800);
        if let Some(expected) = a["expected"].as_object()
            && !expected.is_empty()
        {
            let info = if name.starts_with("columns.") {
                column(b, b.column(key)?, true)
            } else if name.starts_with("attachments.") && name != "attachments.add" {
                serde_json::to_value(b.file(key)?.1)?
            } else if name == "markers.save" {
                json!({"markers":b.markers()})
            } else {
                task(b, b.item(key)?, true)
            };
            for (k, v) in expected {
                ensure!(info.get(k) == Some(v), "预期字段已变化或无效 {k}");
            }
        }
        let mut result = json!({"ok":true,"requestId":req,"id":key});
        let cmd=match name{
            "operations.new_request"=>return Ok(json!({"requestId":id()})),
            "workspace.overview"=>return Ok(json!({"workspaceId":settings.space,"members":b.owners().into_iter().map(|(id,name)|json!({"id":id,"name":name})).collect::<Vec<_>>(),"columns":settings.columns.iter().map(|c|column(b,c,false)).collect::<Vec<_>>(),"markers":b.markers().into_iter().map(|(id,name,c)|json!({"id":id,"name":name,"color":format!("#{c:06x}")})).collect::<Vec<_>>(),"completed":b.completion().0,"count":b.completion().1})),
            "tasks.list"=>return Ok(page(b.tasks.iter().filter(|t|t.deleted==deleted&&(col.is_empty()||t.col==col)&&t.matches(&query,false)).map(|t|task(b,t,false)),a,200)),
            "tasks.get"=>return Ok(task(b,b.item(key)?,true)),
            "tasks.items"=>{let t=b.item(key)?;return Ok(if a["kind"]=="checks"{page(t.check_ids.iter().zip(&t.checks).map(|(id,(text,checked))|json!({"id":id,"text":text,"checked":checked})),a,100)}else{page(t.comment_ids.iter().zip(&t.comments).map(|(id,(author,at,text))|json!({"id":id,"author":author,"at":at,"text":text})),a,100)});}
            "columns.get"=>return Ok(column(b,b.column(key)?,true)),
            "columns.save"=>{let mut c=if key.is_empty(){Column::new("",0,false)}else{b.column(key)?.clone()};c.name=text(&a["name"]).into();c.color=color(&a["color"])?;c.done=a["defaultCompleted"]==true;result["id"]=json!(c.id);Command::ColumnAt(c,num(&a["position"],0))}
            "columns.delete"=>{let dest=a["targetId"].as_str();ensure!(dest.is_some()!=(a["deleteTasks"]==true),"请明确迁移或随列回收");Command::RemoveColumn(key.into(),dest.map(Into::into))}
            "columns.sort"=>Command::Sort(key.into(),!b.column(key)?.desc),
            "columns.complete"=>Command::Complete(key.into(),a["completed"]==true),
            "columns.trash_completed"=>Command::RecycleDone(key.into()),
            "markers.save"=>Command::Markers(a["markers"].as_array().unwrap().iter().map(|m|{let k=text(&m["id"]);ensure!(k.is_empty()||settings.mark_ids.iter().any(|x|x==k),"标识已删除");Ok((if k.is_empty(){id()}else{k.into()},text(&m["name"]).into(),color(&m["color"])?))}).collect::<Result<Vec<_>>>()?),
            "tasks.move"=>Command::Move(key.into(),col.into(),if a["isManual"]==true{Some(text(&a["beforeId"]).into())}else{a["beforeId"].as_str().map(Into::into)}),
            "tasks.trash"=>Command::Trash(key.into()),
            "tasks.restore"=>Command::Restore(key.into(),col.into()),
            "tasks.copy"=>{let mut t=b.item(key)?.clone();ensure!(!t.deleted,"任务已回收");t.rev=0;t.id=id();t.title.push_str("（副本）");t.files.clear();t.trashed.clear();t.source_id.clear();t.comments.clear();t.comment_ids.clear();t.check_ids.clear();for check in &mut t.checks{check.1=false;}result["id"]=json!(t.id);Command::Save(Box::new(t),vec![])}
            "tasks.purge"=>Command::Purge(key.into()),
            "tasks.create"|"tasks.update"|"checks.add"|"checks.set_checked"|"checks.delete"|"comments.add"|"comments.delete"|"attachments.add"=>{
                let mark=|k:&str|->Result<usize>{if k.is_empty(){return Ok(0)}Ok(settings.mark_ids.iter().position(|v|v==k).context("无效标识")?+1)};
                let mut t=if name=="tasks.create"{Item::new(b.column(col)?,text(&a["title"]))}else{b.item(key)?.clone()};
                let mut files=vec![];result["id"]=json!(t.id);
                match name{
                    "tasks.create"=>{t.notes=text(&a["description"]).into();t.mark=mark(text(&a["markerId"]))?;}
                    "tasks.update"=>{let field=text(&a["field"]);let val=&a["value"];ensure!((field=="completed")==val.is_boolean(),"字段值类型不匹配");let value=text(val);
                        match field{"title"=>t.title=value.into(),"description"=>t.notes=value.into(),"tags"=>t.tags=value.split([',','，']).map(|v|v.trim().into()).collect(),"due"=>t.due=value.into(),"completed"=>t.done=val==true,"markerId"=>t.mark=mark(value)?,"ownerId"=>t.owner=value.into(),_=>bail!("未知字段")}}
                    "comments.add"|"checks.add"=>{let value=text(&a["text"]).trim();let k=id();result["itemId"]=json!(k);
                        if name=="checks.add"{t.checks.push((value.into(),false));t.check_ids.push(k);}else{t.comments.push((settings.name.clone(),now(),value.into()));t.comment_ids.push(k);}}
                    "checks.delete"|"checks.set_checked"=>{let i=t.check_ids.iter().position(|k|*k==a["itemId"]).context("清单项已删除")?;
                        if name=="checks.delete"{t.checks.remove(i);t.check_ids.remove(i);}else{t.checks[i].1=a["checked"]==true;}}
                    "comments.delete"=>{let i=t.comment_ids.iter().position(|k|*k==a["itemId"]).context("讨论不存在")?;t.comments.remove(i);t.comment_ids.remove(i);}
                    _=>{files=a["paths"].as_array().unwrap().iter().map(|v|PathBuf::from(text(v))).collect();ensure!(!files.is_empty(),"请选择附件");}
                }
                Command::Save(Box::new(t),files)
            }
            "attachments.list"=>return Ok(page(b.tasks.iter().filter(|t|!t.deleted).flat_map(|t|if deleted{&t.trashed}else{&t.files}.iter().map(move |f|(t,f))).filter(|(t,f)|t.matches(&query,false)||f.name.to_lowercase().contains(&query)).map(|(t,f)|json!({"taskId":t.id,"title":t.title,"id":f.id,"name":f.name,"versionId":f.version,"size":f.size})),a,100)),
            "attachments.read"|"attachments.get"|"attachments.preview"|"attachments.prepare"=>{
                let (t,f)=b.file(key)?;let v=a["versionId"].as_str();
                if name=="attachments.get"{return Ok(json!({"taskId":t.id,"attachment":f}));}
                if name=="attachments.prepare"{return Ok(json!({"path":prepare(s,f,v,text(&a["fileAction"]),a["target"].as_str().map(Path::new),true)?}));}
                let (hash,len)=f.revision(v)?;let p=b.blobs(&s.root).join(hash);plain(&p)?;verify(&p,hash,len)?;
                if name=="attachments.preview"{return Ok(json!({"image":B64.encode(image_preview(&p)?),"mimeType":"image/png"}));}
                ensure!(off as u64<=len,"无效偏移");
                let mut file=fs::File::open(&p)?;file.seek(SeekFrom::Start(off as u64))?;let mut buf=vec![];file.take(num(&a["limit"],262144)as u64).read_to_end(&mut buf)?;
                let next=off+buf.len();return Ok(json!({"sha256":hash,"size":len,"data":B64.encode(&buf),"offset":off,"nextOffset":(next<len as usize).then_some(next),"mimeType":"application/octet-stream"}));
            }
            "attachments.remove"=>Command::File(key.into(),FileOp::Remove),
            "attachments.restore"=>Command::File(key.into(),FileOp::Restore),
            "attachments.purge"=>Command::File(key.into(),FileOp::Purge),
            "attachments.publish"=>Command::File(key.into(),FileOp::Publish(b.file(key)?.1.local(&s.root))),
            "attachment_versions.restore"=>Command::File(key.into(),FileOp::Revert(text(&a["versionId"]).into())),
            "activities.list"=>{let mut q=s.conn.prepare("SELECT rowid,ts,msg FROM events WHERE rowid<?1 ORDER BY rowid DESC LIMIT 100")?;let items=q.query_map([a["before"].as_i64().unwrap_or(i64::MAX)],|r|Ok(json!({"sequence":r.get::<_,i64>(0)?,"at":r.get::<_,String>(1)?,"message":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;return Ok(json!({"items":items}));}
            "workspace_settings.get"=>return Ok(json!({"settings":rules(b),"attachments":b.blobs(&s.root),"fingerprint":s.state_hash()?})),
            "workspace_settings.update"=>Command::Rules(a["settings"].clone()),
            "maintenance.cleanup"=>{let kind=text(&a["kind"]);let manual=a["manual"]==true;if manual{ensure!(a["fingerprint"]==s.state_hash()?,"请先重新核对清理范围");}
                Command::Clean(kind.into(),if manual{seconds()}else{seconds()-rules(b)[kind]["days"].as_i64().context("缺少保留期")?*86400})}
            "storage.migrate_attachments"=>Command::Migrate(PathBuf::from(text(&a["parent"]))),
            "logs.read"|"logs.export"=>{let info=json!({"version":env!("CARGO_PKG_VERSION"),"time":now(),"tasks":b.tasks.len(),"columns":settings.columns.len(),"blobs":b.refs().len(),"database":s.conn.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0))?});
                if name=="logs.export"{plain(path)?;serde_json::to_writer_pretty(fs::File::create_new(path)?,&info)?;}return Ok(info)}
            "workspace.backup"=>{s.export(path)?;return Ok(json!({"target":path}));}
            "workspace.read_backup"=>{let p=RestorePlan::preview(s,source,"merge")?;let v=p.page(0);self.restore=Some(p);return Ok(json!({"restore":v}));}
            "workspace.close_restore"=>{get_plan()?;self.restore=None;return Ok(result);}
            "workspace.preview_restore"=>{let p=get_plan()?;let mode=text(&a["mode"]);if a.get("offset").is_some(){ensure!(mode==p.mode&&p.current==s.state_hash()?,"恢复预览已变化");return Ok(p.page(off));}
                let mut updated=RestorePlan::preview(s,&p.source,mode)?;updated.id.clone_from(&p.id);let v=updated.page(0);self.restore=Some(updated);return Ok(v)}
            "workspace.restore_backup"=>{let p=get_plan()?;ensure!(p.snapshot==a["fingerprint"]&&p.mode==a["mode"],"恢复范围与预览不符");p.command(s,&a["choices"],a["conflictDefault"].as_str(),a["confirmReplace"]==true)?}
            "imports.read"=>{ensure!(self.imports.len()<4&&!self.imports.contains_key(sid),"草稿已存在或超出四份");let sheet=Sheet::read(a,b)?;let info=sheet.info();self.imports.insert(sid.into(),sheet);return Ok(info);}
            "imports.assign_files"|"imports.close"|"imports.preview"|"imports.commit"|"imports.export_errors"=>{
                let d=self.imports.get_mut(sid).context("导入草稿已过期")?;
                match name{
                    "imports.assign_files"=>{d.assign(num(&a["row"],0),&a["paths"])?;return Ok(result)}
                    "imports.close"=>{self.imports.remove(sid);return Ok(result)}
                    "imports.export_errors"=>{d.errors_to(path)?;return Ok(result)}
                    _=>{let (preview,cmd)=d.evaluate(b,&a["plan"],off)?;if name=="imports.preview"{return Ok(preview)}result["preview"]=preview;cmd}
                }
            }
            _=>bail!("应用操作须在桌面会话中执行")
        };
        let record = serde_json::to_string(&result)?;
        self.store.commit(
            cmd,
            req.map(|key| (key, fingerprint.as_str(), record.as_str())),
            Some(cancel),
        )?;
        if name == "workspace.restore_backup" {
            self.restore = None;
        }
        if name == "imports.commit" {
            self.imports.remove(sid);
        }
        Ok(result)
    }
}
