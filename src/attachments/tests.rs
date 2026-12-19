use super::{
    ClipboardEntry, ClipboardFiles, ClipboardItem, Content, ExternalPaths, PathBuf, Source,
    content, paste, store,
};
use paste::{clear_staged, stage};
use std::io::{Cursor, Write};

#[test]
fn paste_ignores_text_and_keeps_file_order() {
    assert!(ClipboardFiles::read(ClipboardItem::new_string("notes".into())).is_none());
    let paths = [PathBuf::from("one.png"), PathBuf::from("two.txt")];
    let item = ClipboardItem {
        entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
            paths.clone().into(),
        ))],
    };
    let Some(ClipboardFiles::Paths(files)) = ClipboardFiles::read(item) else {
        panic!("files")
    };
    assert_eq!(files, paths);
}

#[test]
fn image_draft_is_png_and_only_its_own_file_is_cleaned() {
    let root = std::env::temp_dir().join(store::id());
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(360, 180)
        .write_to(&mut bytes, image::ImageFormat::Bmp)
        .unwrap();
    let path = stage(&root, bytes.get_ref()).unwrap();
    let png = std::fs::read(&path).unwrap();
    assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
    let Content::Picture(img, w, h, 1) = content::load(&Source::pending(&path), true, 0).unwrap()
    else {
        panic!("thumbnail")
    };
    assert_eq!((w, h), (360, 180));
    assert_eq!(img.size(0).width.0, 104);
    let external = root.join("原图.png");
    std::fs::copy(&path, &external).unwrap();
    clear_staged(&root, &external);
    assert!(external.exists());
    clear_staged(&root, &path);
    assert!(!path.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn reads_local_content_and_checks_digest_without_export() {
    let path = std::env::temp_dir().join(format!("{}.md", store::id()));
    let bytes = "附件正文".as_bytes();
    std::fs::write(&path, bytes).unwrap();
    let mut source = Source::pending(&path);
    source.stored = Some((store::sha256(bytes), bytes.len() as u64));
    let Content::Text(text) = content::load(&source, false, 0).unwrap() else {
        panic!("text")
    };
    assert_eq!(text.as_ref(), "附件正文");
    std::fs::write(&path, "篡改正文").unwrap();
    assert!(content::load(&source, false, 0).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn docx_extracts_escaped_text() {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    archive
        .write_all(b"<w:p><w:r><w:t>A &amp; B</w:t></w:r></w:p>")
        .unwrap();
    let data = archive.finish().unwrap().into_inner();
    assert_eq!(content::document(&data, "docx").unwrap().trim(), "A & B");
}
