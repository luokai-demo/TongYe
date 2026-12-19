# 依赖与资源授权说明

Rust 依赖的准确版本、来源及摘要见 [Cargo.lock](Cargo.lock)，直接依赖声明见 [Cargo.toml](Cargo.toml)。第三方依赖继续受各自许可证约束，项目许可证不覆盖它们。

主要依赖包括 GPUI Kit / GPUI、rusqlite / SQLite、Automerge、ring、rustls、rcgen、windows-rs、image、calamine、csv、zip、serde 和 quick-xml。

`shaders/compile.ps1` 从开发者的 Cargo 缓存读取 GPUI D3D11 着色器，并在构建目录中应用 `shaders/corners.hlsl` 的扩展。分发生成的程序时，需要核对 GPUI 及相关依赖的许可和声明要求。

`assets/` 中保留同页的 SVG 图标、ICO 与 Windows 资源脚本，供程序构建使用。本次未引入新的字体、图库、截图或外部媒体。原项目未附完整的第三方许可清单，也没有单独提供品牌素材授权声明。

项目自身采用 Apache-2.0。发布脚本根据锁定依赖的 Cargo metadata 汇集许可证、版权声明、README、清单及依赖列表，随发行材料提供 `TongYe-<版本>-third-party.zip`。该范围包含构建、测试及部分条件依赖，可能多于最终安装包实际链接的内容。

特别保留 `gpui-kit-assets` 提供的 `LICENSE-LUCIDE`，图标遵循其中的 ISC 条款。`ring` 的许可材料包含 BoringSSL 和其他代码声明。SQLite 使用 bundled 构建，其上游为公有领域。

`option-ext` 0.2.0 使用 MPL-2.0，发行材料同时提供未修改的对应源码压缩包及原许可证。其他依赖按各自单一或多选许可证声明处理，本项目的许可证不会改变其条款。

部分 Apache-2.0 组件仅在 Cargo 清单声明许可证，材料中保留该声明并提供 Apache-2.0 原文。自动收集有助于保留上游材料，不能替代对全部嵌入资源和再分发要求的法律审查。后续依赖变更时应重新生成并核对。
