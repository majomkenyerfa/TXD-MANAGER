//! Folder tools: export every TXD to PNG, convert them, or build TXDs from images.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::txd::{ImageRgba, PixelFormat, Texture, Txd, SA_VERSION_STAMP};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportLayout {
    Flat,
    Prefixed,
    Folders,
}

pub struct BatchReport {
    pub lines: Vec<String>,
    pub summary: String,
}

pub fn mass_export(input: &Path, output: &Path, layout: ExportLayout) -> BatchReport {
    let files = collect_files(input, is_txd);
    let mut lines = Vec::new();
    let mut written = 0usize;
    let mut failed = 0usize;
    let mut used = HashSet::new();
    if files.is_empty() {
        return BatchReport {
            summary: format!("No TXD files in {}", input.display()),
            lines,
        };
    }
    for path in files {
        let rel = rel_parent(input, &path);
        let stem = path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("txd");
        match std::fs::read(&path).and_then(|bytes| {
            Txd::load(&bytes).map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))
        }) {
            Ok(doc) => {
                let mut count = 0usize;
                for texture in &doc.textures {
                    match texture.decode_mip(0) {
                        Ok(image) => {
                            let name = safe_stem(&texture.name);
                            let dest = match layout {
                                ExportLayout::Flat => output.join(&rel).join(format!("{name}.png")),
                                ExportLayout::Prefixed => {
                                    output.join(&rel).join(format!("{stem}_{name}.png"))
                                }
                                ExportLayout::Folders => {
                                    output.join(&rel).join(stem).join(format!("{name}.png"))
                                }
                            };
                            let dest = unique_path(dest, &mut used);
                            if let Some(parent) = dest.parent() {
                                if let Err(err) = std::fs::create_dir_all(parent) {
                                    lines.push(format!("error: {}: {err}", dest.display()));
                                    failed += 1;
                                    continue;
                                }
                            }
                            match image.save_png(&dest) {
                                Ok(()) => {
                                    written += 1;
                                    count += 1;
                                }
                                Err(err) => {
                                    lines.push(format!("error: {}: {err}", dest.display()));
                                    failed += 1;
                                }
                            }
                        }
                        Err(err) => {
                            lines.push(format!(
                                "error: {} / {}: {err}",
                                path.display(),
                                texture.name
                            ));
                            failed += 1;
                        }
                    }
                }
                lines.push(format!("{count} png from {}", path.display()));
            }
            Err(err) => {
                lines.push(format!("error: {}: {err}", path.display()));
                failed += 1;
            }
        }
    }
    BatchReport {
        summary: format!("Exported {written} PNG files · {failed} failed"),
        lines,
    }
}

pub fn mass_convert(
    input: &Path,
    output: &Path,
    format: PixelFormat,
    mipmaps: bool,
    platform: Option<u32>,
) -> BatchReport {
    let files = collect_files(input, is_txd);
    let mut lines = Vec::new();
    let mut written = 0usize;
    let mut failed = 0usize;
    if files.is_empty() {
        return BatchReport {
            summary: format!("No TXD files in {}", input.display()),
            lines,
        };
    }
    for path in files {
        let rel = match path.strip_prefix(input) {
            Ok(rel) => rel.to_path_buf(),
            Err(_) => PathBuf::from(path.file_name().unwrap_or_default()),
        };
        let dest = output.join(&rel);
        let loaded = std::fs::read(&path).ok().and_then(|bytes| Txd::load(&bytes).ok());
        let Some(mut doc) = loaded else {
            lines.push(format!("error: could not read {}", path.display()));
            failed += 1;
            continue;
        };
        let mut converted = 0usize;
        for texture in &mut doc.textures {
            if let Some(platform) = platform {
                texture.platform = platform;
            }
            let image = match texture.decode_mip(0) {
                Ok(image) => image,
                Err(err) => {
                    lines.push(format!("error: {} / {}: {err}", path.display(), texture.name));
                    failed += 1;
                    continue;
                }
            };
            if let Err(err) = texture.reencode(image, format, mipmaps) {
                lines.push(format!("error: {} / {}: {err}", path.display(), texture.name));
                failed += 1;
                continue;
            }
            converted += 1;
        }
        if converted == 0 {
            lines.push(format!("skipped {} — nothing could be converted", path.display()));
            continue;
        }
        if let Some(parent) = dest.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                lines.push(format!("error: {}: {err}", dest.display()));
                failed += 1;
                continue;
            }
        }
        match doc.save().and_then(|bytes| std::fs::write(&dest, bytes).map_err(|err| err.to_string())) {
            Ok(()) => {
                written += 1;
                lines.push(format!(
                    "converted {converted} in {} → {}",
                    path.display(),
                    dest.display()
                ));
            }
            Err(err) => {
                lines.push(format!("error: {}: {err}", dest.display()));
                failed += 1;
            }
        }
    }
    BatchReport {
        summary: format!(
            "Converted {written} TXD files to {} · {failed} failed",
            format.label()
        ),
        lines,
    }
}

