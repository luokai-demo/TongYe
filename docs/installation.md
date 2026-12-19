# 安装与使用

## 系统要求

支持 Windows 10 22H2 或 Windows 11 x64，需要可用的 Direct3D 11 图形环境。普通用户无需安装开发工具。

本版依赖微软 [Visual C++ x64 运行库](https://aka.ms/vc14/vc_redist.x64.exe)，安装包未内置该组件。如果系统提示缺少 `VCRUNTIME140.dll` 或 `MSVCP140.dll`，请先安装官方运行库，避免从第三方网站单独下载 DLL。

## 下载与校验

从 [GitHub Releases](https://github.com/luokai-demo/TongYe/releases/latest) 下载 `TongYe-0.1.9-windows-x64-setup.exe`。需要校验文件时，同时下载 `SHA256SUMS.txt`，并执行以下命令。

```powershell
Get-FileHash .\TongYe-0.1.9-windows-x64-setup.exe -Algorithm SHA256
```

将结果与清单中的同名项核对。摘要用于检查文件一致性，请同时确认下载来源。

安装包使用 Ed25519 发行签名验证安装内容与更新身份，当前没有 Windows Authenticode 代码签名。系统可能显示未知发布者或 SmartScreen 提醒，请先核对来源与摘要，不建议关闭系统安全保护。

## 安装与启动

1. 运行安装包，在界面中确认安装目录。
2. 默认目录为当前用户的 `%LOCALAPPDATA%\TongyeRust`，通常无需管理员权限。自定义目录应具有当前用户的写入权限。
3. 安装完成后，从开始菜单中的“同页 Rust”启动，也可运行安装目录下的 `TongyeRust.exe`。

软件会登记当前用户的卸载信息和开始菜单入口。首次使用可以在个人空间创建任务，按需选择看板或列表。常用操作见[产品说明](product.md)。

## 资料位置与备份

安装版资料位于安装目录的 `data/`，版本程序位于 `versions/`。直接运行源码构建输出时，资料默认位于程序旁的 `data/`。

建议定期使用应用内备份与恢复功能。手动复制资料目录前，应退出桌面程序及 MCP 桥，避免复制正在写入的数据库。

需要使用独立资料实例时，可以指定自己的资料目录。

```powershell
.\TongyeRust.exe --profile=D:\TongYe-Test\data
```

## 升级

升级前先备份资料，再运行新版安装包并按提示操作。更新包必须具有相同发行签名和更高版本号。如提示签名或版本不匹配，请停止安装并保留原资料。

## 卸载

先从托盘退出软件并关闭 MCP 客户端，再通过 Windows“已安装的应用”卸载“同页 Rust”，或运行安装目录下的 `TongyeRustUninstall.exe`。

卸载会保留 `data/` 用户资料。确定永久清除时，请先备份，再手动删除确认无误的资料目录。

## MCP 接入

先启动桌面程序，再将安装目录下的 `TongyeRustMcp.exe` 配置为客户端的 stdio 命令。自定义资料目录时，两者传入相同的 `--profile=...`。工具参数见[协议定义](../src/protocol.rs)。

## 问题反馈

请提供系统版本、软件版本、缩放比例及复现步骤，优先使用空白资料复现。反馈前移除任务内容、个人路径、邀请码和设备信息，安全问题通过[私密漏洞报告入口](https://github.com/luokai-demo/TongYe/security/advisories/new)提交。
