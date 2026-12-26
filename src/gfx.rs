//! Рисование: Direct2D + DirectWrite в прозрачное окно (UpdateLayeredWindow).
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const WHITE: Rgba = Rgba(1.0, 1.0, 1.0, 1.0);
    pub const BLACK: Rgba = Rgba(0.0, 0.0, 0.0, 1.0);
    pub fn hex(s: &str) -> Rgba {
        let n = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xffffff);
        Rgba((n >> 16 & 255) as f32 / 255.0, (n >> 8 & 255) as f32 / 255.0, (n & 255) as f32 / 255.0, 1.0)
    }
    pub fn a(self, alpha: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, self.3 * alpha)
    }
    pub fn mix(self, o: Rgba, t: f32) -> Rgba {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Rgba(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2), f(self.3, o.3))
    }
    pub fn luma(self) -> f32 {
        self.0 * 0.3 + self.1 * 0.59 + self.2 * 0.11
    }
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

impl R {
    pub fn has(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> R {
        r(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    pub fn shift(&self, dx: f32, dy: f32) -> R {
        r(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

/// Картинка в памяти: BGRA с предумноженной прозрачностью.
#[derive(Clone, Default)]
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// DIB, в который рисуем и который потом отдаём окну.
struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Result<Dib> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bmp);
            Ok(Dib { dc, bmp, old, bits: bits as *mut u8, w, h })
        }
    }
    fn bytes(&self) -> &[u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Снимок куска экрана (саму полоску Windows в него не включает).
pub struct Grabber {
    dib: Option<Dib>,
}

impl Grabber {
    pub fn new() -> Grabber {
        Grabber { dib: None }
    }
    pub fn grab(&mut self, x: i32, y: i32, w: i32, h: i32) -> Option<Pixels> {
        if self.dib.as_ref().map_or(true, |d| d.w != w || d.h != h) {
            self.dib = Dib::new(w, h).ok();
        }
        let dib = self.dib.as_ref()?;
        unsafe {
            let screen = GetDC(None);
            let ok = BitBlt(dib.dc, 0, 0, w, h, screen, x, y, ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0)).is_ok();
            ReleaseDC(None, screen);
            if !ok {
                return None;
            }
        }
        let mut data = dib.bytes().to_vec();
        for p in data.chunks_exact_mut(4) {
            p[3] = 255;
        }
        Some(Pixels { w: w as usize, h: h as usize, data })
    }
}

/// Три прохода квадратного размытия почти неотличимы от гауссова.
pub fn blur(px: &mut Pixels, radius: usize) {
    if radius == 0 || px.w == 0 || px.h == 0 {
        return;
    }
    let mut tmp = vec![0u8; px.data.len()];
    for _ in 0..3 {
        blur_pass(&px.data, &mut tmp, px.h, px.w, px.w * 4, 4, radius);
        blur_pass(&tmp, &mut px.data, px.w, px.h, 4, px.w * 4, radius);
    }
}

fn blur_pass(src: &[u8], dst: &mut [u8], lines: usize, len: usize, line_step: usize, step: usize, rad: usize) {
    let n = (2 * rad + 1) as u32;
    let last = len - 1;
    for line in 0..lines {
        let base = line * line_step;
        for c in 0..3 {
            let at = |i: usize| src[base + i.min(last) * step + c] as u32;
            let mut sum = at(0) * rad as u32;
            for i in 0..=rad {
                sum += at(i);
            }
            for i in 0..len {
                dst[base + i * step + c] = (sum / n) as u8;
                sum += at(i + rad + 1);
                sum -= at(i.saturating_sub(rad));
            }
        }
        for i in 0..len {
            dst[base + i * step + 3] = 255;
        }
    }
}

pub fn saturate(px: &mut Pixels, k: f32) {
    for p in px.data.chunks_exact_mut(4) {
        let l = p[0] as f32 * 0.11 + p[1] as f32 * 0.59 + p[2] as f32 * 0.3;
        for c in &mut p[..3] {
            *c = (l + (*c as f32 - l) * k).clamp(0.0, 255.0) as u8;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    round: ID2D1StrokeStyle,
    family: HSTRING,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            // новый шрифт Windows 11, а на десятке обычный Segoe UI
            let mut fonts = None;
            dw.GetSystemFontCollection(&mut fonts, false)?;
            let (mut index, mut exists) = (0u32, BOOL(0));
            if let Some(f) = &fonts {
                let _ = f.FindFamilyName(w!("Segoe UI Variable Text"), &mut index, &mut exists);
            }
            let family = if exists.as_bool() { "Segoe UI Variable Text" } else { "Segoe UI" };
            Ok(Gfx { d2d, dw, round, family: family.into() })
        }
    }

    fn layout(&self, text: &str, size: f32, bold: bool) -> Result<IDWriteTextLayout> {
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let format = self.dw.CreateTextFormat(
                &self.family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("ru"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.dw.CreateTextLayout(&wide, &format, 4000.0, 200.0)
        }
    }
}

/// Поверхность окна.
pub struct Surface {
    dib: Dib,
    rt: ID2D1DCRenderTarget,
    pub scale: f32,
}

impl Surface {
    /// Размер в логических единицах.
    pub fn new(g: &Gfx, w: f32, h: f32, scale: f32) -> Result<Surface> {
        let (pw, ph) = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
        let dib = Dib::new(pw, ph)?;
        unsafe {
            let rt = g.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * scale,
                dpiY: 96.0 * scale,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })?;
            rt.BindDC(dib.dc, &RECT { left: 0, top: 0, right: pw, bottom: ph })?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Surface { dib, rt, scale })
        }
    }

    pub fn paint(&self, g: &Gfx, f: impl FnOnce(&Painter)) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let p = Painter { rt: &self.rt, g };
            p.offset(0.0, 0.0);
            f(&p);
            let _ = self.rt.EndDraw(None, None);
        }
    }

    pub fn present(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) {
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT { x, y }),
                Some(&SIZE { cx: self.dib.w, cy: self.dib.h }),
                self.dib.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// Для проверки: кадр поверх фона в обычный BMP.
    pub fn dump(&self, path: &str, back: Option<&Pixels>) {
        let (w, h) = (self.dib.w, self.dib.h);
        let mut out = self.dib.bytes().to_vec();
        for (i, p) in out.chunks_exact_mut(4).enumerate() {
            let inv = 255 - p[3] as u32;
            for c in 0..3 {
                let b = back.and_then(|b| b.data.get(i * 4 + c)).copied().unwrap_or(90) as u32;
                p[c] = (p[c] as u32 + b * inv / 255).min(255) as u8;
            }
            p[3] = 255;
        }
        let mut file = b"BM".to_vec();
        file.extend((54 + out.len() as u32).to_le_bytes());
        file.extend([0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
        file.extend(w.to_le_bytes());
        file.extend((-h).to_le_bytes());
        file.extend([1, 0, 32, 0]);
        file.extend([0u8; 24]);
        file.extend(out);
        let _ = std::fs::write(path, file);
    }
}

pub struct Painter<'a> {
    rt: &'a ID2D1DCRenderTarget,
    g: &'a Gfx,
}

