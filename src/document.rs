use crate::theme::tr;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Default)]
pub struct Document {
    pub text: String,
    pub path: Option<PathBuf>,
    pub imported: bool,
    pub welcome: bool,
    pub draft: bool,
    pub saved: String,
    // Only keep a second baseline when normalization altered the on-disk bytes.
    disk: Option<Vec<u8>>,
    bom: bool,
    crlf: bool,
}

// Check exact bytes in bounded space, including mixed line endings and BOM.
fn disk_matches(path: &Path, mut expected: &[u8]) -> std::io::Result<bool> {
    let mut file = fs::File::open(path)?;
    if file.metadata()?.len() != expected.len() as u64 {
        return Ok(false);
    }
    let mut chunk = [0; 64 * 1024];
    while !expected.is_empty() {
        let n = chunk.len().min(expected.len());
        file.read_exact(&mut chunk[..n])?;
        if chunk[..n] != expected[..n] {
            return Ok(false);
        }
        expected = &expected[n..];
    }
    Ok(file.read(&mut chunk[..1])? == 0)
}

fn ext(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

// Keep existing drafts and preferences in place. A clean install uses the new brand.
pub fn data_dirs(base: &Path, hidden: bool) -> [PathBuf; 3] {
    let names = if hidden {
        [".tianmark", ".bixiaqing", ".moye"]
    } else {
        ["TianMark", "BiXiaQing", "Moye"]
    };
    names.map(|name| base.join(name))
}
pub fn data_dir(base: &Path, hidden: bool) -> PathBuf {
    let dirs = data_dirs(base, hidden);
    dirs.iter().find(|p| p.is_dir()).unwrap_or(&dirs[0]).clone()
}
fn draft_dirs() -> [PathBuf; 3] {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    data_dirs(&base, false).map(|p| p.join("Drafts"))
}
impl Document {
    pub fn drafts_dir() -> PathBuf {
        data_dir(
            &PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()),
            false,
        )
        .join("Drafts")
    }
    pub fn drafts() -> Vec<PathBuf> {
        let mut paths: Vec<_> = draft_dirs()
            .into_iter()
            .filter_map(|dir| fs::read_dir(dir).ok())
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if ext(&p) != "md" || !e.file_type().ok()?.is_file() {
                    return None;
                }
                Some((e.metadata().ok()?.modified().ok()?, p.canonicalize().ok()?))
            })
            .collect();
        paths.sort_by_key(|a| std::cmp::Reverse(a.0));
        paths.into_iter().take(5).map(|(_, p)| p).collect()
    }
    pub fn auto_save(&mut self) -> Result<(), String> {
        if let Some(p) = self.path.clone().filter(|_| !self.imported) {
            return self.save(&p);
        }
        self.create_draft(&Self::drafts_dir())
            .map_err(|e| format!("{} {e}", tr("无法创建本地草稿", "Could not create draft")))
    }
    fn create_draft(&mut self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::Builder::new()
            .prefix(tr("草稿-", "Draft-"))
            .suffix(".md")
            .tempfile_in(dir)?;
        file.write_all(self.text.as_bytes())?;
        file.as_file().sync_all()?;
        let (_, path) = file.keep()?;
        self.path = Some(path.canonicalize().unwrap_or(path));
        self.draft = true;
        self.imported = false;
        self.welcome = false;
        self.bom = false;
        self.crlf = false;
        self.disk = None;
        self.saved.clone_from(&self.text);
        Ok(())
    }
    pub fn guide() -> Self {
        let text = tr(
            include_str!("../入门指南.md"),
            include_str!("../Getting started.md"),
        )
        .to_string();
        Self {
            text: text.clone(),
            saved: text,
            welcome: true,
            ..Self::default()
        }
    }
    pub fn load(p: &Path) -> Result<Self, String> {
        if !matches!(ext(p).as_str(), "md" | "markdown" | "mdown" | "txt" | "rtf") {
            return Err(tr(
                "支持 Markdown、TXT 和 RTF 文件",
                "Choose a Markdown, TXT or RTF file",
            )
            .into());
        }
        let path = p.canonicalize().map_err(|e| e.to_string())?;
        let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
            return Err(tr(
                "请选择不超过 16 MB 的文档",
                "Select a document of 16 MB or less",
            )
            .into());
        }
        let disk = fs::read(&path).map_err(|e| e.to_string())?;
        let imported = ext(p) == "rtf";
        let bom = !imported && disk.starts_with(b"\xef\xbb\xbf");
        let mut disk = Some(disk);
        let s = if imported {
            crate::rtf::import(disk.as_deref().unwrap())?
        } else if bom {
            std::str::from_utf8(&disk.as_ref().unwrap()[3..])
                .map_err(|_| tr("请使用 UTF-8 编码", "Please use UTF-8"))?
                .to_owned()
        } else {
            String::from_utf8(disk.take().unwrap())
                .map_err(|_| tr("请使用 UTF-8 编码", "Please use UTF-8"))?
        };
        if s.contains('\0') {
            return Err(tr("无法作为文本打开", "Cannot open as text").into());
        }
        let crlf = s.contains("\r\n");
        let text = if crlf {
            let normalized = s.replace("\r\n", "\n");
            if disk.is_none() {
                disk = Some(s.into_bytes())
            }
            normalized
        } else {
            s
        };
        Ok(Self {
            text: text.clone(),
            draft: path.parent().is_some_and(|dir| {
                draft_dirs()
                    .iter()
                    .any(|p| p.canonicalize().as_deref().ok() == Some(dir))
            }),
            saved: text,
            disk: if imported || (!crlf && !bom) {
                None
            } else {
                disk
            },
            imported,
            path: Some(path),
            bom,
            crlf,
            welcome: false,
        })
    }
    pub fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| {
                if self.welcome {
                    tr("入门指南.md", "Getting started.md").into()
                } else {
                    tr("未命名.md", "Untitled.md").into()
                }
            })
    }
    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }
    pub fn save(&mut self, p: &Path) -> Result<(), String> {
        if !matches!(ext(p).as_str(), "md" | "markdown" | "mdown" | "txt") {
            return Err(tr("请另存为 .md 或 .txt 文件", "Save as an .md or .txt file").into());
        }
        let dest = if p.exists() {
            p.canonicalize().map_err(|e| e.to_string())?
        } else {
            p.to_owned()
        };
        if self.path.as_ref() == Some(&dest) {
            if self.imported {
                return Err(tr(
                    "请选择新文件以保留 RTF 原件",
                    "Choose a new file to preserve the original RTF",
                )
                .into());
            }
            let original = self.disk.as_deref().unwrap_or(self.saved.as_bytes());
            if !disk_matches(&dest, original).unwrap_or(false) {
                return Err(tr(
                    "原文件已被移动或修改，请按 Ctrl+Shift+S 另存为新文件",
                    "File moved or modified. Press Ctrl+Shift+S to save a copy.",
                )
                .into());
            }
        }
        let encoded = (self.bom || self.crlf).then(|| {
            let mut out = Vec::with_capacity(
                self.text.len()
                    + 3
                    + if self.crlf {
                        self.text.matches('\n').count()
                    } else {
                        0
                    },
            );
            if self.bom {
                out.extend_from_slice(b"\xef\xbb\xbf");
            }
            if self.crlf {
                for line in self.text.split_inclusive('\n') {
                    if let Some(s) = line.strip_suffix('\n') {
                        out.extend_from_slice(s.as_bytes());
                        out.extend_from_slice(b"\r\n");
                    } else {
                        out.extend_from_slice(line.as_bytes());
                    }
                }
            } else {
                out.extend_from_slice(self.text.as_bytes());
            }
            out
        });
        let data = encoded.as_deref().unwrap_or(self.text.as_bytes());
        let write = || -> std::io::Result<()> {
            let mut temp = NamedTempFile::new_in(dest.parent().unwrap_or(Path::new(".")))?;
            temp.write_all(data)?;
            temp.as_file().sync_all()?;
            temp.persist(&dest)?;
            Ok(())
        };
        if self.path.as_ref() != Some(&dest) {
            crate::media::copy_attached(&self.text, self.path.as_deref(), &dest)
                .map_err(|e| format!("{} {e}", tr("无法复制图片", "Could not copy images")))?;
        }
        write().map_err(|e| format!("{} {e}", tr("保存失败", "Save failed")))?;
        if self.path.as_ref() != Some(&dest) {
            self.draft = false;
        }
        self.disk = encoded;
        self.saved.clone_from(&self.text);
        self.path = Some(dest.canonicalize().unwrap_or(dest));
        self.imported = false;
        self.welcome = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_crlf_same_size_external_change_after_first_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("长文.md");
        let src = format!("\u{feff}{}尾声", "春日读书\r\n".repeat(13000));
        std::fs::write(&path, &src).unwrap();
        let mut doc = Document::load(&path).unwrap();
        doc.text.push('。');
        doc.save(&path).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap() == format!("{src}。"));
        std::fs::write(&path, format!("{src}！")).unwrap();
        doc.text.push('改');
        assert!(doc.save(&path).is_err());
        assert!(std::fs::read_to_string(&path).unwrap() == format!("{src}！"));
    }
    #[test]
    fn preserve_encoding_and_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("中文.md");
        fs::write(&p, "\u{feff}测试\r\n").unwrap();
        let mut d = Document::load(&p).unwrap();
        d.text.push('A');
        d.save(&p).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "\u{feff}测试\r\nA");
        fs::write(&p, "外部修改").unwrap();
        assert!(d.save(&p).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "外部修改");
    }
    #[test]
    fn keep_rtf() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("rich.rtf");
        fs::write(&p, br"{\rtf1 Hello}").unwrap();
        let mut d = Document::load(&p).unwrap();
        assert!(d.save(&p).is_err());
        d.save(&p.with_extension("md")).unwrap();
        assert_eq!(fs::read(&p).unwrap(), br"{\rtf1 Hello}");
    }
    #[test]
    fn local_drafts_preserve_original() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("报告.rtf");
        let source = br"{\rtf1\b Title}";
        fs::write(&p, source).unwrap();
        let mut d = Document::load(&p).unwrap();
        d.text.push_str(" 编辑");
        d.create_draft(&dir.path().join("Drafts")).unwrap();
        let draft = d.path.clone().unwrap();
        assert!(d.draft && !d.imported);
        d.text.push('二');
        d.auto_save().unwrap();
        assert_eq!(fs::read_to_string(&draft).unwrap(), "**Title** 编辑二");
        assert_eq!(fs::read(p).unwrap(), source);
    }

    #[test]
    fn branded_storage_keeps_existing_directories() {
        let tmp = tempfile::tempdir().unwrap();
        for (hidden, old, previous, current) in [
            (false, "Moye", "BiXiaQing", "TianMark"),
            (true, ".moye", ".bixiaqing", ".tianmark"),
        ] {
            assert_eq!(data_dir(tmp.path(), hidden), tmp.path().join(current));
            let old = tmp.path().join(old);
            fs::create_dir(&old).unwrap();
            fs::write(old.join("preferences.ini"), "theme=dark").unwrap();
            assert_eq!(data_dir(tmp.path(), hidden), old);
            assert_eq!(
                fs::read_to_string(old.join("preferences.ini")).unwrap(),
                "theme=dark"
            );
            let previous = tmp.path().join(previous);
            fs::create_dir(&previous).unwrap();
            assert_eq!(data_dir(tmp.path(), hidden), previous);
        }
    }
}
