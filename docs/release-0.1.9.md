# 同页 0.1.9

同页是一款 Windows 本地任务管理软件，支持看板、列表、任务正文、清单、讨论、附件、表格导入、备份和 MCP 自动化。源码采用 Apache-2.0 许可证。

## 本版更新

- 优化表格导入步骤、字段映射、预览和底部操作。
- 优化映射样例读取，按需收集所选列。
- 改善灵动岛快捷键录入，发生冲突时保留原设置。
- 开源发布，提供中文说明与真实界面截图。

## 软件界面

以下为使用演示资料的 Windows 真实窗口截图。

### 浅色看板

按状态查看任务，并显示标签、清单进度和讨论数量。

![同页浅色看板](https://raw.githubusercontent.com/luokai-demo/TongYe/v0.1.9/docs/screenshots/board-light.png)

### 任务详情

集中编辑正文、属性、附件、清单和讨论。

![同页任务详情](https://raw.githubusercontent.com/luokai-demo/TongYe/v0.1.9/docs/screenshots/task-detail.png)

## 下载安装

1. 下载 **[Windows x64 安装包](https://github.com/luokai-demo/TongYe/releases/download/v0.1.9/TongYe-0.1.9-windows-x64-setup.exe)**。
2. 使用 Windows 10 22H2 或 Windows 11 x64，并确保已安装微软 [Visual C++ x64 运行库](https://aka.ms/vc14/vc_redist.x64.exe)。
3. 运行安装包并确认目录，完成后从开始菜单中的“同页 Rust”启动。

校验、备份、升级和卸载步骤见[中文安装说明](https://github.com/luokai-demo/TongYe/blob/v0.1.9/docs/installation.md)。

## 使用提醒

- 资料保存在安装目录的 `data/`，卸载会保留资料，重要内容请定期备份。
- 当前没有 Windows Authenticode 代码签名，系统可能提示未知发布者。请核对下载来源与文件摘要。
- 日常长期运行正常，**实体多机联机尚未测试**。构建、测试结果及其他待验收项目见[测试说明](https://github.com/luokai-demo/TongYe/blob/v0.1.9/docs/testing.md)。

## 下载文件

| 文件 | 用途 |
| --- | --- |
| `TongYe-0.1.9-windows-x64-setup.exe` | Windows x64 正式安装包 |
| `TongYe-installation.zh-CN.md` | 中文安装、备份、升级和卸载说明 |
| `TongYe-0.1.9-third-party.zip` | 第三方许可证、声明及对应源码 |
| `SHA256SUMS.txt` | 文件摘要校验清单 |
| `TongYe-release-public-key.txt` | 发行签名公钥 |
| `LICENSE`、`NOTICE`、`THIRD_PARTY.md` | 项目授权与第三方说明 |

源码可通过下方的源码附件获取。分发安装包时，请同时保留许可证和第三方声明材料。
