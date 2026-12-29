# 参与开发 · Contributing

欢迎用中文或英文提交反馈和补丁。先搜索已有议题。在报告中注明 Windows 版本、显示缩放、软件版本及渲染模式，附上能重现问题的最小虚构文档。涉及隐私和安全的事项请看 [安全报告](SECURITY.md)。

## 开发环境

使用 Windows x64、PowerShell 7、稳定版 Rust MSVC、Visual Studio Build Tools 的 C++ 桌面开发组件及 Windows SDK。首次运行需要连接依赖源。项目使用 Cargo.lock 固定依赖。

```powershell
rustup component add rustfmt clippy
cargo run --release --locked
.\build\check.ps1
```

完整检查依次执行 rustfmt、Clippy、发布配置测试、Windows 打包和 SHA-256 计算。依赖齐全时可加 `-Offline`。源码包含图标资源，编译不需要 Node.js。只在修改图标母版后，从根目录执行以下命令，并一同提交生成的资源。

```powershell
npm ci --prefix build --ignore-scripts
node build/icons.cjs
```

## 变更流程

1. 从最新的 main 创建一个短分支，例如 `fix/table-navigation`。一个 PR 解决一个问题。大范围重构可先开议题讨论。
2. 修复缺陷时先构造最小复现。给解析、编辑、保存行为增加自动化测试。所有文件测试使用临时目录。
3. 日常提交可用 `fix(editor): preserve nested emphasis` 或 `docs: explain local drafts`。说明改动原因及用户影响。保留他人的未提交改动。
4. 运行完整检查并在 PR 写出结果。说明未验证的路径。界面变更请附脱敏截图。同步中英文界面、入门指南、README 与 [变更记录](CHANGELOG.md) 中的 Unreleased。
5. 将正常代码审查与发布分开。发布流程见 [发布清单](docs/RELEASING.md)。

## 手工回归

窗口还原问题可以在交互式 Windows 桌面运行 `./build/test-restore.ps1` 复测。脚本单独启动打包版入门指南，在最小化期间将该窗口的还原尺寸设为 24 × 47，检查窗口是否维持最小化并在还原时恢复原尺寸。加 `-Gpu` 检查 GPU 模式，加 `-BackgroundSeconds 60` 延长等待。

用 `cargo test --release --locked platform::minimized_window_autosaves -- --ignored --exact` 单独验证最小化期间的自动保存。该测试需要可交互的桌面和可写的临时目录。

- 文档读写涉及 Markdown、TXT、RTF 导入、本地草稿、中文路径、外部修改冲突和另存。检查自动保存后的文件与重新打开的内容。
- 编辑涉及中文输入法、选择、撤销与恢复、嵌套格式、表格和图片。保留未编辑的原始 Markdown，并验证特殊字符。
- 视觉变更检查两种语言、明暗主题、100% 和 150% 缩放、默认轻量模式和可用时的 Direct3D 11。
- 性能变更用同一份入门指南和窗口尺寸，在发布版默认模式下独立启动三次，记录稳定工作集和峰值。注明 Windows 版本、缩放和文档。普通文档稳定工作集目标为 50 MiB 以内，超出时调查并说明。

## English quick start

Use Windows x64, PowerShell 7, stable Rust MSVC, the C++ build tools and Windows SDK. Run the commands above from the repository root. Start with a focused branch from main, add a regression test, update the relevant guides and Unreleased notes, and run `./build/check.ps1`. Report verification gaps. Use synthetic documents, never private files. Check both languages and themes for UI changes. Report memory measurements with the input, resolution and rendering mode. Read the [code of conduct](CODE_OF_CONDUCT.md) and [security policy](SECURITY.md).
