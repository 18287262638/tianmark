<img src="assets/tianmark.svg" alt="" width="72">

# TianMark

[简体中文](README.md) · [Getting started](Getting%20started.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

**Open to read. Click to edit.** TianMark is a local WYSIWYG Markdown editor for Windows x64, written in Rust. It uses a comfortable line length and spacing for Chinese text. Work directly on local files without an import step, library or account.

## Run

Download `TianMark-v0.9.2-windows-x64-portable.zip` from [**Releases**](https://github.com/TianChengDev/tianmark/releases/tag/v0.9.2) on GitHub. Extract the folder and run `TianMark.exe`. The SHA-256 checksum is provided alongside the ZIP.

The muted **Start writing…** hint disappears as soon as IME composition starts. Common color emoji in headings, text, the outline and tables use Segoe UI Emoji on Windows. Some multi-character sequences may render separately.

Open the portable executable. Press Ctrl+O or drag in a file. Page through the document with Space, Page Down or Page Up. Click any sentence to edit it in place. The toolbar and menu stay hidden until you move the pointer to the top edge. Use **…** for settings, read-only mode (Ctrl+4), split view (Ctrl+2) or source (Ctrl+3). Press Ctrl+1 to return to the document. Press Ctrl+, to preview settings, then save or cancel.

Press Ctrl+Shift+B to show the outline. Drag the divider to resize it. Text reflows as you drag. To keep the width after restarting, press Ctrl+, and choose **Save**.

Right-click the document to find selected text, format text or paragraphs, insert content, or use the clipboard. Press Esc to close the menu. The source editor offers selection, search and clipboard actions. **Paste as plain text** ignores clipboard images and keeps tabular text in a single cell. Markdown syntax still applies.

Highlights use `<mark>` in yellow, green, blue or pink. **Comment** uses `%%…%%` and keeps the note visible in muted text. Other readers may display these extensions differently.

In **General**, choose a theme, language and which toolbars to keep visible. In **Text & cursor**, adjust the font size and column width or turn off blinking for a steady caret. **About** shows the local version and storage details.

In the formatted editor and table cells, the IME preview temporarily replaces the selection and surrounding text flows around it. The candidate window aligns with the start of the preview. Cancel to restore the original text and selection, or confirm a candidate and undo it in one step.

Drag in either direction or use Shift with arrow keys to extend selections. Hold the pointer near the top or bottom edge while selecting to scroll. Move farther out to speed up, then move back inside or release to stop. Long documents join adjacent sections up to 48 KiB of UTF-8 Markdown per combined section. Work in smaller selections beyond this limit.

Use arrow keys at a cell boundary to move to a neighboring cell. Paste rectangular tab-separated data to overwrite cells starting at the current cell and expand the table as needed. Ctrl+Z undoes the paste. Irregular rows or an intersecting merge fall back to single-cell text.

Use Ctrl+Home, Ctrl+End or the outline to navigate while reading. Click to start typing. The formatted view draws horizontal rules and improves wrapping for common Chinese punctuation without adding line breaks to the file.

To add the current executable to **Open with**, run the second command below or choose **… → Windows defaults…**. The menu also opens Windows Settings. Only Windows can confirm your default choice for double-clicking .md, .markdown or .mdown files. Register again after moving the executable. If Windows denies registration, use **Open with → Choose another app**, browse to TianMark.exe and choose **Just once** to keep the existing default.

~~~powershell
.\dist\TianMark.exe ".\Getting started.md"
.\dist\TianMark.exe --register
~~~

Files over 48 KiB are laid out in sections around the viewport. Ctrl+Home and Ctrl+End jump to either end. Find searches the underlying Markdown. Dragging can join adjacent sections up to a total of 48 KiB. Select All applies to the current section. Very long paragraphs, tables or code blocks may break across sections. The input limit is 16 MiB.

The default renderer uses software rasterization and GDI. Pass `--gpu` to request Direct3D 11. Memory use depends on display resolution, document size and images.

## LaTeX math

Type `$$` on an empty line and press Enter to complete the block. Type `$E=mc^2$` or press **Ctrl+M** for inline math. Use **Ctrl+Shift+M** to insert a display equation after the current paragraph. The same actions are available under **Text format → Inline math** and **Insert → Math block** in the context menu.

~~~markdown
$$
x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
$$
~~~

Click a formula to edit its LaTeX in place. Press **Enter** or **Esc**, or click elsewhere, to render again. Use **Shift+Enter** for a new line inside a block. Edits autosave. Esc keeps your changes and Ctrl+Z undoes them.

RaTeX and bundled KaTeX fonts typeset fractions, roots, scripts, sums, integrals, matrices and aligned equations offline. Command support depends on RaTeX. Incomplete syntax, formulas over 4096 UTF-8 bytes or oversized layouts fall back to editable text. Find shows formula text for matching.

## Files and privacy

- Click a web link in a paragraph or table to open it in your default browser. Hover to preview the URL. Drag to select text without opening the link. Markdown links and plain HTTP or HTTPS URLs work in formatted views. Source view remains editable.
If restoring from the taskbar leaves a tiny window, TianMark recovers its last normal size for this session. Autosave continues while minimized.

Settings are saved first to `%LOCALAPPDATA%\TianMark\preferences.ini`, then to `%USERPROFILE%\.tianmark\preferences.ini` if needed. Only if both fail does the app save `TianMark.preferences.ini` beside the executable. This portable file contains only appearance, language, layout and caret preferences. On startup the newest valid copy wins, with ties resolved in the order above. If saving fails everywhere, hover over the message for paths and error details, then retry or cancel.

When upgrading from BiXiaQing or Moye, TianMark reads existing settings and drafts in place. Keep any legacy `BiXiaQing.preferences.ini` beside the new executable. No files are moved. New installations use TianMark directories.

- Formatted views hide standalone empty anchors such as `<a id="chapter"></a>` or `<a name="chapter"></a>` and one following blank line. Press Ctrl+3 to see the original markup. Code examples and links with text remain visible.
- Markdown and UTF-8 text files are saved in place after about 800 ms of inactivity. External edits trigger conflict handling. New notes and RTF imports go to local drafts. RTF conversion preserves basic text formatting only.
- Remote images stay offline until you click **Load images from** beside a standalone HTTPS image. Only visible images on that exact host are requested for the open document. The server receives your IP and the requested image path and query. Only allow hosts you trust. Switching or reopening documents resets permission. Previews stay in memory without changing Markdown. Direct PNG and JPEG responses up to 8 MiB are supported. Redirects are blocked. Click to retry a failed request.
- Keep the adjacent `tianmark-images` folder with your document, along with any legacy `bixiaqing-images` or `moye-images` folder it references. Images are local PNG or JPEG files. Long documents reuse thumbnail space as you scroll. A single layout with too many images may still exceed the cache limit.
- Table merges use HTML comments. Other Markdown applications may show ordinary cells. Splitting retains the combined content in the top-left cell. Undo restores the previous arrangement.

## Build and verify

Use Windows x64, PowerShell 7, stable Rust MSVC, Visual Studio C++ build tools and Windows SDK. Run these commands in the repository root. Initial dependency downloads need network access.

```powershell
rustup component add rustfmt clippy
.\build\check.ps1
```

The script checks formatting, runs Clippy and tests, then builds `dist\TianMark.exe` and prints a SHA-256 hash. Use `-Offline` once dependencies are cached. See [Contributing](CONTRIBUTING.md) for manual checks and icon regeneration.

## Community and licensing

Read the [code of conduct](CODE_OF_CONDUCT.md) and [security policy](SECURITY.md). Use the issue forms for reproducible bugs and feature requests. TianMark is licensed under the [MIT License](LICENSE). Third-party libraries and fonts retain their respective licenses.
