use super::*;
use anyhow::{Context, Result, ensure};
use std::sync::atomic::Ordering;
use tongye_rust::{
    ipc,
    service::{Service, rules},
    store::seconds,
};
pub enum Notice {
    Team(Option<Arc<Board>>, V),
    Space(bool, PathBuf, Arc<Board>),
    TrayMenu(i32, i32),
    Visibility(bool),
    Tray(i32),
    Desktop(ipc::Call),
    Refresh(Arc<Board>),
    Gestures(Reply),
    Alert(String),
    Draft(String, String),
}
pub enum Request {
    Retry,
    Side(Id, Command),
    Gestures(Id, Vec<Command>),
    Write(Id, Command, Option<async_channel::Sender<Reply>>),
    Switch(bool),
    Team(String, V),
    Api(ipc::Call),
    Draft(Id, String, Option<String>),
    Job(Id, Box<dyn FnOnce(&mut Service) + Send>),
}
pub struct Backend {
    pub send: async_channel::Sender<Request>,
    pub recv: async_channel::Receiver<Reply>,
    pub notify: async_channel::Sender<Notice>,
    pub notices: async_channel::Receiver<Notice>,
}
fn listen(
    root: &std::path::Path,
    tx: async_channel::Sender<Request>,
    notify: async_channel::Sender<Notice>,
) -> Result<()> {
    ipc::listen(root, move |call| {
        let name = call.name.as_str();
        if name.starts_with("app.")
            || name.starts_with("note")
            || name == "updates.install"
            || matches!(
                name,
                "member.set_avatar" | "preferences.set" | "logs.open_directory"
            )
        {
            notify
                .try_send(Notice::Desktop(call))
                .map_err(|_| anyhow::anyhow!("桌面未就绪"))?;
        } else {
            tx.try_send(Request::Api(call))
                .map_err(|_| anyhow::anyhow!("空间忙，请重试"))?;
        }
        Ok(())
    })
}
fn drafts(s: &Store, notify: &async_channel::Sender<Notice>) -> Result<()> {
    for row in s
        .conn()
        .prepare("SELECT id,body FROM drafts")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
    {
        let (k, v) = row?;
        let _ = notify.try_send(Notice::Draft(k, v));
    }
    Ok(())
}
fn maintenance(s: &mut Store) -> Result<()> {
    for key in ["trash", "attachments", "logs"] {
        let rules = rules(&s.board);
        let rule = &rules[key];
        if rule["enabled"] != true {
            continue;
        }
        let cutoff = seconds() - rule["days"].as_i64().context("无效的保留期")? * 86400;
        let needed = match key {
            "logs" => s.conn().query_row(
                "SELECT EXISTS(SELECT 1 FROM events WHERE strftime('%s',ts,'utc')+0<=?1)",
                [cutoff],
                |r| r.get::<_, bool>(0),
            )?,
            "trash" => s.board.tasks.iter().any(|t| {
                t.deleted && t.deleted_at <= cutoff
                    || t.trashed.iter().any(|f| f.deleted_at <= cutoff)
            }),
            _ => s.board.tasks.iter().any(|t| {
                t.files
                    .iter()
                    .chain(&t.trashed)
                    .any(|f| f.history.iter().any(|v| v.at <= cutoff))
            }),
        };
        if needed {
            s.execute(Command::Clean(key.into(), cutoff))?;
        }
    }
    Ok(())
}
fn startup_error(e: &anyhow::Error) -> String {
    use rusqlite::ErrorCode::*;
    match e
        .downcast_ref::<rusqlite::Error>()
        .and_then(|e| e.sqlite_error_code())
    {
        Some(NotADatabase | DatabaseCorrupt) => {
            "无法读取资料库。请先保留原文件，再检查资料目录或从备份恢复。".into()
        }
        Some(DatabaseBusy | DatabaseLocked) => {
            "资料库正在使用中。请关闭占用它的程序后重新加载。".into()
        }
        Some(ReadOnly | CannotOpen | PermissionDenied) => {
            "无法打开资料库。请检查资料目录是否存在，并确认有读写权限。".into()
        }
        Some(DiskFull) => "磁盘空间不足。请释放空间后重新加载。".into(),
        _ => format!("{e:#}"),
    }
}

