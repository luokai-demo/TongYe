# 模块与数据架构

项目采用单个 Cargo 包、共享库和多个可执行入口。UI 与 MCP 通过相同业务服务操作空间数据。

## 可执行入口

| 入口 | 职责 |
| --- | --- |
| `src/main.rs` | GPUI 桌面主程序 |
| `src/bin/TongyeRustMcp.rs` | stdio MCP 桥 |
| `src/bin/TongyeBootstrap.rs` | 安装引导、固定启动入口及卸载 |
| `src/bin/TongyePack.rs` | 签名密钥生成、公钥读取和安装包打包 |

## 模块划分

| 范围 | 主要文件 |
| --- | --- |
| 主界面及任务详情 | `main.rs`、`ui.rs`、`panel.rs`、`task_view.rs` |
| 灵动岛及桌面交互 | `island.rs`、`desktop.rs`、`quick.rs`、`tray.rs`、`shortcut.rs` |
| 后台请求与业务 | `backend.rs`、`service.rs`、`protocol.rs`、`ipc.rs` |
| 数据与备份 | `store.rs`、`store/bundle.rs`、`store/extras.rs` |
| 协作记录及网络 | `store/replica.rs`、`team.rs`、`team/network.rs`、`collaboration.rs` |
| 附件与导入 | `attachments.rs`、`attachments/`、`imports.rs`、`utility/import_panel.rs` |
| Windows 与发行 | `platform.rs`、`launch.rs`、`release.rs`、`bin/setup/` |

表中路径均相对于 `src/`。

## 数据流

每个空间持有独立 SQLite 数据库。个人空间以本库为准，团队空间使用 Automerge 协作记录并投影到 SQL 数据。SQLite 启用 WAL 和 FULL 同步。UI、MCP、导入及恢复使用同一业务写入入口，后台串行处理空间变更，成功后通知界面。

MCP 桥通过当前用户的 Windows 命名管道连接桌面。写请求使用请求编号和账本去重，工具参数拒绝未知字段。高影响操作通过明确确认参数授权。桥接不自行打开业务库。

附件保存真实字节，以 SHA-256 校验，已发布版本与外部编辑副本分开。备份包含空间业务记录和相关附件，不包含签名私钥、设备与团队凭据、应用偏好或临时文件。

局域网团队使用邀请、设备身份、TLS 和协作记录同步。网络实现包含连接预算、分块、续传、换源及内容校验。跨空间切换保持数据隔离。

## 资料及安装目录

直接运行时使用程序旁的 `data/`。安装后的固定入口选择已验证版本目录，资料仍位于安装根目录的 `data/`。开发者可通过 `--profile=<目录>` 使用隔离资料。资料目录需要为空或属于当前产品格式。

安装包携带签名清单、文件摘要与版本信息。更新先写入暂存版本并校验，再切换当前指针。卸载保留资料和未知文件。旧 Qt 版资料、身份和安装体系不与 Rust 版混用。
