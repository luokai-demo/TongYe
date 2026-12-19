use super::*;
use windows::{
    Win32::{
        Foundation::RECT as Rect,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC as Dc,
        },
    },
    core::w,
};
use windows_numerics::Vector2;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

pub struct Renderer {
    shapes: ID2D1Factory,
    fonts: IDWriteFactory,
    dark: bool,
}
impl Renderer {
    pub fn new() -> Result<Self> {
        let shapes = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let fonts = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let dark = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
            .unwrap_or(1)
            == 0;
        Ok(Self {
            shapes,
            fonts,
            dark,
        })
    }
    pub fn draw(&self, h: HWND, ui: &Setup) -> Result<()> {
        unsafe {
            let dpi = GetDpiForWindow(h).max(96) as i32;
            let size = SIZE {
                cx: px(WIDTH, dpi),
                cy: px(HEIGHT, dpi),
            };
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: size.cx,
                    biHeight: -size.cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(null_mut());
            ensure!(!dc.is_null(), "无法创建绘图上下文");
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                anyhow::bail!("无法创建安装窗口位图")
            }
            let before = SelectObject(dc, bitmap);

            let drawn = self.render(dc, dpi, size, ui);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let shown = drawn.is_ok()
                && UpdateLayeredWindow(
                    h,
                    null_mut(),
                    null(),
                    &size,
                    dc,
                    &POINT::default(),
                    0,
                    &blend,
                    ULW_ALPHA,
                ) != 0;
            SelectObject(dc, before);
            DeleteObject(bitmap);
            DeleteDC(dc);

            drawn?;
            ensure!(shown, "无法显示安装窗口");
        }
        Ok(())
    }

    fn render(&self, dc: HDC, dpi: i32, size: SIZE, ui: &Setup) -> Result<()> {
        // Use a transparent 1:1 surface. Snap geometry once, then let DirectWrite
        // rasterize fonts at the actual display size without RGB subpixel fringes.
        unsafe {
            let target = self
                .shapes
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                })?;
            target.BindDC(
                Dc(dc),
                &Rect {
                    left: 0,
                    top: 0,
                    right: size.cx,
                    bottom: size.cy,
                },
            )?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.BeginDraw();
            target.Clear(None);
            let result = Canvas {
                renderer: self,
                target: &target,
                dpi,
            }
            .paint(ui, self.dark);
            target.EndDraw(None, None)?;
            result
        }
    }
}

struct Canvas<'a> {
    renderer: &'a Renderer,
    target: &'a ID2D1DCRenderTarget,
    dpi: i32,
}
const WHITE: u32 = 0xffffffff;
const BLUE: u32 = 0xff0072e5;
#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Path,
    Paragraph,
}
use Align::{Center, Left, Paragraph};

