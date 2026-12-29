use crate::theme::tr;
use pulldown_cmark::{Event, Parser, Tag};
use std::{
    fs,
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
pub fn encode(img: arboard::ImageData<'_>) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    if img.width > 8192 || img.height > 8192 || img.width * img.height > 20_000_000 {
        return Err(tr(
            "剪贴板图片太大，请先缩小图片",
            "Clipboard image too large. Resize it first.",
        )
        .into());
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            &img.bytes,
            img.width as u32,
            img.height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(png)
}

pub fn supported(p: &Path) -> bool {
    p.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
}
const IMAGE_DIR: &str = "tianmark-images";
const MANAGED_DIRS: [&str; 3] = [IMAGE_DIR, "bixiaqing-images", "moye-images"];

fn folder(doc: &Path, directory: &str) -> io::Result<PathBuf> {
    let dir = doc
        .parent()
        .ok_or(io::ErrorKind::InvalidInput)?
        .join(directory);
    if !dir.exists() {
        fs::create_dir(&dir)?;
    }
    let info = dir.symlink_metadata()?;
    if info.file_attributes() & 0x400 != 0 || !info.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(dir)
}
pub fn load(p: &Path) -> Result<Vec<u8>, String> {
    let meta = p.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return Err(tr(
            "请选择不超过 16 MiB 的 PNG 或 JPEG 图片",
            "Choose a PNG or JPEG of 16 MiB or less",
        )
        .into());
    }
    fs::read(p).map_err(|e| e.to_string())
}
pub fn attach(doc: &Path, data: &[u8]) -> Result<String, String> {
    let suffix = match image::guess_format(data) {
        Ok(image::ImageFormat::Png) => ".png",
        Ok(image::ImageFormat::Jpeg) => ".jpg",
        _ => return Err(tr("请使用 PNG 或 JPEG 图片", "Choose a PNG or JPEG").into()),
    };
    let (w, h) = image::ImageReader::new(io::Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_dimensions()
        .map_err(|e| e.to_string())?;
    if w > 8192
        || h > 8192
        || u64::from(w) * u64::from(h) > 20_000_000
        || data.len() > 16 * 1024 * 1024
    {
        return Err(tr(
            "图片太大，请先缩小图片",
            "Image too large. Resize it first.",
        )
        .into());
    }
    let dir = folder(doc, IMAGE_DIR).map_err(|e| e.to_string())?;
    let mut f = tempfile::Builder::new()
        .prefix("img-")
        .suffix(suffix)
        .rand_bytes(12)
        .tempfile_in(dir)
        .map_err(|e| e.to_string())?;
    f.write_all(data).map_err(|e| e.to_string())?;
    let (_, path) = f.keep().map_err(|e| e.to_string())?;
    Ok(format!(
        "![{}]({IMAGE_DIR}/{})",
        tr("图片", "Image"),
        path.file_name().unwrap().to_string_lossy()
    ))
}
pub fn copy_attached(text: &str, old: Option<&Path>, dest: &Path) -> io::Result<()> {
    let Some(old) = old else { return Ok(()) };
    if old.parent() == dest.parent() {
        return Ok(());
    }
    for ev in Parser::new(text) {
        let Event::Start(Tag::Image { dest_url, .. }) = ev else {
            continue;
        };
        let Some((directory, name)) = dest_url.split_once('/') else {
            continue;
        };
        if !MANAGED_DIRS.contains(&directory) {
            continue;
        };
        if !name.starts_with("img-")
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            || !supported(Path::new(name))
        {
            continue;
        }
        let Some(root) = old.parent() else { continue };
        let parent = root.join(directory);
        let src = parent.join(name);
        if !src.exists()
            || parent.symlink_metadata()?.file_attributes() & 0x400 != 0
            || src.symlink_metadata()?.file_attributes() & 0x400 != 0
            || src.metadata()?.len() > 16 * 1024 * 1024
        {
            continue;
        }
        let out = folder(dest, directory)?.join(name);
        if out.exists() {
            if out.symlink_metadata()?.file_attributes() & 0x400 != 0
                || src.metadata()?.len() != out.metadata()?.len()
                || fs::read(&out)? != fs::read(&src)?
            {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
        } else {
            let mut tmp = tempfile::NamedTempFile::new_in(out.parent().unwrap())?;
            io::copy(&mut fs::File::open(src)?, &mut tmp)?;
            tmp.persist_noclobber(out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn save_as_preserves_legacy_and_new_images() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let doc = src.path().join("old.md");
        let mut text = String::new();
        for dir in MANAGED_DIRS {
            fs::create_dir(src.path().join(dir)).unwrap();
            fs::write(src.path().join(dir).join("img-a.png"), dir).unwrap();
            text.push_str(&format!("![image]({dir}/img-a.png)\n\n"));
        }
        copy_attached(&text, Some(&doc), &dst.path().join("new.md")).unwrap();
        for dir in MANAGED_DIRS {
            assert_eq!(
                fs::read_to_string(dst.path().join(dir).join("img-a.png")).unwrap(),
                dir
            );
        }
    }
}
