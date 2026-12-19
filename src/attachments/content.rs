use super::*;
use anyhow::{Context as _, Result, bail, ensure};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
};

const LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Source {
    pub name: String,
    pub path: PathBuf,
    pub stored: Option<(String, u64)>,
}
impl Source {
    pub fn saved(root: &Path, f: &store::FileRef) -> Self {
        Self {
            name: f.name.clone(),
            path: root.join(&f.sha),
            stored: Some((f.sha.clone(), f.size)),
        }
    }
    pub fn pending(path: &Path) -> Self {
        Self {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: path.into(),
            stored: None,
        }
    }
    pub fn ext(&self) -> String {
        Path::new(&self.name)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
    }
    fn read(&self) -> Result<Vec<u8>> {
        store::plain(&self.path)?;
        let file = fs::File::open(&self.path).context("附件尚未同步或已移走")?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= LIMIT,
            "超过 64 MB，无法快速查看"
        );
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= LIMIT, "文件过大");
        if let Some((sha, size)) = &self.stored {
            ensure!(
                bytes.len() as u64 == *size && &store::sha256(&bytes) == sha,
                "附件校验未通过"
            );
        }
        Ok(bytes)
    }
}

pub(super) fn picture(ext: &str) -> bool {
    matches!(
        ext,
        "jpg" | "jpeg" | "jfif" | "png" | "webp" | "gif" | "bmp" | "ico" | "tiff" | "tif"
    )
}

pub(super) fn decode(bytes: &[u8]) -> Result<image::DynamicImage> {
    ensure!(bytes.len() as u64 <= LIMIT, "图片超过 64 MB");
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(12000);
    reader.limits(limits);
    use image::ImageDecoder;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

// Windows.Data.Pdf can keep the desktop process alive during DLL teardown.
// Render in a short-lived instance with anonymous pipes, never an exported file.
pub(crate) fn pdf_worker() -> Result<()> {
    use std::io::Write;
    let mut args = std::env::args().skip(2);
    let page = args.next().context("缺少页码")?.parse()?;
    let edge = args.next().context("缺少尺寸")?.parse()?;
    ensure!(matches!(edge, 104 | 2560), "无效预览尺寸");
    let mut data = Vec::new();
    std::io::stdin()
        .lock()
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "PDF 过大");
    let (png, count) = pdf(&data, page, edge)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&(png.len() as u32).to_le_bytes())?;
    out.write_all(&png)?;
    out.flush()?;
    Ok(())
}

