# 同页 TongYe

同页是一款面向 Windows 的本地任务管理软件。你可以用看板和列表整理待办，在任务中保存正文、清单、讨论和附件，也可以通过托盘、全局快捷键和贴边灵动岛快速记录与查看任务。

当前版本为 **0.1.9**，使用 Rust、GPUI 和 GPUI Kit 开发，面向 Windows 10 22H2 与 Windows 11 x64。项目采用 Apache-2.0 开源许可证。

[下载安装包](https://github.com/luokai-demo/TongYe/releases/latest) · [中文安装说明](docs/installation.md) · [本版发布说明](docs/release-0.1.9.md)

## 能做什么

- **管理日常任务**。看板与列表、自定义任务状态、排序、标签、截止日期、清单和讨论。
- **整理任务资料**。添加附件，查看图片和历史版本，保存外部编辑副本，迁移附件目录。
- **导入已有表格**。支持 XLSX、CSV、TSV，提供字段映射、导入预览和重复项检查。
- **备份与恢复**。个人空间与团队空间分开管理，提供空间备份、恢复、活动记录和回收站。
- **快速记录待办**。支持托盘、全局快捷键、浅色与深色主题，以及顶部或侧边吸附的灵动岛。
- **连接自动化工具**。提供独立的 MCP 桥接程序，共 87 项工具，与桌面程序共用业务入口。
- **局域网协作**。已实现邀请加入、离线合并和附件同步，实体多机联机尚未测试。

## 软件界面

以下为 Windows 上运行 0.1.9 的真实窗口截图。截图使用独立演示资料，只裁去了窗口外围的空白边缘，不包含日常用户资料。

### 浅色看板

按待办、进行中和已完成组织任务，在卡片上查看标签、重点标识、清单进度和讨论数量。

![同页浅色看板，展示任务状态、标签和清单进度](docs/screenshots/board-light.png)

### 深色看板

浅色与深色主题可以在设置中切换，任务和资料保持一致。

![同页深色看板，使用与浅色主题相同的演示任务](docs/screenshots/board-dark.png)

### 任务详情

在任务详情中编辑正文，并通过属性、附件、清单和讨论分页整理任务信息。

![同页任务详情，展示正文编辑及属性、附件、清单和讨论入口](docs/screenshots/task-detail.png)

## 下载与安装

1. 打开 [GitHub Releases](https://github.com/luokai-demo/TongYe/releases/latest)，下载 `TongYe-0.1.9-windows-x64-setup.exe`。
2. 如系统缺少运行库，先安装微软官方的 [Visual C++ x64 运行库](https://aka.ms/vc14/vc_redist.x64.exe)。普通用户无需安装 Rust、Visual Studio、Java、.NET 或 Python。
3. 运行安装包并确认安装目录。默认目录为当前用户的 `%LOCALAPPDATA%\TongyeRust`。
4. 安装后从开始菜单中的“同页 Rust”启动，或运行安装目录下的 `TongyeRust.exe`。

完整的文件校验、备份、升级和卸载步骤见[中文安装说明](docs/installation.md)。

### 安装前需要知道

- 安装包已使用同页正式 Ed25519 发行身份签名，用于验证安装内容及更新身份。当前没有 Windows Authenticode 代码签名，系统可能提示未知发布者。
- 安装版资料保存在安装目录的 `data/`。卸载保留用户资料，重要资料请定期通过应用内功能备份。
- 公开版采用独立发行身份，版本保持 0.1.9。旧私人版和开发版请先备份，再选择独立目录安装，不能直接覆盖更新。
- 本版不会自动迁移早期 Qt 版资料。

## 使用与验证状态

维护者已确认日常长期运行正常。当前源码已完成真实 Release 构建、格式检查、严格 Clippy、常规 Rust 测试、签名专项及安装包回归。桌面与 MCP 回归完成了 271 次请求和 75 项工具的成功路径验证。

实体多机联机尚未测试。混合 DPI、多屏切换、真实中文输入法、休眠恢复和干净 Windows 系统上的完整安装体验仍需补充验收。详细证据及待验收范围见[测试说明](docs/testing.md)。

## 从源码构建

需要 Windows x64、Rust MSVC 工具链、Visual Studio C++ 构建工具和 Windows SDK。工具链版本见 [rust-toolchain.toml](rust-toolchain.toml)，准备步骤见[构建说明](docs/building.md)。

在项目目录的 PowerShell 中执行以下命令。

```powershell
.\构建.ps1 -Check
.\build\TongyeRust.exe
```

脚本下载锁定依赖、编译着色器、运行检查，并生成开发签名安装包。首次开发构建在 `.local/` 创建独立开发密钥，后续复用该身份。构建缓存、运行资料与私钥均排除在 Git 之外。

直接运行构建输出时，资料默认保存在 `build/data/`。使用独立资料进行预览可以执行以下命令。

```powershell
.\build\TongyeRust.exe "--profile=$PWD\.preview\manual"
```

正式发行的签名与打包流程见[构建说明](docs/building.md)。

## MCP 自动化

先启动桌面程序，再将安装目录下的 `TongyeRustMcp.exe` 配置为 MCP 客户端的 stdio 命令。从源码运行时，对应路径为 `build/TongyeRustMcp.exe`。

使用自定义资料目录时，桌面和桥接程序应传入相同的 `--profile=...`。桥接程序随桌面退出，不单独操作业务数据库。工具参数见 [src/protocol.rs](src/protocol.rs)，高影响操作需要明确的确认参数。

## 更多文档

- [安装、升级、备份与卸载](docs/installation.md)
- [0.1.9 中文发布说明](docs/release-0.1.9.md)
- [构建、签名与打包](docs/building.md)
- [模块与数据架构](docs/architecture.md)
- [产品行为与快捷键](docs/product.md)
- [测试方法与已知限制](docs/testing.md)
- [版本变化](CHANGELOG.md)
- [贡献说明](CONTRIBUTING.md)
- [安全、隐私与漏洞报告](SECURITY.md)
- [依赖与资源授权说明](THIRD_PARTY.md)

## 开源与隐私

项目采用 [Apache-2.0](LICENSE) 许可证。第三方组件和素材遵循各自许可证，相关材料随 Release 提供。

仓库不包含私人发行密钥、访问凭据、日常用户资料、私人会话或原归档的 Git 历史。反馈问题前请移除任务内容、个人路径、邀请码和设备信息。安全问题请使用[私密漏洞报告入口](https://github.com/luokai-demo/TongYe/security/advisories/new)。
