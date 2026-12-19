# 测试方法与已知限制

## 运行测试

先按[构建说明](building.md)准备 Windows 工具链。

```powershell
.\构建.ps1 -Check
python tests/desktop.py build
```

第一条执行格式检查、严格 Clippy、常规 Rust 测试和完整构建。默认开发签名下额外执行两个被忽略的签名专项测试，覆盖更新内容及安装后的真实桌面与桥接。显式传入发行密钥时跳过这两个需要签名私钥的专项测试。

打包完成后，`-Check` 还会验证实际生成的安装包，覆盖签名校验、文件释放、固定入口、卸载及资料保留。该回归只读取公钥与安装包，在临时目录操作，不读取发行私钥，不修改注册表或开始菜单。

第二条启动隔离桌面实例和 stdio 桥，验证工具目录及业务操作。它在 `.preview/` 中创建测试资料，不应对接日常资料。测试会操作窗口并启动进程，运行期间请等待脚本结束。

## 性能测试

```powershell
python tests/performance.py build --burst
python tests/performance.py build --steady
python tests/compare.py <优化前程序目录> <优化后程序目录> 144
python tests/performance.py build --render --presentmon <PresentMon.exe路径>
```

性能脚本生成一万条任务等模拟负载，测试连续操作、查询、移动、窗口悬停及资源用量。PresentMon 需自行安装，仅用于可选帧与 GPU 采样。保持显示设置一致，避免在测量期间操作测试窗口。具体开关以脚本为准。

## 已有证据与本次验证

0.1.9 来源版本的历史记录包含格式检查、严格 Clippy、常规 Rust 测试、两个签名专项测试、桌面 stdio 回归和三节点 TCP/TLS 回环。部分工具通过真实 stdio 验证，其余部分通过直接调用业务逻辑测试。历史性能测量包含一万条任务及短时间窗口资源采样。

私人验收截图、录像、模拟数据库和原始测量文件未纳入公开源码目录。业务源码、资源和锁文件沿用 0.1.9，本次新增实际发行安装包的隔离安装及卸载回归测试，不修改应用业务行为。

本次使用 Rust 1.100.1、Visual Studio 2026、MSVC 14.50.35717 和 Windows SDK 10.0.26100.0，在 Windows x64 完成以下验证。

| 项目 | 本次结果 |
| --- | --- |
| 锁定依赖与全目标编译检查 | `cargo check --all-targets --locked --offline` 通过 |
| 自定义着色器 | 编译通过，保留上游既有 HLSL X3571 警告 |
| 格式与静态检查 | rustfmt 及严格 Clippy `-D warnings` 通过 |
| 常规 Rust 测试 | 63 项通过，0 失败 |
| 开发身份签名专项 | 2 项通过，包含更新续传及安装后桌面与 MCP 桥接 |
| 正式身份 Release 构建 | 四个程序与正式安装包生成成功 |
| 实际正式安装包回归 | 签名、文件内容、固定桥接入口、隔离安装、卸载及资料保留通过 |
| 正式构建桌面 stdio 回归 | 271 次请求通过，87 项工具完成未知字段拒绝检查，75 项工具具有成功响应 |
| 脚本与文档 | PowerShell 语法、Python AST、Markdown 本地链接检查通过 |

桌面 stdio 回归没有覆盖成功路径的工具为 `logs.open_directory`、`workspace.open_directory`、`team.invitation`、`team.invite`、`team.join`、`team.leave`、`team.retry_cleanup`、`team.revoke`、`team.rotate_key`、`updates.acknowledge`、`updates.fetch` 和 `updates.install`。团队与更新的部分底层行为由 Rust 测试覆盖，不能据此视为这些工具的端到端验收。

安装包回归直接调用与安装器共享的安装和卸载实现，在独立临时目录操作，没有写入日常安装位置、卸载登记或开始菜单。安装界面的人工点击和干净系统验证仍属于下方待验收范围。

## 待验收范围

- 干净 Windows 上的新安装、系统登记、开机启动、升级和卸载。
- 真实中文输入法组词、不同缩放比例、混合 DPI 多屏及屏幕断开恢复。
- 实体多机、真实防火墙策略、网络分区、控制消息与批量传输争用。
- 休眠恢复、整夜驻留和资源长期趋势。
- 87 个 MCP 工具的全部成功路径，以及更多异常与并发组合。
- 低占用目标和全面性能对比，已有短时数据不足以认定整体 CPU 或内存全面下降。

## 报告问题

请附 Windows 版本、缩放比例、构建版本、复现步骤和预期行为。优先用空白测试资料复现。提交日志、截图或样例前移除私人任务、路径、邀请码及设备信息。不要上传资料库或凭据。
