# 变更记录 · Changelog

版本按新到旧排列。历史条目记录本地构建，GitHub 上的正式发布以 Releases 为准。

## Unreleased

## 0.9.2 — 2026-12-31

### Fixed

- 修复滚动后中文输入法候选框跑到窗口左上角的问题。正文和表格内的候选框对齐拼音开头，拼音随正文换行，不再遮住后面的文字或露出原选区。
- Fixed the IME candidate window jumping to the upper-left corner after scrolling. In formatted text and tables, candidates align with the start of the inline preview. The preview wraps with the text and temporarily replaces the selection.

## 0.9.1 — 2026-12-31

### Fixed

- 拖选到正文上沿或下沿时自动滚动，移回中间、松手或切换窗口时停止。向上拖选时不再弹出隐藏的工具栏。只读视图跨屏复制保留已滚出视野的段落。
- Text selections scroll at either edge and stop when the pointer returns to the middle, the button is released or the window loses focus. Upward drags keep the toolbar hidden. Read-only selections retain offscreen paragraphs when copied.

### Changed

- 中英文 README 中的下载链接已更新为 `TianChengDev/tianmark` 下的发布地址。
- Updated the download links in both READMEs to point to releases under `TianChengDev/tianmark`.

## 0.9.0 — 2026-12-29

### Added

- 使用 RaTeX 和内置 KaTeX 字体离线排版行内公式和独立公式块。单击原位编辑，按 Enter 或点击别处重新渲染。新增 Ctrl+M 和 Ctrl+Shift+M。
- Render inline and display LaTeX offline with RaTeX and bundled KaTeX fonts. Click to edit in place and press Enter or click away to render again. Added Ctrl+M and Ctrl+Shift+M.

- 在正文中右键查找、设置文本和段落格式、插入内容或操作剪贴板。支持四色高亮、数学标记、行内注释、清除格式和纯文本粘贴。
- Right-click in the formatted editor to find, format, insert or use the clipboard. Includes four highlight colors, inline math and comment markers, clear formatting and plain-text paste.

- 单击排版视图中的 Markdown 网页链接和纯网址，用默认浏览器打开。悬停显示目标地址。
- Open Markdown web links and bare HTTP(S) URLs from formatted views in the default browser. Hover to preview the destination.

- 默认离线。点击站点名称所在按钮后，可在本次打开的文档中按需预览同站 HTTPS 图片。支持常见 Windows 彩色表情。
- Load visible HTTPS images only after a click, scoped to the exact host and open document. Render common Windows color emoji.

- 可拖动大纲与正文之间的分隔线。保存设置后，重新启动仍沿用当前宽度。
- Drag the outline divider to resize the sidebar. Save settings to keep the width on restart.

- 表格支持方向键跨格、粘贴矩形制表符数据和整次撤销。表格操作栏在顶部显示，焦点变化时保持正文位置。
- Navigate between cells with arrow keys, paste tab-separated ranges and undo them in one step. Show table controls in the header without shifting the document.

- 「排版与光标」支持三种正文宽度和常亮光标，设置可预览、保存或取消。
- Choose a narrow, standard or wide reading column and a steady or blinking caret in Text & cursor.

### Changed

- 笔下轻更名为 TianMark，仓库名为 `tianmark`，采用 T 形书签图标。沿用历史设置、草稿和图片路径。新插入的图片保存在 `tianmark-images`。
- Rename BiXiaQing to TianMark, use the `tianmark` repository name and introduce the T bookmark icon. Keep legacy settings, drafts and image references. New images use `tianmark-images`.

- 默认隐藏顶部操作和菜单，移到窗口上沿时展开。更新明暗配色、设置页、表格和光标。阅读时使用大纲或 Ctrl+Home、Ctrl+End 跳转不会进入编辑状态。
- Hide top controls until the pointer reaches the upper edge. Refresh both themes, settings, tables and the caret. Keep reading focus on outline and document jumps.
- 改进中文标点换行和 Markdown 分隔线显示。缓存可见段落的排版，用分段高度索引定位长文。
- Improve Chinese punctuation wrapping and render Markdown rules. Reuse visible text layouts and index section heights when scrolling long documents.

