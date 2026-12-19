# 同页 TongYe

同页是一款面向 Windows 的本地任务管理桌面应用，使用 Rust、GPUI 和 GPUI Kit 开发。可以在主窗口中管理任务，也可以通过托盘、快捷键和贴边灵动岛快速记录与查看待办。

当前源码版本为 **0.1.9**，支持 Windows 10 22H2 / Windows 11 x64。项目已有个人空间、局域网协作、MCP 自动化和独立安装更新实现。维护者已确认长期运行正常，实体多机联机尚未测试，其他验收范围见[测试说明](docs/testing.md)。

## 主要功能

- 看板与列表视图，自定义状态、任务排序、标签、截止日期、清单和讨论。
- 任务附件、版本历史、图片预览、外部编辑副本和附件目录迁移。
- XLSX、CSV、TSV 导入，支持字段映射、结果预览和重复项检查。
- 个人空间与团队空间，局域网邀请、离线合并和附件同步。
- 空间备份与恢复、活动记录、回收站及数据维护。
- 托盘、快速添加、全局快捷键、浅色与深色主题，以及支持顶部和侧边吸附的灵动岛。
- 独立 stdio MCP 桥，提供 87 项工具，与桌面共用业务入口。
- 安装、卸载及带 Ed25519 验证的 Rust 版本更新。

## 开发与运行

需要 Windows x64、Rust MSVC 工具链、Visual Studio 的 C++ 桌面开发工具和 Windows SDK。工具链配置记录在 [rust-toolchain.toml](rust-toolchain.toml)，完整步骤见[构建说明](docs/building.md)。

在项目目录的 PowerShell 中执行以下命令。

```powershell
.\构建.ps1 -Check
.\build\TongyeRust.exe
```

构建脚本会下载锁定依赖、编译着色器、执行检查并生成开发安装包。首次构建在本机 `.local/` 中生成独立开发签名，后续构建复用该身份。构建输出、运行数据及本地签名均被 Git 忽略。

普通用户请从 [GitHub Releases](https://github.com/luokai-demo/TongYe/releases) 下载 `TongYe-0.1.9-windows-x64-setup.exe`，按[中文安装说明](docs/installation.md)操作，无需准备开发环境。开发者生成的本地发布材料位于被 Git 忽略的 `dist/`，安装包通过 GitHub Releases 单独分发。

运行数据默认保存在程序旁的 `data/`，开发预览使用 `build/data/`。测试现有安装之外的流程时，可显式指定独立资料目录。

```powershell
.\build\TongyeRust.exe "--profile=$PWD\.preview\manual"
```

本版资料格式与早期 Qt 版隔离，不自动迁移旧资料。请先使用测试资料体验，并通过应用内备份功能保存重要内容。

## MCP

先启动桌面程序，再将 `build/TongyeRustMcp.exe` 配置为 MCP 客户端的 stdio 命令。使用自定义资料目录时，两者应传入相同的 `--profile=...` 参数。桥接程序随桌面退出，不能单独操作业务数据库。

工具定义见 [src/protocol.rs](src/protocol.rs)。永久删除、覆盖恢复、退出团队及安装更新等操作通过明确参数确认。

## 文档

- [安装、升级、备份与卸载](docs/installation.md)
- [0.1.9 中文发布说明](docs/release-0.1.9.md)
- [构建、签名与打包](docs/building.md)
- [模块与数据架构](docs/architecture.md)
- [产品行为](docs/product.md)
- [测试方法与已知限制](docs/testing.md)
- [版本变化](CHANGELOG.md)
- [贡献说明](CONTRIBUTING.md)
- [安全、隐私与漏洞报告](SECURITY.md)
- [依赖与资源授权说明](THIRD_PARTY.md)

## 项目状态

历史开发记录包含格式检查、Clippy、Rust 测试、隔离桌面回归和三节点回环验证。本次公开仓库的实际构建与测试结果见[测试说明](docs/testing.md)，仍需扩充不同 Windows、网络及显示设备组合的验收。

仓库不包含历史私人发行密钥、私人会话、用户资料、验收录屏或原归档的 Git 历史。公开版使用独立正式发行身份，升级测试应使用独立目录。本次未配置 Windows Authenticode 证书，系统可能提示未知发布者。

## 许可证

项目采用 [Apache-2.0](LICENSE) 许可证，允许依许可条件使用、修改和商业分发，并包含专利授权条款。第三方组件和素材遵循各自许可证，见 [THIRD_PARTY.md](THIRD_PARTY.md)。