fn pdf_preview(bytes: &[u8], page: u32, edge: u32) -> Result<(image::DynamicImage, u32)> {
    use std::{
        io::Write,
        process::{Command, Stdio},
        sync::mpsc,
    };
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--render-pdf")
        .arg(page.to_string())
        .arg(edge.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().context("PDF 输入管道不可用")?;
    let mut output = child.stdout.take().context("PDF 输出管道不可用")?;
    let (png, count) = std::thread::scope(|scope| -> Result<_> {
        let (tx, rx) = mpsc::channel();
        scope.spawn(move || {
            let result = (|| -> Result<_> {
                input.write_all(bytes)?;
                drop(input);
                let mut field = [0; 4];
                output.read_exact(&mut field)?;
                let count = u32::from_le_bytes(field);
                output.read_exact(&mut field)?;
                let size = u32::from_le_bytes(field);
                ensure!(
                    count > page && size > 0 && size as u64 <= LIMIT,
                    "无效 PDF 预览"
                );
                let mut png = vec![0; size as usize];
                output.read_exact(&mut png)?;
                Ok((png, count))
            })();
            let _ = tx.send(result);
        });
        let result = rx.recv_timeout(Duration::from_secs(15));
        // Only the isolated renderer can be stopped, including on a malformed PDF.
        if result.is_ok() {
            for _ in 0..10 {
                if child.try_wait()?.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if child.try_wait()?.is_none() {
            let _ = child.kill();
        }
        child.wait()?;
        result
            .context("PDF 预览超时")?
            .context("无法预览此 PDF，请检查文件是否损坏或加密")
    })?;
    Ok((decode(&png)?, count))
}

fn pdf(bytes: &[u8], page: u32, edge: u32) -> Result<(Vec<u8>, u32)> {
    use windows::{
        Data::Pdf::{PdfDocument, PdfPageRenderOptions},
        Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _apartment = Apartment;
    let input = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&input.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    let doc = PdfDocument::LoadFromStreamAsync(&input)?.join()?;
    let sheet = doc.GetPage(page)?;
    let size = sheet.Size()?;
    let options = PdfPageRenderOptions::new()?;
    let scale = edge as f32 / size.Width.max(size.Height);
    options.SetDestinationWidth((size.Width * scale).round().clamp(1., edge as f32) as u32)?;
    options.SetDestinationHeight((size.Height * scale).round().clamp(1., edge as f32) as u32)?;
    let out = InMemoryRandomAccessStream::new()?;
    sheet
        .RenderWithOptionsToStreamAsync(&out, &options)?
        .join()?;
    sheet.Close()?;
    let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
    let n = reader.LoadAsync(out.Size()?.try_into()?)?.join()?;
    let mut buf = vec![0; n as usize];
    reader.ReadBytes(&mut buf)?;
    Ok((buf, doc.PageCount()?))
}

// Read packaged office documents as inert text. No macros or external links.
pub(super) fn document(bytes: &[u8], ext: &str) -> Result<String> {
    use quick_xml::{Reader, events::Event};
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure!(archive.len() < 20000, "压缩包条目过多");
    if ext == "zip" {
        return Ok(archive
            .file_names()
            .take(500)
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let mut text = String::new();
    if ext == "xlsx" {
        use calamine::Reader as _;
        let mut budget = 32 * 1024 * 1024_u64;
        for i in 0..archive.len() {
            budget = budget
                .checked_sub(archive.by_index_raw(i)?.size())
                .context("表格过大")?;
        }
        let mut book = calamine::Xlsx::new(Cursor::new(bytes))?;
        for name in book.sheet_names().into_iter().take(10) {
            text.push_str(&format!("【{name}】\n"));
            let range = book.worksheet_range(&name)?;
            for row in range.rows().take(500) {
                text.push_str(
                    &row.iter()
                        .take(32)
                        .map(|c| c.to_string())
                        .collect::<Vec<_>>()
                        .join("    "),
                );
                text.push('\n');
                if text.len() > 100000 {
                    return Ok(text);
                }
            }
        }
        return Ok(text);
    }
    let mut budget = 8 * 1024 * 1024;
    for n in 1..=100 {
        let path = if ext == "docx" {
            "word/document.xml".to_owned()
        } else {
            format!("ppt/slides/slide{n}.xml")
        };
        let Ok(file) = archive.by_name(&path) else {
            break;
        };
        let mut xml = String::new();
        file.take(budget + 1).read_to_string(&mut xml)?;
        ensure!(xml.len() as u64 <= budget, "文稿过大");
        budget -= xml.len() as u64;
        let mut reader = Reader::from_str(&xml);
        loop {
            match reader.read_event()? {
                Event::Start(e) if e.local_name().as_ref() == b"t" => {
                    let t = reader.read_text(e.name())?;
                    text.push_str(&quick_xml::escape::unescape(&t.decode()?)?);
                }
                Event::End(e) if e.local_name().as_ref() == b"p" => text.push('\n'),
                Event::Eof => break,
                _ => {}
            }
        }
        if ext == "docx" || text.len() > 100000 {
            break;
        }
        text.push('\n');
    }
    ensure!(!text.trim().is_empty(), "文稿中没有可显示的文字");
    Ok(text)
}

pub(super) fn load(source: &Source, small: bool, page: u32) -> Result<Content> {
    let ext = source.ext();
    let edge = if small { 104 } else { 2560 };
    let (image, count) = if picture(&ext) {
        (decode(&source.read()?)?, 1)
    } else if ext == "pdf" {
        pdf_preview(&source.read()?, page, edge)?
    } else {
        let text = match ext.as_str() {
            "txt" | "md" | "markdown" | "json" | "log" | "csv" | "tsv" | "xml" | "ini" | "toml"
            | "yaml" | "yml" | "rs" | "py" | "js" | "ts" | "css" | "html" | "sql" | "svg" => {
                let bytes = source.read()?;
                let (encoding, skip) = encoding_rs::Encoding::for_bom(&bytes).unwrap_or((
                    if std::str::from_utf8(&bytes).is_ok() {
                        encoding_rs::UTF_8
                    } else {
                        encoding_rs::GBK
                    },
                    0,
                ));
                encoding.decode(&bytes[skip..]).0.into_owned()
            }
            "docx" | "pptx" | "xlsx" | "zip" => document(&source.read()?, &ext)?,
            _ => bail!("此格式暂不支持快速查看"),
        };
        let mut chars = text.chars();
        let mut value: String = chars
            .by_ref()
            .take(if small { 250 } else { 30000 })
            .collect();
        if !small && chars.next().is_some() {
            value.push_str("\n\n… 仅显示前 30,000 个字符")
        }
        return Ok(Content::Text(value.into()));
    };
    let (width, height) = (image.width(), image.height());
    let scaled = if width.max(height) > edge {
        image.thumbnail(edge, edge)
    } else {
        image
    };
    let mut pixels = scaled.into_rgba8();
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2)
    }
    let frame = image::Frame::new(pixels);
    Ok(Content::Picture(
        Arc::new(RenderImage::new([frame])),
        width,
        height,
        count,
    ))
}
