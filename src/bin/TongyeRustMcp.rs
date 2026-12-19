use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
use std::{
    io::{self, BufRead, Write},
    thread,
};
use tongye_rust::{ipc, protocol::TOOLS};
use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
fn call(root: &std::path::Path, pid: u32, m: &V) -> Result<V> {
    let params = &m["params"];
    match m["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(
            json!({"protocolVersion":params["protocolVersion"].as_str().filter(|v|matches!(*v,"2024-11-05"|"2025-03-26"|"2025-06-18"|"2025-11-25")).unwrap_or("2025-06-18"),"capabilities":{"tools":{}},"serverInfo":{"name":"tongye-rust","version":env!("CARGO_PKG_VERSION")}}),
        ),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools":&*TOOLS})),
        "tools/call" => {
            let name = params["name"].as_str().context("缺少工具名称")?;
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            ensure!(pid != 0, "桌面未启动");
            Ok(match ipc::ask(root, name, args) {
                Ok(mut data) => {
                    let mut content = vec![];
                    if let Some(img) = data.get_mut("image") {
                        content
                            .push(json!({"type":"image","data":img.take(),"mimeType":"image/png"}));
                    }
                    content.push(json!({"type":"text","text":data.to_string()}));
                    json!({"content":content,"structuredContent":data,"isError":false})
                }
                Err(e) => {
                    json!({"isError":true,"content":[{"type":"text","text":format!("{e:#}")}]})
                }
            })
        }
        _ => anyhow::bail!("未知方法"),
    }
}
fn main() -> Result<()> {
    let root = ipc::root()?;
    let pid = ipc::desktop_pid(&ipc::connect(&root).context("请先启动同页 Rust 桌面版")?)?;
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    ensure!(!handle.is_null(), "无法监控桌面进程");
    let raw = handle as usize;
    thread::spawn(move || unsafe {
        WaitForSingleObject(raw as _, u32::MAX);
        CloseHandle(raw as _);
        std::process::exit(0)
    });
    let stdin = io::stdin();
    let mut jobs = vec![];
    for line in stdin.lock().lines() {
        let line = line?;
        if line.is_empty() {
            continue;
        }
        let m = serde_json::from_str::<V>(&line);
        if m.as_ref().is_ok_and(|v| v.get("id").is_none()) {
            continue;
        }
        jobs.retain(|t: &thread::JoinHandle<()>| !t.is_finished());
        if jobs.len() >= 8 {
            let _ = jobs.remove(0).join();
        }
        let root = root.clone();
        jobs.push(thread::spawn(move||{
            let response=match m{
                Ok(m)=>match call(&root,pid,&m){Ok(v)=>json!({"jsonrpc":"2.0","id":m["id"],"result":v}),Err(e)=>json!({"jsonrpc":"2.0","id":m["id"],"error":{"code":-32601,"message":e.to_string()}})},
                Err(_)=>json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"无效 JSON"}})
            };
            let mut out=io::stdout().lock();let _=writeln!(out,"{response}");let _=out.flush();
        }));
    }
    for t in jobs {
        let _ = t.join();
    }
    Ok(())
}