impl Painter<'_> {
    /// Сдвигает начало координат.
    pub fn offset(&self, x: f32, y: f32) {
        let m = windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: x, M32: y };
        unsafe { self.rt.SetTransform(&m) }
    }

    fn solid(&self, c: Rgba) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt.CreateSolidColorBrush(&c.d2d(), None).ok() }
    }

    fn gradient(&self, from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgba)]) -> Option<ID2D1LinearGradientBrush> {
        let stops: Vec<_> =
            stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2d() }).collect();
        unsafe {
            let s = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: pt(from.0, from.1),
                endPoint: pt(to.0, to.1),
            };
            self.rt.CreateLinearGradientBrush(&props, None, &s).ok()
        }
    }

    pub fn rrect(&self, b: R, radius: f32, c: Rgba) {
        if b.w <= 0.0 || b.h <= 0.0 {
            return;
        }
        if let Some(brush) = self.solid(c) {
            unsafe { self.rt.FillRoundedRectangle(&rounded(b, radius), &brush) }
        }
    }

    pub fn rrect_grad(&self, b: R, radius: f32, from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgba)]) {
        if b.w <= 0.0 || b.h <= 0.0 {
            return;
        }
        if let Some(brush) = self.gradient(from, to, stops) {
            unsafe { self.rt.FillRoundedRectangle(&rounded(b, radius), &brush) }
        }
    }

    pub fn border(&self, b: R, radius: f32, width: f32, c: Rgba) {
        if let Some(brush) = self.solid(c) {
            unsafe { self.rt.DrawRoundedRectangle(&rounded(b.inset(width / 2.0), radius - width / 2.0), &brush, width, None) }
        }
    }

    pub fn border_grad(&self, b: R, radius: f32, width: f32, from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgba)]) {
        if let Some(brush) = self.gradient(from, to, stops) {
            unsafe { self.rt.DrawRoundedRectangle(&rounded(b.inset(width / 2.0), radius - width / 2.0), &brush, width, None) }
        }
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, c: Rgba) {
        if let Some(brush) = self.solid(c) {
            unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: pt(x, y), radiusX: radius, radiusY: radius }, &brush) }
        }
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgba) {
        if let Some(brush) = self.solid(c) {
            unsafe { self.rt.DrawLine(pt(a.0, a.1), pt(b.0, b.1), &brush, width, &self.g.round) }
        }
    }

    /// Многоугольник со слегка скруглёнными углами.
    pub fn poly(&self, points: &[(f32, f32)], soft: f32, c: Rgba) {
        let Some(brush) = self.solid(c) else { return };
        unsafe {
            let Ok(path) = self.g.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(pt(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_FILLED);
            for p in &points[1..] {
                sink.AddLine(pt(p.0, p.1));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.rt.FillGeometry(&path, &brush, None);
                if soft > 0.0 {
                    self.rt.DrawGeometry(&path, &brush, soft, &self.g.round);
                }
            }
        }
    }

    /// Дуга вправо (волна у динамика).
    pub fn wave(&self, x: f32, y: f32, radius: f32, width: f32, c: Rgba) {
        let mut prev = None;
        for i in 0..=8 {
            let a = (-45.0 + 90.0 * i as f32 / 8.0).to_radians();
            let p = (x + radius * a.cos(), y + radius * a.sin());
            if let Some(q) = prev {
                self.line(q, p, width, c);
            }
            prev = Some(p);
        }
    }

    pub fn measure(&self, text: &str, size: f32, bold: bool) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        if let Ok(l) = self.g.layout(text, size, bold) {
            unsafe {
                let _ = l.GetMetrics(&mut m);
            }
        }
        m.widthIncludingTrailingWhitespace
    }

    /// Строка, выровненная по вертикали по центру прямоугольника.
    pub fn text(&self, s: &str, b: R, size: f32, bold: bool, align: Align, c: Rgba) {
        let Ok(l) = self.g.layout(s, size, bold) else { return };
        let Some(brush) = self.solid(c) else { return };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
            let x = match align {
                Align::Left => b.x,
                Align::Center => b.x + (b.w - m.width) / 2.0,
                Align::Right => b.x + b.w - m.width,
            };
            let y = b.y + (b.h - m.height) / 2.0;
            self.rt.DrawTextLayout(pt(x, y), &l, &brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    /// Строка со сдвигом внутри рамки; края плавно растворяются.
    pub fn text_faded(&self, s: &str, b: R, dx: f32, fade_left: bool, size: f32, bold: bool, c: Rgba) {
        let Ok(l) = self.g.layout(s, size, bold) else { return };
        let left = if fade_left { c.a(0.0) } else { c };
        let k = 14.0 / b.w;
        let Some(brush) = self.gradient((b.x, 0.0), (b.x + b.w, 0.0), &[(0.0, left), (k, c), (1.0 - k, c), (1.0, c.a(0.0))])
        else {
            return;
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
            self.rt.PushAxisAlignedClip(&b.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let y = b.y + (b.h - m.height) / 2.0;
            self.rt.DrawTextLayout(pt(b.x + dx, y), &l, &brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            self.rt.PopAxisAlignedClip();
        }
    }

    /// Картинка, растянутая на dst и обрезанная скруглённой рамкой clip.
    pub fn image(&self, px: &Pixels, dst: R, clip: R, radius: f32, opacity: f32) {
        if px.w == 0 || px.h == 0 {
            return;
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U { width: px.w as u32, height: px.h as u32 };
            let Ok(bmp) = self.rt.CreateBitmap(size, Some(px.data.as_ptr() as *const c_void), px.w as u32 * 4, &props)
            else {
                return;
            };
            let (sx, sy) = (dst.w / px.w as f32, dst.h / px.h as f32);
            let transform = windows::Foundation::Numerics::Matrix3x2 {
                M11: sx,
                M12: 0.0,
                M21: 0.0,
                M22: sy,
                M31: dst.x,
                M32: dst.y,
            };
            let brush = self.rt.CreateBitmapBrush(
                &bmp,
                Some(&D2D1_BITMAP_BRUSH_PROPERTIES {
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                }),
                Some(&D2D1_BRUSH_PROPERTIES { opacity, transform }),
            );
            if let Ok(brush) = brush {
                self.rt.FillRoundedRectangle(&rounded(clip, radius), &brush);
            }
        }
    }
}

fn rounded(b: R, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius }
}

/// Открываем картинку с диска, вырезаем квадрат из середины и ужимаем до size x size.
/// Второе число - во сколько раз картинка шире своей высоты.
pub fn load_image(path: &str, size: u32) -> Result<(Pixels, f32)> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnLoad)?;
        let frame = dec.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let side = w.min(h).max(1);
        let middle = wic.CreateBitmapClipper()?;
        middle.Initialize(&frame, &WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 })?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&middle, size, size, WICBitmapInterpolationModeFant)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut data = vec![0u8; (size * size * 4) as usize];
        conv.CopyPixels(std::ptr::null(), size * 4, &mut data)?;
        Ok((Pixels { w: size as usize, h: size as usize, data }, w as f32 / h.max(1) as f32))
    }
}

/// Самый сочный цвет обложки, осветлённый до читаемого.
pub fn vivid(px: &Pixels) -> Rgba {
    let mut bins = [[0f32; 4]; 24];
    for p in px.data.chunks_exact(4) {
        let (b, g, r) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        if d < 0.12 {
            continue;
        }
        let hue = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        let weight = d * d;
        let bin = &mut bins[((hue * 4.0) as usize).min(23)];
        bin[0] += r * weight;
        bin[1] += g * weight;
        bin[2] += b * weight;
        bin[3] += weight;
    }
    let best = bins.iter().max_by(|a, b| a[3].total_cmp(&b[3])).unwrap();
    if best[3] < 2.0 {
        return Rgba::WHITE;
    }
    let mut c = Rgba(best[0] / best[3], best[1] / best[3], best[2] / best[3], 1.0);
    let top = c.0.max(c.1).max(c.2).max(0.01);
    c = Rgba(c.0 / top, c.1 / top, c.2 / top, 1.0);
    if c.luma() < 0.6 {
        c = c.mix(Rgba::WHITE, (0.6 - c.luma()) / (1.0 - c.luma()));
    }
    c
}