pub fn mass_build(
    input: &Path,
    output: &Path,
    format: PixelFormat,
    mipmaps: bool,
    platform: u32,
) -> BatchReport {
    let dirs = collect_dirs(input);
    let mut lines = Vec::new();
    let mut written = 0usize;
    let mut failed = 0usize;
    let root_name = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("textures");
    for dir in dirs {
        let images = match std::fs::read_dir(&dir) {
            Ok(entries) => entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file() && is_image(path))
                .collect::<Vec<_>>(),
            Err(err) => {
                lines.push(format!("error: {}: {err}", dir.display()));
                failed += 1;
                continue;
            }
        };
        if images.is_empty() {
            continue;
        }
        let dest = if dir == input {
            output.join(format!("{root_name}.txd"))
        } else {
            let rel = dir.strip_prefix(input).unwrap_or(Path::new("folder"));
            output.join(rel).with_extension("txd")
        };
        let mut doc = Txd::empty();
        doc.version = SA_VERSION_STAMP;
        let mut names = Vec::new();
        for image_path in images {
            let image = match ImageRgba::from_path(&image_path) {
                Ok(image) => image,
                Err(err) => {
                    lines.push(format!("error: {}: {err}", image_path.display()));
                    failed += 1;
                    continue;
                }
            };
            let stem = image_path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("texture");
            let name = unique_name(&names, &safe_stem(stem));
            names.push(name.clone());
            let mut texture = Texture {
                name,
                mask_name: String::new(),
                name_dirty: true,
                mask_dirty: false,
                pixels_dirty: true,
                version: SA_VERSION_STAMP,
                platform,
                extension: Vec::new(),
                raw_body: None,
                parsed: None,
            };
            if let Err(err) = texture.reencode(image, format, mipmaps) {
                lines.push(format!("error: {}: {err}", image_path.display()));
                failed += 1;
                continue;
            }
            doc.textures.push(texture);
        }
        if doc.textures.is_empty() {
            continue;
        }
        if let Some(parent) = dest.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                lines.push(format!("error: {}: {err}", dest.display()));
                failed += 1;
                continue;
            }
        }
        match doc.save().and_then(|bytes| std::fs::write(&dest, bytes).map_err(|err| err.to_string())) {
            Ok(()) => {
                let count = doc.textures.len();
                written += 1;
                lines.push(format!("{count} textures → {}", dest.display()));
            }
            Err(err) => {
                lines.push(format!("error: {}: {err}", dest.display()));
                failed += 1;
            }
        }
    }
    if written == 0 && failed == 0 {
        lines.push(format!("No PNG or JPEG files in {}", input.display()));
    }
    BatchReport {
        summary: format!("Built {written} TXD files · {failed} failed"),
        lines,
    }
}

fn collect_files(root: &Path, pred: fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(root, &mut out, pred);
    out.sort();
    out
}

fn collect_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.push(path.clone());
                walk(&path, out);
            }
        }
    }
    walk(root, &mut out);
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, pred: fn(&Path) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out, pred);
        } else if pred(&path) {
            out.push(path);
        }
    }
}

fn is_txd(path: &Path) -> bool {
    ext_is(path, &["txd"])
}

fn is_image(path: &Path) -> bool {
    ext_is(path, &["png", "jpg", "jpeg"])
}

fn ext_is(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| exts.iter().any(|candidate| ext.eq_ignore_ascii_case(candidate)))
}

fn rel_parent(root: &Path, file: &Path) -> PathBuf {
    file.parent()
        .and_then(|parent| parent.strip_prefix(root).ok())
        .unwrap_or(Path::new(""))
        .to_path_buf()
}

fn safe_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    let trimmed = if trimmed.is_empty() { "texture" } else { trimmed };
    trimmed.chars().take(31).collect()
}

fn unique_name(used: &[String], base: &str) -> String {
    if !used.iter().any(|name| name == base) {
        return base.to_string();
    }
    for n in 2..10_000 {
        let suffix = format!("_{n}");
        let keep = 31usize.saturating_sub(suffix.len());
        let candidate = format!("{}{suffix}", &base[..base.len().min(keep)]);
        if !used.iter().any(|name| name == &candidate) {
            return candidate;
        }
    }
    base.to_string()
}

fn unique_path(path: PathBuf, used: &mut HashSet<PathBuf>) -> PathBuf {
    if used.insert(path.clone()) && !path.exists() {
        return path;
    }
    let stem = path.file_stem().and_then(|name| name.to_str()).unwrap_or("image");
    let ext = path.extension().and_then(|name| name.to_str()).unwrap_or("png");
    let parent = path.parent().unwrap_or(Path::new(""));
    for n in 2..10_000 {
        let candidate = parent.join(format!("{stem}_{n}.{ext}"));
        if used.insert(candidate.clone()) && !candidate.exists() {
            return candidate;
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_export_and_convert_a_folder() {
        let root = std::env::temp_dir().join(format!("txd-manager-batch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let images = root.join("in").join("signs");
        let built = root.join("built");
        let exported = root.join("exported");
        let converted = root.join("converted");
        std::fs::create_dir_all(&images).unwrap();
        ImageRgba {
            width: 2,
            height: 2,
            pixels: [255, 0, 0, 255].repeat(4),
        }
        .save_png(&images.join("arrow.png"))
        .unwrap();

        let build = mass_build(&root.join("in"), &built, PixelFormat::Bgra8888, false, 9);
        assert_eq!(build.summary, "Built 1 TXD files · 0 failed");
        let txd_path = built.join("signs.txd");
        let doc = Txd::load(&std::fs::read(&txd_path).unwrap()).unwrap();
        assert_eq!(doc.textures[0].name, "arrow");

        let exported_report = mass_export(&built, &exported, ExportLayout::Folders);
        assert!(exported_report.summary.starts_with("Exported 1"));
        assert!(exported.join("signs").join("arrow.png").is_file());

        let converted_report = mass_convert(&built, &converted, PixelFormat::Rgb565, false, Some(8));
        assert!(converted_report.summary.contains("1 TXD"));
        let again = Txd::load(&std::fs::read(converted.join("signs.txd")).unwrap()).unwrap();
        assert_eq!(again.textures[0].platform, 8);
        assert_eq!(again.textures[0].format_label(), "R5G6B5");

        let _ = std::fs::remove_dir_all(&root);
    }
}