### Fixed

- 正文、标题和表格的选区上下留白更均衡，光标与输入法预编辑位置同步对齐。
- Center text within selection highlights in paragraphs, headings and tables. Align the caret and IME composition with the same baseline.

- 修复分隔线、表情变体符显示方框和浅色背景下透明边缘偏色的问题。空白页改用浅灰色提示，首行光标与正文对齐，预编辑时隐藏提示。
- Remove missing-glyph boxes on horizontal rules and emoji selectors. Prevent bright translucent edges from wrapping color channels. Align the empty caret with the first glyph and hide the muted hint during IME composition.

- 在缩放后的桌面上，首次启动和任务栏还原都为标题栏和任务栏预留空间。
- Fit the initial window and restored window to the same desktop work area at high DPI.
- 按文字基线和字体高度定位光标及输入法预编辑文字，修复中文行尾光标偏低的问题。
- Align the caret and IME preview with the rendered font instead of the full row height, including at Chinese soft wraps.

- 正文和表格的中文预编辑不再进入文档与撤销记录。保留折行位置的光标方向，支持正反向跨相邻长文分段选中和格式化。复用未变化的表格排版。
- Keep IME composition out of the document and history. Preserve caret affinity at soft wraps, allow forward and reverse selections across adjacent sections, and reuse unchanged table layouts.

- 修复电子书中的空锚点和多余空行出现在正文的问题。滚动长文时，后续插图可复用旧章节的缩略图缓存空间。
- Hide standalone empty HTML anchors and their separator lines in formatted views. Reuse thumbnail space from earlier sections when scrolling through illustrated documents.

- 设置在两个用户目录都无法写入时，会尝试保存到程序旁的 BiXiaQing.preferences.ini。全部失败时可悬停查看各位置的失败步骤和原因。
- Fall back to BiXiaQing.preferences.ini beside the executable if both user locations are unwritable. Hover over the error to see each failed step and path.

- 修复从任务栏还原后只剩小边框、正文无法显示的问题。窗口最小化时仍按原定时间自动保存。
- Restore the last usable window size if Windows returns an empty or tiny client area. Keep autosave running while minimized.

### Added

- 增加当前用户的 Windows「打开方式」注册入口，支持带空格的中文路径，保留默认应用。
- Add per-user Windows Open with registration for Markdown files, preserving current defaults.

- 采用 MIT 许可证，随便携版提供 LICENSE。
- 增加 Windows 统一检查脚本、GitHub Actions、依赖更新配置和中英文贡献模板。

### Changed

- 默认打开排版好的正文，点字直接编辑。常用操作移到窗口上沿，源码、分栏和只读移入「…」。调整中文行宽和行距。
- 长文按视口分段排版，按需加载大纲、预览和草稿。增加长文查找、跳转和跨分区撤销测试。
- Open directly into formatted text with click-to-edit, tuned Chinese typography and a hidden toolbar. Move secondary views into the menu.
- Lay out long documents in sections near the viewport. Load previews, outlines and draft lists on demand.

- 本地构建 0.4.2 更名为笔下轻（BiXiaQing），统一程序标题、设置、入门指南、图标资源和打包文件名。沿用已有配置与草稿目录，另存文档时兼容新旧图片路径。
- 整理编辑器的绘制参数和图形处理逻辑，统一代码格式及静态检查。
- 图标生成依赖改用仓库内的锁文件。标准构建可使用系统 Rust 工具链。

## 0.4.1 — 2026-12-14

- 设置增加实时预览、保存和取消。首选路径不可写时，可尝试备用路径。
- 设置失败可在窗口内重试，正文自动保存独立工作。

## 0.4.0 — 2026-12-14

- 支持跨段格式、表格单元格换行、合并与拆分。
- 增加中英文界面、明暗主题和极简顶栏。

## 0.3.0 — 2026-12-13

- 增加轻量渲染、内置文件选择器、本地自动保存和写作模式的图片及表格操作。
