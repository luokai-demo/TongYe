# 构建、签名与打包

## 准备环境

在 Windows x64 上安装以下工具。

1. Git。
2. Rustup 和 `x86_64-pc-windows-msvc` 工具链。项目记录的原构建版本为 Rust 1.100.1，已在 `rust-toolchain.toml` 中固定，并声明 rustfmt、Clippy 及目标平台。首次使用时 Rustup 可能需要下载对应组件。
3. Visual Studio 或 Build Tools，选择 C++ 桌面开发工作负载和 x64 MSVC 工具。本次使用 Visual Studio 2026 与 MSVC 14.50.35717 构建，原开发记录使用 MSVC v143 14.44.35207。
4. Windows SDK，原版本为 10.0.26100.0。需要头文件、x64 库、资源编译器 `rc.exe` 和着色器编译器 `fxc.exe`。
5. Windows PowerShell 5.1 或 PowerShell 7。Python 3 用于可选的桌面及性能回归。

项目依赖通过 `Cargo.lock` 固定。构建脚本支持系统安装的工具，无需原私人开发环境目录，不修改持久化系统环境变量。

建议从 x64 Native Tools 或 Developer PowerShell 启动。脚本也会通过 `vswhere` 尝试寻找带 C++ 工具的 Visual Studio。未注册的安装可以显式传入目录。

```powershell
.\构建.ps1 -VsInstallPath 'C:\Program Files\Microsoft Visual Studio\2022\Community' -Check
```

该路径是常见安装示例，请按自己的安装位置调整。若 SDK 的 fxc 未被发现，可以在当前终端设置 `GPUI_FXC_PATH` 后重新运行。

## 常用命令

```powershell
# Release 构建和开发签名安装包
.\构建.ps1

# 格式、严格 Clippy、常规测试、开发签名专项测试和构建
.\构建.ps1 -Check

# 开发构建，并在成功后打开桌面
.\构建.ps1 -DebugBuild -Run

# 依赖齐备后完全离线构建
.\构建.ps1 -Offline -Check
```

默认最多使用 4 个并行构建任务，可通过 `-Jobs` 调整。首次构建需要下载依赖，后续复用 Cargo 缓存。脚本优先使用 `CARGO_TARGET_DIR`，未设置时读取 Cargo 配置中的构建目录，Cargo 无其他配置时使用项目下的 `target/`。生成的程序和安装包位于 `build/`。编译前应退出正在使用该输出目录的程序。

## 着色器

`shaders/compile.ps1` 校验 Cargo 缓存中 `gpui_renderer_d3d11` 0.3.0 的着色器源码摘要，在项目构建目录中生成圆角扩展及编译结果，通过 `GPUI_SHADERS_DIR` 交给 GPUI。共享 Cargo 源码保持原样。

升级 GPUI 时需要重新核对接口与源码摘要。直接调用 Cargo 而未设置 `GPUI_SHADERS_DIR` 会使用 GPUI 默认圆角，不能代替界面验收。

## 签名身份

未指定 `-SigningKey` 时，脚本通过 `TongyePack keygen` 生成 `.local/dev-signing.pk8`。它只属于当前开发者，脚本不会复制历史发行密钥。保留该文件可保持本机开发包的签名身份。删除后重建会获得不同身份。

正式打包时，由维护者自行保管发行私钥并传入路径。

```powershell
.\构建.ps1 -Check -SigningKey 'C:\TongYeKeys\release.pk8'
```

上面的密钥路径为示例，文件需要事先存在。可在完成首次开发构建后，使用 `build/TongyePack.exe keygen <新文件路径>` 创建新身份。不要将私钥或包含它的历史提交到公开仓库。

显式指定发行密钥时，`-Check` 执行常规测试，签名专项测试留给默认开发身份，避免把发行私钥用于测试。脚本先构建打包工具，再将对应公钥注入本轮完整构建，随后打包并校验。

同一安装的更新要求签名身份相同且版本更高。新开发签名不能直接覆盖使用其他签名的已有安装。测试新身份应选独立目录。项目签名不等同于 Windows Authenticode，当前流程不提供 Windows 代码签名。

## 本次整理的验证范围

实际构建与测试结果统一记录在[测试说明](testing.md)，避免多处重复维护验收结论。

## 生成公开发行材料

首次建立正式身份时，在仓库外创建永久保管的密钥目录，然后生成新密钥。命令中的路径仅为示例，密钥文件必须尚不存在。

```powershell
.\build\TongyePack.exe keygen 'D:\TongYeKeys\release.pk8'
.\scripts\release.ps1 -SigningKey 'D:\TongYeKeys\release.pk8' -Check
```

发布脚本构建正式安装包，汇集中文说明、项目许可证、第三方许可证、MPL 对应源码及 SHA-256 清单，输出至 `dist/TongYe-<版本>-windows-x64/`。离线缓存齐备后可以追加 `-Offline`。脚本拒绝仓库内的发行密钥，也不会自动覆盖已有发布材料目录。

正式私钥需要离线备份并限制访问，丢失后无法继续同身份更新。公钥可以随 Release 分发。开发密钥和正式密钥应分开保管，正式密钥不参与签名专项测试。

如需 Windows 显示受信任发布者，还需自行取得可用的 Authenticode 证书或配置可信签名服务。本项目内部发行签名不能提供 Windows 证书信任。
