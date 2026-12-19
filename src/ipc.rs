use crate::{
    protocol,
    store::{plain, sha256},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{Pipes::*, Threading::*},
};
pub fn root() -> Result<PathBuf> {
    let profile = std::env::args_os()
        .skip(1)
        .find_map(|v| v.to_str()?.strip_prefix("--profile=").map(PathBuf::from));
    let exe = std::env::current_exe()?;
    let base = exe.parent().unwrap();
    let p = if let Some(p) = profile {
        p
    } else if let Some(versions) = base
        .parent()
        .filter(|v| v.file_name().is_some_and(|k| k == "versions"))
    {
        let root = versions.parent().context("安装根目录异常")?;
        let index = crate::release::FILES
            .iter()
            .position(|name| exe.file_name().unwrap() == *name)
            .context("入口名称无效")?;
        ensure!(
            crate::release::executable(root, &crate::release::trust()?, index)? == exe,
            "请使用安装根目录中的固定入口"
        );
        root.join("data")
    } else {
        base.join("data")
    };
    plain(&p)?;
    Ok(p)
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn endpoint(root: &Path) -> Result<String> {
    let path = root.canonicalize()?.to_string_lossy().to_lowercase();
    Ok(format!(
        r"\\.\pipe\TongyeRust-{}",
        &sha256(path.as_bytes())[..40]
    ))
}
pub struct Call {
    pub name: String,
    pub args: V,
    pub reply: std::sync::mpsc::Sender<Result<V>>,
    pub cancel: Arc<AtomicBool>,
}
fn descriptor() -> Result<*mut std::ffi::c_void> {
    let mut token = std::ptr::null_mut();
    // Restrict local clients to the owner's actual logon account, even for elevated processes.
    unsafe {
        ensure!(
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) != 0,
            "无法查询进程身份"
        );
        let mut len = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        let mut info = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
        let ok = GetTokenInformation(token, TokenUser, info.as_mut_ptr().cast(), len, &mut len);
        CloseHandle(token);
        ensure!(
            ok != 0 && len as usize >= size_of::<TOKEN_USER>(),
            "账户信息读取失败"
        );
        let mut ptr = std::ptr::null_mut();
        ensure!(
            ConvertSidToStringSidW((*info.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut ptr) != 0,
            "SID 转换失败"
        );
        let mut n = 0;
        while *ptr.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, n));
        LocalFree(ptr.cast());
        let mut sd = std::ptr::null_mut();
        let acl = wide(&format!("D:P(A;;GA;;;{sid})"));
        ensure!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                acl.as_ptr(),
                1,
                &mut sd,
                std::ptr::null_mut()
            ) != 0,
            "管道权限初始化失败"
        );
        Ok(sd)
    }
}
fn make_pipe(path: &str, first: bool) -> Result<File> {
    let attr = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as _,
        lpSecurityDescriptor: descriptor()?,
        bInheritHandle: 0,
    };
    unsafe {
        let h = CreateNamedPipeW(
            wide(path).as_ptr(),
            PIPE_ACCESS_DUPLEX
                | if first {
                    FILE_FLAG_FIRST_PIPE_INSTANCE
                } else {
                    0
                },
            PIPE_REJECT_REMOTE_CLIENTS,
            16,
            65536,
            65536,
            1000,
            &attr,
        );
        LocalFree(attr.lpSecurityDescriptor);
        ensure!(
            h != INVALID_HANDLE_VALUE,
            "管道创建失败 {}",
            std::io::Error::last_os_error()
        );
        Ok(File::from_raw_handle(h))
    }
}
fn read_msg(stream: &mut File) -> Result<V> {
    let mut h = [0; 4];
    stream.read_exact(&mut h)?;
    let n = u32::from_le_bytes(h) as usize;
    ensure!(n <= 16 * 1024 * 1024, "消息过大");
    let mut b = vec![0; n];
    stream.read_exact(&mut b)?;
    Ok(serde_json::from_slice(&b)?)
}
fn write_msg(stream: &mut File, data: &V) -> Result<()> {
    let b = serde_json::to_vec(data)?;
    ensure!(b.len() <= 16 * 1024 * 1024, "响应过大，请分页");
    stream.write_all(&(b.len() as u32).to_le_bytes())?;
    stream.write_all(&b)?;
    Ok(())
}
pub fn connect(root: &Path) -> Result<File> {
    let name = endpoint(root)?;
    let mut last = None;
    for _ in 0..5 {
        match fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(f) => return Ok(f),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                last = Some(e);
                unsafe {
                    WaitNamedPipeW(wide(&name).as_ptr(), 300);
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(last.context("桌面会话不可用")?.into())
}
pub fn desktop_pid(f: &File) -> Result<u32> {
    let mut pid = 0;
    ensure!(
        unsafe { GetNamedPipeServerProcessId(f.as_raw_handle(), &mut pid) } != 0,
        "无法取得桌面进程编号"
    );
    Ok(pid)
}
/// Ask only the desktop serving this data directory to quit. The reply can
/// race process shutdown, so wait for that process rather than a pipe reply.
pub fn quit_and_wait(root: &Path) -> Result<()> {
    use std::os::windows::io::OwnedHandle;
    let mut pipe = connect(root).context("无法连接同页，请等启动完成后重试")?;
    let pid = desktop_pid(&pipe)?;
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    ensure!(!handle.is_null(), "无法确认同页的退出状态");
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    write_msg(&mut pipe, &json!({"name":"app.quit","arguments":{}}))?;
    ensure!(
        unsafe { WaitForSingleObject(process.as_raw_handle(), 15_000) } == WAIT_OBJECT_0,
        "同页仍在运行。请先处理未保存的内容，退出同页后重试。"
    );
    Ok(())
}

pub fn ask(root: &Path, name: &str, a: V) -> Result<V> {
    let mut f = connect(root)?;
    write_msg(&mut f, &json!({"name":name,"arguments":a}))?;
    let reply = read_msg(&mut f)?;
    if let Some(e) = reply["error"].as_str() {
        anyhow::bail!("{e}");
    }
    Ok(reply["result"].clone())
}
type Pending = Arc<Mutex<HashMap<(String, String), Vec<Arc<AtomicBool>>>>>;
fn serve_one(f: &mut File, pending: &Pending, handler: &dyn Fn(Call) -> Result<()>) -> Result<V> {
    let mut msg = read_msg(f)?;
    let args = msg["arguments"].take();
    let name = msg["name"].as_str().context("缺少工具名称")?;
    protocol::validate(name, &args)?;
    let workspace = args["workspaceId"].as_str().unwrap_or_default().to_string();
    if matches!(name, "operations.cancel" | "imports.stop") {
        let key = args[if name == "operations.cancel" {
            "targetRequestId"
        } else {
            "importId"
        }]
        .as_str()
        .unwrap();
        let mut count = 0;
        if let Some(flags) = pending.lock().unwrap().get(&(workspace, key.into())) {
            for flag in flags {
                flag.store(true, Ordering::Release);
                count += 1;
            }
        }
        return Ok(json!({"cancelled":count}));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let (reply, rx) = std::sync::mpsc::channel();
    let keys = ["requestId", "importId"]
        .iter()
        .filter_map(|&k| args[k].as_str().map(|x| (workspace.clone(), x.into())))
        .collect::<Vec<_>>();
    for key in &keys {
        pending
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .push(cancel.clone());
    }
    let result = handler(Call {
        name: name.into(),
        args,
        reply,
        cancel: cancel.clone(),
    })
    .and_then(|_| rx.recv().context("桌面已退出")?);
    let mut guard = pending.lock().unwrap();
    for key in keys {
        if let Some(list) = guard.get_mut(&key) {
            list.retain(|v| !Arc::ptr_eq(v, &cancel));
            if list.is_empty() {
                guard.remove(&key);
            }
        }
    }
    result
}
pub fn listen(
    root: &Path,
    handler: impl Fn(Call) -> Result<()> + Send + Sync + 'static,
) -> Result<()> {
    let path = endpoint(root)?;
    let mut pipe = make_pipe(&path, true)?;
    let handler = Arc::new(handler);
    let pending = Pending::default();
    thread::spawn(move || {
        loop {
            let h = pipe.as_raw_handle();
            if unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } == 0
                && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED
            {
                break;
            }
            let next = make_pipe(&path, false);
            let handler = handler.clone();
            let pending = pending.clone();
            thread::spawn(move || {
                let reply = match serve_one(&mut pipe, &pending, handler.as_ref()) {
                    Ok(r) => json!({"result":r}),
                    Err(e) => json!({"error":format!("{e:#}")}),
                };
                let _ = write_msg(&mut pipe, &reply);
            });
            pipe = match next {
                Ok(p) => p,
                Err(_) => loop {
                    thread::sleep(std::time::Duration::from_millis(50));
                    if let Ok(p) = make_pipe(&path, false) {
                        break p;
                    }
                },
            };
        }
    });
    Ok(())
}