impl Canvas<'_> {
    fn rect(&self, area: [i32; 4]) -> D2D_RECT_F {
        let r = bounds(area, self.dpi);
        D2D_RECT_F {
            left: r.left as f32,
            top: r.top as f32,
            right: r.right as f32,
            bottom: r.bottom as f32,
        }
    }
    fn brush(&self, tint: u32) -> Result<ID2D1SolidColorBrush> {
        let [a, r, g, b] = tint.to_be_bytes().map(|c| f32::from(c) / 255.);
        Ok(unsafe {
            self.target
                .CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None)?
        })
    }
    fn fill(&self, area: [i32; 4], radius: i32, tint: u32) -> Result<()> {
        use tongye_rust::geometry::{REACH, fillet};
        let rect = self.rect(area);
        let D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        } = rect;
        let d = (right - left).min(bottom - top);
        let brush = self.brush(tint)?;
        unsafe {
            if radius == 0 {
                self.target.FillRectangle(&rect, &brush);
            } else if radius * 2 >= area[2].min(area[3]) {
                self.target.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect,
                        radiusX: d / 2.,
                        radiusY: d / 2.,
                    },
                    &brush,
                );
            } else {
                let reach = (REACH * radius as f32 * self.dpi as f32 / 96.).min(d * 0.5);
                let mut points = [Vector2::default(); 100];
                for i in 0..=24 {
                    let (a, b) = fillet(i as f32 / 24.);
                    let (a, b) = (reach * a, reach * b);
                    points[i] = Vector2 {
                        X: left + b,
                        Y: top + a,
                    };
                    points[25 + i] = Vector2 {
                        X: right - a,
                        Y: top + b,
                    };
                    points[50 + i] = Vector2 {
                        X: right - b,
                        Y: bottom - a,
                    };
                    points[75 + i] = Vector2 {
                        X: left + a,
                        Y: bottom - b,
                    };
                }
                let shape = self.renderer.shapes.CreatePathGeometry()?;
                let sink = shape.Open()?;
                sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&points[1..]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                self.target.FillGeometry(&shape, &brush, None);
            }
        }
        Ok(())
    }
    fn text(
        &self,
        area: [i32; 4],
        value: impl AsRef<str>,
        size: i32,
        tint: u32,
        align: Align,
        bold: bool,
    ) -> Result<()> {
        let brush = self.brush(tint)?;
        let text: Vec<u16> = value.as_ref().encode_utf16().collect();
        unsafe {
            let format = self.renderer.fonts.CreateTextFormat(
                w!("Microsoft YaHei UI"),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size as f32 * self.dpi as f32 / 96.,
                w!("zh-CN"),
            )?;
            if align != Paragraph {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            if align == Center {
                format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            let ellipsis = self.renderer.fonts.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: b'\\' as u32,
                    delimiterCount: u32::from(align == Align::Path),
                },
                &ellipsis,
            )?;
            self.target.DrawText(
                &text,
                &format,
                &self.rect(area),
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
    fn paint(&self, ui: &Setup, dark: bool) -> Result<()> {
        let (surface, paper, text, dim, neutral, hover, accent) = if dark {
            (
                0xff1e1e21, 0xff2c2c2f, 0xfff5f5f7, 0xffb8b8bf, 0xff39393e, 0xff494950, 0xff64b5ff,
            )
        } else {
            (
                0xfff6f6f8, WHITE, 0xff1c1c1e, 0xff65656c, 0xffe6e6eb, 0xffdadadf, BLUE,
            )
        };
        let line = if dark { 0xff3b3b40 } else { 0xffdedee3 };
        for n in (1..=14).rev() {
            self.fill(
                [17 - n, 21 - n, 482 + 2 * n, 318 + 2 * n],
                22 + n,
                ((15 - n) as u32) << 24,
            )?;
        }
        self.fill(
            [16, 15, 484, 320],
            23,
            if dark { 0xff505055 } else { 0xffd7d7db },
        )?;
        self.fill([17, 16, 482, 318], 22, surface)?;
        self.fill([44, 43, 52, 52], 15, 0xff435ce0)?;
        self.fill([58, 56, 9, 26], 3, WHITE)?;
        self.fill([73, 56, 9, 18], 3, WHITE)?;

        let remove = ui.mode == Mode::Remove;
        let update = matches!(ui.mode, Mode::Update(_));
        let title = match &ui.screen {
            Screen::Ready => ui.mode.title(),
            Screen::ConfirmExit => "同页正在运行",
            Screen::Busy(_) if remove => "正在卸载同页",
            Screen::Busy(_) if update => "正在更新同页",
            Screen::Busy(_) => "正在安装同页",
            Screen::Complete if remove => "卸载完成",
            Screen::Complete if update => "更新完成",
            Screen::Complete => "安装完成",
            Screen::Error(_) => "操作未完成",
        };
        let subtitle = match (&ui.screen, &ui.mode) {
            (Screen::ConfirmExit, Mode::Remove) => "现在退出同页并继续卸载吗？".to_owned(),
            (Screen::ConfirmExit, _) => "现在退出同页并继续更新吗？".to_owned(),
            (Screen::Error(_), _) => "请检查以下信息后重试".to_owned(),
            (Screen::Complete, Mode::Remove) => "已移除程序文件".to_owned(),
            (Screen::Complete, _) => "也可以稍后从开始菜单打开同页".to_owned(),
            (_, Mode::Update(old)) => format!("当前版本 {old}   →   新版本 {}", ui.version),
            (_, Mode::Current(old)) if old == &ui.version => format!("当前版本 {old}"),
            (_, Mode::Current(old)) => format!("当前版本 {old}   ·   安装包版本 {}", ui.version),
            _ => format!("版本 {}   ·   Windows x64", ui.version),
        };
        self.text([112, 39, 360, 30], title, 21, text, Left, true)?;
        self.text([112, 71, 360, 26], subtitle, 14, dim, Left, false)?;

        if let Screen::Error(reason) = &ui.screen {
            self.fill([44, 119, 428, 114], 16, paper)?;
            self.fill([60, 136, 20, 20], 10, 0xffe08716)?;
            self.text([60, 135, 20, 21], "!", 14, WHITE, Center, true)?;
            self.text([92, 135, 364, 82], reason, 14, text, Paragraph, false)?;
        } else {
            self.fill([44, 119, 428, 84], 16, paper)?;
            // Small folder glyph shares the accent of the main window.
            self.fill([60, 136, 9, 9], 2, accent)?;
            self.fill([60, 139, 18, 11], 2, accent)?;
            self.fill([61, 141, 16, 1], 0, paper)?;
            let label = match (&ui.screen, &ui.mode) {
                (Screen::Complete, Mode::Remove) => "保留的资料位置",
                (_, Mode::Remove) => "程序位置",
                (Screen::Ready | Screen::ConfirmExit, Mode::Update(_) | Mode::Current(_)) => {
                    "当前安装位置"
                }
                _ => "安装位置",
            };
            self.text([86, 130, 282, 26], label, 14, text, Left, true)?;
            let path = if remove && matches!(ui.screen, Screen::Complete) {
                ui.target.join("data")
            } else {
                ui.target.clone()
            };
            self.text(
                [60, 160, 396, 28],
                path.to_string_lossy(),
                15,
                text,
                Align::Path,
                false,
            )?;
            if let Screen::Busy(start) = &ui.screen {
                self.fill([44, 224, 428, 6], 3, neutral)?;
                let t = (start.elapsed().as_secs_f32() * 4.).cos();
                self.fill([204 + (t * 160.) as i32, 224, 108, 6], 3, accent)?;
            } else {
                let note = match (&ui.screen, &ui.mode) {
                    (Screen::Complete, Mode::Remove) => "任务、设置、备份和外置附件已保留。",
                    (Screen::Complete, _) => "程序文件已通过校验，可以开始使用。",
                    (Screen::ConfirmExit, Mode::Remove) => {
                        "选择“暂不退出”将取消卸载，同页会继续运行。"
                    }
                    (Screen::ConfirmExit, _) => "选择“暂不退出”将关闭安装器，同页会继续运行。",
                    (_, Mode::Update(_)) => "更新会保留你的任务、附件和设置。",
                    (_, Mode::Current(old)) if old == &ui.version => "此版本已安装，无需重复安装。",
                    (_, Mode::Current(_)) => "本机版本高于安装包版本，无法降级安装。",
                    (_, Mode::Remove) => "仅移除程序文件，保留任务、设置、备份和外置附件。",
                    (_, Mode::Install) => "任务和设置保存在安装目录下的 data 文件夹中。",
                };
                self.text([46, 212, 426, 28], note, 14, dim, Left, false)?;
            }
        }
        self.fill([44, 253, 428, 1], 0, line)?;
        for Button(action, label, [x, y, w, h]) in ui.buttons() {
            let active = ui.hover == Some(action) && ui.down.is_none_or(|down| down == action);
            let pressed = active && ui.down == Some(action);
            let (bg, fg) = match action {
                Accept if remove && matches!(ui.screen, Screen::Ready | Screen::ConfirmExit) => (
                    if pressed {
                        0xffa62126
                    } else if active {
                        0xffc0272c
                    } else {
                        0xffd52c30
                    },
                    WHITE,
                ),
                Accept => (
                    if pressed {
                        0xff0059b8
                    } else if active {
                        0xff0068d6
                    } else {
                        BLUE
                    },
                    WHITE,
                ),
                Change => (
                    if pressed {
                        neutral
                    } else if active {
                        hover
                    } else {
                        surface
                    },
                    accent,
                ),
                Cancel => (
                    if pressed {
                        if dark { 0xff59595e } else { 0xffcdced4 }
                    } else if active {
                        hover
                    } else {
                        neutral
                    },
                    text,
                ),
            };
            if ui.focus == Some(action) {
                self.fill([x - 4, y - 4, w + 8, h + 8], h / 2 + 4, accent)?;
                self.fill(
                    [x - 2, y - 2, w + 4, h + 4],
                    h / 2 + 2,
                    if action == Change { paper } else { surface },
                )?;
            }
            self.fill([x, y, w, h], h / 2, bg)?;
            self.text([x, y, w, h], label, 14, fg, Center, action == Accept)?;
        }
        Ok(())
    }
}
