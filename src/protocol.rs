use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::sync::LazyLock;
use uuid::Uuid;

// r: read, w: transaction, x: non-replayable, u: desktop, q: desktop query.
const SPEC: &str = r#"
q workspaces.list 查询真实空间
r workspace.overview 查询状态与排序标识
r operations.new_request 生成30天内可用的写入请求编号
r tasks.list 分页查询任务 query?:200 columnId?:40 offset?:n limit?:1-200 deleted?:b
r tasks.get 读取任务 id:i
r tasks.items 分页读取清单或讨论 id:i kind:checks|comments offset?:n limit?:1-100
w columns.save 创建或修改状态 id?:i name:40 color:7 defaultCompleted:b position:0-100000
r columns.get 状态和当前任务顺序 id:i
w columns.delete 删除状态并迁移或回收 id:i targetId?:i deleteTasks?:b
w columns.sort 整理本列顺序 id:i
w columns.complete 批量标记完成 id:i completed:b
w columns.trash_completed 批量回收已完成任务 id:i
w tasks.create 在已有状态内创建任务 columnId:i title:160 description?:200000 markerId?:40
w tasks.update 更新一个属性 id:i field:title|description|tags|due|markerId|completed|ownerId value:scalar
w tasks.move 移动任务或手动排序 id:i columnId:i beforeId?:40 isManual?:b
w tasks.trash 回收任务 id:i
w tasks.copy 复制任务并重置清单 id:i
w tasks.purge 永久删除回收任务 id:i confirmDelete:b
w tasks.restore 从回收站恢复到已有状态 id:i columnId:i
w markers.save 保存完整有序标识目录 markers:markers
w checks.add 添加清单项 id:i text:500
w checks.set_checked 设置勾选 id:i itemId:i checked:b
w checks.delete 删除清单项 id:i itemId:i
w comments.add 添加讨论 id:i text:10000
w comments.delete 删除讨论 id:i itemId:i
r attachments.list 查询空间附件 query?:200 offset?:n deleted?:b
r attachments.get 附件及历史版本 id:i
r attachments.preview 返回最长边512像素的图片预览 id:i versionId?:i
r attachments.read 分段读取指定版本 id:i versionId?:i offset?:n limit?:1-262144
w attachments.add 导入本机文件 id:i paths:paths
w attachments.remove 回收附件 id:i
w attachments.restore 恢复附件 id:i
w attachments.publish 发布编辑副本 id:i
w attachments.purge 永久删除已回收附件 id:i confirmDelete:b
w attachment_versions.restore 恢复历史内容为新版本 id:i versionId:i
r activities.list 查看活动游标 before?:n
r workspace_settings.get 获取清理规则和本机资料目录
w workspace_settings.update 更新保留期 settings:rules
w maintenance.cleanup 立即清理指定范围或按保留期清理 kind:trash|attachments|logs manual:b confirmDelete?:b fingerprint?:64
x attachments.prepare 打开、编辑、定位或另存指定版本 id:i versionId?:i fileAction:open|edit|reveal|save target?:32768
w storage.migrate_attachments 迁移本空间所有附件版本 parent:32768
r logs.read 诊断日志
x logs.export 导出脱敏的诊断记录 target:32768
x workspace.backup 导出完整空间快照到新目录 target:32768
x workspace.read_backup 只读校验并生成合并预览 source:32768
x workspace.preview_restore 比对恢复方案或分页查询冲突 restoreId:i mode:merge|replace offset?:n
x workspace.close_restore 丢弃恢复预览 restoreId:i
w workspace.restore_backup 按已预览方案恢复 restoreId:i mode:merge|replace fingerprint:64 choices:map conflictDefault?:current|backup confirmReplace?:b
x imports.read 创建导入草稿 importId:i path?:32768 paths?:files sheet?:0-1000 header?:1-100000 encoding?:30 delimiter?:10 columnId?:i
x imports.preview 按映射预览并分页 importId:i plan:plan offset?:n mappingOnly?:b
x imports.assign_files 为源行分配附件 importId:i row:2-100000 paths:paths
w imports.commit 再次查重后提交 importId:i plan:plan
x imports.export_errors 导出错误行 importId:i target:32768
x imports.close 关闭导入草稿 importId:i
q app.status 获取运行状态
u app.navigate 切换页面 page:任务大厅|附件库|活动记录|回收站|日志维护|设置
u app.set_space 切换工作空间 space:personal|team
u app.set_visible 显示或隐藏主窗口 visible:b noteId?:40
u app.control_window 操作窗口 state:normal|maximized|minimized|close
u workspace.open_directory 打开空间资料目录 workspaceId:i
u logs.open_directory 打开日志目录
u operations.cancel 取消在途写入 workspaceId:i targetRequestId:i
u imports.stop 停止指定导入 workspaceId:i importId:i
u app.open_task 打开任务详情 workspaceId:i id:i
u app.close_task 关闭详情
u app.quick_add 快速添加
u app.quit 退出同页
u preferences.set 设置个人偏好 dark?:b closeToTray?:b memberName?:40
u member.set_avatar 设置共用头像 path:32768
q notes.list 查询灵动岛
u note.set_visible 打开或关闭灵动岛 visible:b
u note.configure 灵动岛状态与贴边设置 space?:personal|team columnId?:40 pinned?:b edgeIsland?:b
u note.set_bounds 设置灵动岛位置和尺寸 noteId?:40 x:coord y:coord width:280-3000 height:220-3000
u note.set_shortcut 设置灵动岛快捷键 value:100
u team.set_enabled 启停局域网 enabled:b
u team.invite 创建十分钟一次性邀请
u team.leave 退出团队并删除本机团队资料 teamId:i confirmDelete:b
u team.retry_cleanup 重试退出后的清理
q team.invitation 查看有效邀请码
u team.join 使用一次性邀请码加入 code:100
u team.cancel_join 取消加入
u team.revoke 撤销其他成员凭据 key:128 confirm:b
u team.rotate_key 轮换团队密钥 generation:n confirm:b
u team.renew_certificate 续期设备证书
u updates.fetch 获取已验证的更新包
u updates.install 安装已验证更新 noticeId:200 confirmInstall:b
u updates.acknowledge 标记更新已查看 noticeId:200
"#;
fn object(fields: &str) -> V {
    let mut required = Vec::new();
    let mut props = json!({});
    for f in fields.split_whitespace() {
        let (k, t) = f.split_once(':').unwrap();
        let key = k.trim_end_matches('?');
        if key == k {
            required.push(k);
        }
        props[key] = schema(t);
    }
    json!({"type":"object","properties":props,"required":required,"additionalProperties":false})
}
fn schema(t: &str) -> V {
    let array = |item: V, max: u32| json!({"type":"array","items":item,"maxItems":max});
    let number = |min: i64, max: i64| json!({"type":"integer","minimum":min,"maximum":max});
    match t {
        "i" => json!({"type":"string","format":"uuid"}),
        "b" => json!({"type":"boolean"}),
        "coord" => number(-100000, 100000),
        "n" => number(0, 9007199254740991),
        "scalar" => json!({"type":["boolean","string"],"maxLength":200000}),
        "map" => json!({"type":"object"}),
        "paths" | "files" => array(schema("32768"), if t == "paths" { 100 } else { 5000 }),
        "markers" => array(object("id?:40 name:30 color:7"), 1000),
        "rules" => object("trash:rule attachments:rule logs:rule"),
        "rule" => object("enabled:b days:1-3650"),
        "mapping" => array(
            object("value:200 targetId?:40 name?:40 color?:7 completed?:b skip?:b"),
            2000,
        ),
        "index" => number(-1, 99),
        "indices" => array(number(0, 99), 100),
        "rows" => array(number(2, 100000), 100000),
        "plan" => object(
            "title:index header:1-100000 states:mapping markers?:mapping owners?:mapping excluded?:rows titles?:map state?:index due?:index completed?:index marker?:index owner?:index files?:index sourceId?:index description?:indices tags?:indices extra?:indices fillState?:b includeHidden?:b allowMissing?:b combineFiles?:b tagSeparator?:500 fileSeparator?:500 completedValues?:500 encoding?:500 delimiter?:500",
        ),
        _ if t.contains('|') => json!({"type":"string","enum":t.split('|').collect::<Vec<_>>()}),
        _ if t.contains('-') => {
            let (a, b) = t.split_once('-').unwrap();
            number(a.parse().unwrap(), b.parse().unwrap())
        }
        _ => json!({"type":"string","maxLength":t.parse::<usize>().unwrap()}),
    }
}
pub static TOOLS: LazyLock<Vec<V>> = LazyLock::new(|| {
    SPEC.lines().filter(|s|!s.is_empty()).map(|s|{
    let mut words=s.split_whitespace();let kind=words.next().unwrap();let name=words.next().unwrap();let text=words.next().unwrap();
    let mut fields=words.collect::<Vec<_>>();
    if matches!(kind,"r"|"w"|"x"){fields.push("workspaceId:i");}
    if kind=="w"{fields.extend(["requestId:i","expected?:map"]);}
    json!({"name":name,"description":text,"inputSchema":object(&fields.join(" ")),"annotations":{"readOnlyHint":matches!(kind,"q"|"r"),"idempotentHint":matches!(kind,"q"|"r"|"w"),"destructiveHint":name.contains("purge")||name.ends_with("delete")||matches!(name,"maintenance.cleanup"|"workspace.restore_backup"|"team.leave"|"team.revoke"|"updates.install")}})
}).collect()
});
fn check(v: &V, s: &V, k: &str) -> Result<()> {
    match s["type"].as_str() {
        Some("object") => {
            let map = v.as_object().context("需提供对象")?;
            if let Some(keys) = s["required"].as_array() {
                for key in keys {
                    ensure!(map.contains_key(key.as_str().unwrap()), "缺少 {key}");
                }
            }
            if s["additionalProperties"] == false {
                for (key, value) in map {
                    let child = &s["properties"][key];
                    ensure!(!child.is_null(), "未知参数 {key}");
                    check(value, child, key)?;
                }
            }
        }
        Some("array") => {
            let items = v.as_array().context("需提供数组")?;
            ensure!(
                items.len() <= s["maxItems"].as_u64().unwrap() as usize,
                "{k} 数量超限"
            );
            for x in items {
                check(x, &s["items"], k)?;
            }
        }
        Some("string") => {
            let st = v.as_str().context("需提供字符串")?;
            if s["format"] == "uuid" {
                ensure!(
                    Uuid::parse_str(st).is_ok_and(|u| u.to_string() == st),
                    "无效 UUID {k}"
                );
            }
            if let Some(n) = s["maxLength"].as_u64() {
                ensure!(st.chars().count() <= n as usize, "{k} 过长");
            }
            if let Some(values) = s["enum"].as_array() {
                ensure!(values.contains(v), "无效选项 {k}");
            }
        }
        Some("boolean") => ensure!(v.is_boolean(), "{k} 需要布尔值"),
        Some("integer") => {
            let n = v.as_i64().context("需要整数")?;
            ensure!(
                n >= s["minimum"].as_i64().unwrap() && n <= s["maximum"].as_i64().unwrap(),
                "{k} 超出范围"
            );
        }
        _ => ensure!(
            v.is_boolean() || v.as_str().is_some_and(|x| x.chars().count() <= 200000),
            "值类型无效"
        ),
    }
    Ok(())
}
pub fn validate(name: &str, args: &V) -> Result<()> {
    let tool = TOOLS
        .iter()
        .find(|t| t["name"] == name)
        .context("工具不存在")?;
    check(args, &tool["inputSchema"], "arguments")?;
    match name {
        "tasks.purge" | "attachments.purge" | "team.leave" if args["confirmDelete"] != true => {
            bail!("请确认删除")
        }
        "team.revoke" | "team.rotate_key" if args["confirm"] != true => bail!("请确认成员操作"),
        "updates.install" if args["confirmInstall"] != true => bail!("请确认安装"),
        "workspace.restore_backup"
            if args["mode"] == "replace" && args["confirmReplace"] != true =>
        {
            bail!("请确认覆盖")
        }
        "maintenance.cleanup" if args["manual"] == true && args["confirmDelete"] != true => {
            bail!("请确认立即清理")
        }
        _ => Ok(()),
    }
}
#[test]
fn catalogue() {
    assert_eq!(TOOLS.len(), 87);
    for tool in TOOLS.iter() {
        assert!(validate(tool["name"].as_str().unwrap(), &json!({"unknown":1})).is_err());
    }
}