pub fn worker(root: PathBuf) -> (Backend, std::thread::JoinHandle<()>) {
    let (send, queue) = async_channel::bounded(64);
    let (output, recv) = async_channel::unbounded();
    let (notify, notices) = async_channel::unbounded();
    let tx = send.clone();
    let events = notify.clone();
    let thread = std::thread::spawn(move || {
        let mut store = loop {
            match Store::open(&root) {
                Ok(s) => break s,
                Err(e) => {
                    if output.send_blocking(Err(startup_error(&e))).is_err()
                        || !matches!(queue.recv_blocking(), Ok(Request::Retry))
                    {
                        return;
                    }
                }
            }
        };
        if let Err(e) = maintenance(&mut store).and_then(|_| drafts(&store, &events)) {
            let _ = events.try_send(Notice::Alert(e.to_string()));
        }
        let mut svc = Service::new(store);
        let notify = events.clone();
        let node = tongye_rust::team::Node::load(
            &root,
            Arc::new(move |b, v| {
                let _ = notify.try_send(Notice::Team(b, v));
            }),
        );
        let node = match node {
            Ok(n) => Some(n),
            Err(e) => {
                let _ = events.try_send(Notice::Alert(format!("团队服务未启动 {e:#}")));
                None
            }
        };
        let _network = node.as_ref().map(|n| {
            {
                let mut team = n.lock().unwrap();
                if let Err(e) = team.profile(&svc.store.board.settings.name) {
                    let _ = events.try_send(Notice::Alert(e.to_string()));
                }
                if let Some(s) = &mut team.space
                    && let Err(e) = maintenance(&mut s.store)
                {
                    let _ = events.try_send(Notice::Alert(e.to_string()));
                }
                team.emit(true);
            }
            tongye_rust::team::Network::start(n.clone())
        });
        let _ = output.send_blocking(Ok((Arc::new(svc.store.board.clone()), String::new())));
        if let Err(e) = listen(&root, tx, events.clone()) {
            let _ = events.try_send(Notice::Alert(e.to_string()));
        }
        while let Ok(req) = queue.recv_blocking() {
            let mut guard = node.as_ref().map(|n| n.lock().unwrap());
            let personal = svc.store.board.settings.space.clone();
            let res = (|| -> Result<()> {
                match req {
                    Request::Switch(team) => {
                        let space = if team {
                            let n = guard.as_mut().context("设备未就绪")?;
                            n.allowed()?;
                            let space = n.space.as_mut().context("未加入团队")?;
                            space.store.board.settings.dark = svc.store.board.settings.dark;
                            space
                                .store
                                .board
                                .settings
                                .name
                                .clone_from(&svc.store.board.settings.name);
                            space
                                .store
                                .board
                                .settings
                                .prefs
                                .clone_from(&svc.store.board.settings.prefs);
                            space
                        } else {
                            &mut svc
                        };
                        let _ = events.try_send(Notice::Space(
                            team,
                            space.store.root.clone(),
                            Arc::new(space.store.board.clone()),
                        ));
                        drafts(&space.store, &events)?;
                    }
                    Request::Team(name, a) => {
                        let n = guard.as_mut().context("未能打开设备身份")?;
                        let answer = n.command(&name, &a)?;
                        if name == "team.invite" || name == "team.invitation" {
                            let inv = n.command("team.invitation", &json!({}))?;
                            let _ = events.try_send(Notice::Team(None, json!({"invitation":inv})));
                        }
                        if name == "updates.install" {
                            let _ = events.try_send(Notice::Tray(5));
                        }
                        let _ = events.try_send(Notice::Team(None, answer));
                    }
                    Request::Api(c) => {
                        let run = || -> Result<V> {
                            ensure!(!c.cancel.load(Ordering::Acquire), "已取消");
                            if c.name.starts_with("team.") || c.name.starts_with("updates.") {
                                return guard
                                    .as_mut()
                                    .context("团队服务未就绪")?
                                    .command(&c.name, &c.args);
                            }
                            if c.name == "workspaces.list" {
                                let mut r = svc.call(&c.name, &c.args, &c.cancel)?;
                                if let Some(n) = guard.as_ref()
                                    && n.allowed().is_ok()
                                    && let Some(t) = &n.space
                                {
                                    r["workspaces"].as_array_mut().unwrap().push(json!({"workspaceId":t.store.board.settings.space,"type":"team","name":"团队空间"}));
                                }
                                return Ok(r);
                            }
                            let dest = c.args["workspaceId"].as_str().context("缺少目标空间")?;
                            let target = select(&mut svc, guard.as_deref_mut(), dest)?;
                            if c.name == "workspace.open_directory" {
                                tongye_rust::service::open_path(&target.store.root, false)?;
                                return Ok(json!({"accepted":true}));
                            }
                            let response = target.call(&c.name, &c.args, &c.cancel)?;
                            if c.args.get("requestId").is_some() {
                                let _ = events.try_send(Notice::Refresh(Arc::new(
                                    target.store.board.clone(),
                                )));
                            }
                            Ok(response)
                        };
                        let mut run = run;
                        let result = run();
                        let _ = c.reply.send(result);
                    }
                    Request::Gestures(dest, actions) => {
                        let result = select(&mut svc, guard.as_deref_mut(), &dest)
                            .and_then(|target| {
                                let msg = target.store.execute_gestures(&actions)?;
                                Ok((Arc::new(target.store.board.clone()), msg))
                            })
                            .map_err(|e| format!("{e:#}"));
                        // Share the notice channel with MCP changes to preserve commit order.
                        let _ = events.try_send(Notice::Gestures(result));
                    }
                    Request::Side(dest, cmd) => {
                        let target = select(&mut svc, guard.as_deref_mut(), &dest)?;
                        target.store.execute(cmd)?;
                        let _ =
                            events.try_send(Notice::Refresh(Arc::new(target.store.board.clone())));
                    }
                    Request::Write(dest, cmd, extra) => {
                        let result=(||->Result<_>{
                            let common=matches!(cmd,Command::Pref(_)|Command::Profile(..))||matches!(&cmd,Command::Composite(v) if v.iter().all(|c|matches!(c,Command::Profile(..)|Command::Pref(_))));
                            if common && dest!=personal{
                                svc.store.execute(cmd.clone())?;
                            }
                            let target=select(&mut svc,guard.as_deref_mut(),&dest)?;
                            let msg=target.store.execute(cmd)?;
                            let board=Arc::new(target.store.board.clone());
                            if common&&let Some(n)=guard.as_mut(){n.profile(&board.settings.name)?;n.emit(true);}
                            Ok((board,msg))
                        })().map_err(|e|format!("{e:#}"));
                        if let Some(sender) = extra {
                            if let Ok((board, _)) = &result {
                                let _ = events.try_send(Notice::Refresh(board.clone()));
                            }
                            let _ = sender.try_send(result);
                        } else {
                            let _ = output.send_blocking(result);
                        }
                    }
                    Request::Job(dest, job) => job(select(&mut svc, guard.as_deref_mut(), &dest)?),
                    Request::Draft(dest, key, body) => {
                        let target = select(&mut svc, guard.as_deref_mut(), &dest)?;
                        if let Some(v) = body {
                            target
                                .store
                                .conn()
                                .execute("INSERT OR REPLACE INTO drafts VALUES(?1,?2)", [key, v])?;
                        } else {
                            target
                                .store
                                .conn()
                                .execute("DELETE FROM drafts WHERE id=?1", [key])?;
                        }
                    }
                    Request::Retry => {}
                }
                Ok(())
            })();
            if let Err(e) = res {
                let _ = events.try_send(Notice::Alert(format!("{e:#}")));
            }
        }
    });
    (
        Backend {
            send,
            recv,
            notify,
            notices,
        },
        thread,
    )
}
fn select<'a>(
    personal: &'a mut Service,
    node: Option<&'a mut tongye_rust::team::Node>,
    id: &str,
) -> Result<&'a mut Service> {
    if personal.store.board.settings.space == id {
        return Ok(personal);
    }
    let n = node.context("团队服务不可用")?;
    n.allowed()?;
    n.space
        .as_mut()
        .filter(|s| s.store.board.settings.space == id)
        .context("目标空间已退出")
}
