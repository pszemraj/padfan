//! Antialiased shapes and Windows text on one flicker-free canvas.
//!
//! Callers use 96-DPI units; the canvas applies the window's scale.

use std::ptr::{null, null_mut};
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, Shader, SpreadMode, Stroke, Transform,
};
use windows_sys::Win32::Foundation::{COLORREF, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;

use crate::hardware::wide;
use crate::theme::Rgb;

/// A rectangle in 96-DPI units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Area {
    /// Creates an area from its top-left corner and size.
    ///
    /// # Arguments
    ///
    /// * `x`, `y` - Position of the top-left corner.
    /// * `width`, `height` - Size to the right and downward.
    ///
    /// # Returns
    ///
    /// The area with the given bounds.
    pub(crate) const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Tests whether a point lies inside this area.
    ///
    /// # Arguments
    ///
    /// * `x`, `y` - The position to test.
    ///
    /// # Returns
    ///
    /// `true` for points inside or on the top and left edges.
    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// Horizontal placement of text within its area.
#[derive(Clone, Copy)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

/// Font size in 96-DPI units, weight, color and alignment of a text run.
#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub(crate) size: f32,
    pub(crate) bold: bool,
    pub(crate) color: Rgb,
    pub(crate) align: Align,
}

/// Wraps at words, and ends with an ellipsis if the last whole line is not enough.
const PARAGRAPH: DRAW_TEXT_FORMAT = DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS;

struct Text {
    text: String,
    area: Area,
    style: Style,
    format: DRAW_TEXT_FORMAT,
}

/// One frame of a window's client area.
pub(crate) struct Canvas {
    pixmap: Pixmap,
    transform: Transform,
    scale: f32,
    texts: Vec<Text>,
}

/// Encodes a color for GDI.
///
/// # Returns
///
/// The `0x00BBGGRR` color value.
pub(crate) fn colorref([r, g, b]: Rgb) -> COLORREF {
    u32::from_le_bytes([r, g, b, 0])
}

/// Creates a Segoe UI font. The caller deletes it with `DeleteObject`.
///
/// # Arguments
///
/// * `size` - Character height in 96-DPI units.
/// * `bold` - Whether to use the semibold weight.
/// * `scale` - Physical pixels per 96-DPI unit.
///
/// # Returns
///
/// The font handle, or null if Windows cannot create it.
pub(crate) fn font(size: f32, bold: bool, scale: f32) -> HFONT {
    let height = -(size * scale).round() as i32;
    let weight = if bold { FW_SEMIBOLD } else { FW_NORMAL };
    // SAFETY: the face name is NUL-terminated and the other values are plain options.
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Segoe UI").as_ptr(),
        )
    }
}

fn solid([r, g, b]: Rgb, alpha: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, alpha);
    paint
}

fn rounded(area: Area, radius: f32) -> Option<Path> {
    // Distance of a cubic control point that approximates a quarter circle.
    let k = radius * 0.447_715;
    let (left, top) = (area.x, area.y);
    let (right, bottom) = (left + area.width, top + area.height);
    let mut path = PathBuilder::new();
    path.move_to(left + radius, top);
    path.line_to(right - radius, top);
    path.cubic_to(right - k, top, right, top + k, right, top + radius);
    path.line_to(right, bottom - radius);
    path.cubic_to(right, bottom - k, right - k, bottom, right - radius, bottom);
    path.line_to(left + radius, bottom);
    path.cubic_to(left + k, bottom, left, bottom - k, left, bottom - radius);
    path.line_to(left, top + radius);
    path.cubic_to(left, top + k, left + k, top, left + radius, top);
    path.close();
    path.finish()
}

fn polyline(points: &[(f32, f32)]) -> Option<Path> {
    let mut path = PathBuilder::new();
    for (index, &(x, y)) in points.iter().enumerate() {
        if index == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.finish()
}

impl Canvas {
    /// Starts a frame filled with `background`.
    ///
    /// # Arguments
    ///
    /// * `width`, `height` - Client size in physical pixels.
    /// * `scale` - Physical pixels per 96-DPI unit.
    /// * `background` - Color of the whole frame.
    ///
    /// # Returns
    ///
    /// The canvas, or `None` for an empty client area.
    pub(crate) fn new(width: i32, height: i32, scale: f32, background: Rgb) -> Option<Self> {
        let mut pixmap = Pixmap::new(width.try_into().ok()?, height.try_into().ok()?)?;
        let [r, g, b] = background;
        pixmap.fill(Color::from_rgba8(r, g, b, 255));
        Some(Self {
            pixmap,
            transform: Transform::from_scale(scale, scale),
            scale,
            texts: Vec::new(),
        })
    }

    fn fill(&mut self, path: Option<Path>, paint: &Paint) {
        // Degenerate shapes have no path and draw nothing.
        if let Some(path) = path {
            self.pixmap
                .fill_path(&path, paint, FillRule::Winding, self.transform, None);
        }
    }

    fn stroke(&mut self, path: Option<Path>, width: f32, paint: &Paint) {
        if let Some(path) = path {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            self.pixmap
                .stroke_path(&path, paint, &stroke, self.transform, None);
        }
    }

    /// Fills a rounded rectangle.
    ///
    /// # Arguments
    ///
    /// * `area` - Outer bounds.
    /// * `radius` - Corner radius, at most half the shorter side.
    /// * `color` - Fill color.
    pub(crate) fn round_rect(&mut self, area: Area, radius: f32, color: Rgb) {
        self.fill(rounded(area, radius), &solid(color, 255));
    }

    /// Outlines a rounded rectangle.
    ///
    /// # Arguments
    ///
    /// * `area` - Bounds followed by the center of the stroke.
    /// * `radius` - Corner radius, at most half the shorter side.
    /// * `width` - Stroke width.
    /// * `color` - Stroke color.
    pub(crate) fn round_outline(&mut self, area: Area, radius: f32, width: f32, color: Rgb) {
        self.stroke(rounded(area, radius), width, &solid(color, 255));
    }

    /// Fills a circle.
    ///
    /// # Arguments
    ///
    /// * `x`, `y` - Center position.
    /// * `radius` - Distance from the center to the edge.
    /// * `color` - Fill color.
    pub(crate) fn circle(&mut self, x: f32, y: f32, radius: f32, color: Rgb) {
        self.fill(PathBuilder::from_circle(x, y, radius), &solid(color, 255));
    }

    /// Strokes a line with rounded joins and ends.
    ///
    /// # Arguments
    ///
    /// * `points` - Positions to connect in order.
    /// * `width` - Stroke width.
    /// * `color` - Stroke color.
    /// * `alpha` - Opacity, where 255 is opaque.
    pub(crate) fn line(&mut self, points: &[(f32, f32)], width: f32, color: Rgb, alpha: u8) {
        self.stroke(polyline(points), width, &solid(color, alpha));
    }

    /// Fills the region below a line, fading out downward.
    ///
    /// # Arguments
    ///
    /// * `points` - Positions along the line, from left to right.
    /// * `bottom` - Vertical position where the region ends.
    /// * `color` - Color at the top of the fade.
    pub(crate) fn fade_below(&mut self, points: &[(f32, f32)], bottom: f32, color: Rgb) {
        let (Some(&(first, _)), Some(&(last, _))) = (points.first(), points.last()) else {
            return;
        };
        let top = points.iter().map(|point| point.1).fold(bottom, f32::min);
        let mut outline = points.to_vec();
        outline.extend([(last, bottom), (first, bottom)]);
        let [r, g, b] = color;
        let stops = vec![
            GradientStop::new(0.0, Color::from_rgba8(r, g, b, 96)),
            GradientStop::new(1.0, Color::from_rgba8(r, g, b, 8)),
        ];
        let shader = LinearGradient::new(
            Point::from_xy(0.0, top),
            Point::from_xy(0.0, bottom),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or(Shader::SolidColor(Color::from_rgba8(r, g, b, 96)));
        let paint = Paint {
            shader,
            ..Default::default()
        };
        self.fill(polyline(&outline), &paint);
    }

    /// Adds one vertically centered line of text, shortened with an ellipsis to fit.
    ///
    /// # Arguments
    ///
    /// * `text` - The text, drawn above all shapes.
    /// * `area` - Bounds used for alignment and clipping.
    /// * `style` - Size, weight, color and horizontal alignment.
    pub(crate) fn text(&mut self, text: impl Into<String>, area: Area, style: Style) {
        self.texts.push(Text {
            text: text.into(),
            area,
            style,
            format: DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
        });
    }

    /// Adds text that wraps from the top of its area.
    ///
    /// # Arguments
    ///
    /// * `text` - The text, drawn above all shapes.
    /// * `area` - Bounds used for wrapping and clipping.
    /// * `style` - Size, weight, color and horizontal alignment.
    pub(crate) fn paragraph(&mut self, text: impl Into<String>, area: Area, style: Style) {
        self.texts.push(Text {
            text: text.into(),
            area,
            style,
            format: PARAGRAPH,
        });
    }

    /// Paints the finished frame in response to `WM_PAINT`.
    pub(crate) fn present(self, window: HWND) {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: BeginPaint and EndPaint pair on the caller's window.
        unsafe {
            let target = BeginPaint(window, &mut paint);
            self.copy_to(target, 0, 0);
            EndPaint(window, &paint);
        }
    }

    /// Copies the finished frame to a device context.
    ///
    /// # Arguments
    ///
    /// * `target` - A live device context.
    /// * `x`, `y` - Position of the frame's top-left corner in physical pixels.
    pub(crate) fn copy_to(&self, target: HDC, x: i32, y: i32) {
        let (width, height) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the DIB section holds width * height 32-bit pixels, the pixmap's exact
        // size. Every GDI object is deselected before deletion.
        unsafe {
            let memory = CreateCompatibleDC(target);
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bitmap.is_null() {
                let pixels =
                    std::slice::from_raw_parts_mut(bits.cast::<u8>(), self.pixmap.data().len());
                pixels.copy_from_slice(self.pixmap.data());
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2); // RGBA to BGRA; the frame is opaque
                }
                let previous = SelectObject(memory, bitmap);
                SetBkMode(memory, TRANSPARENT as i32);
                for text in &self.texts {
                    self.draw_text(memory, text);
                }
                BitBlt(target, x, y, width, height, memory, 0, 0, SRCCOPY);
                SelectObject(memory, previous);
                DeleteObject(bitmap);
            }
            DeleteDC(memory);
        }
    }

    unsafe fn draw_text(&self, dc: HDC, text: &Text) {
        let scaled = |value: f32| (value * self.scale).round() as i32;
        let Area {
            x,
            y,
            width,
            height,
        } = text.area;
        let mut rect = RECT {
            left: scaled(x),
            top: scaled(y),
            right: scaled(x + width),
            bottom: scaled(y + height),
        };
        let align = match text.style.align {
            Align::Left => DT_LEFT,
            Align::Center => DT_CENTER,
            Align::Right => DT_RIGHT,
        };
        // SAFETY: the caller supplies a live DC; the font is deselected before deletion.
        unsafe {
            let font = font(text.style.size, text.style.bold, self.scale);
            let previous = SelectObject(dc, font);
            SetTextColor(dc, colorref(text.style.color));
            DrawTextW(
                dc,
                wide(&text.text).as_ptr(),
                -1,
                &mut rect,
                align | text.format | DT_NOPREFIX,
            );
            SelectObject(dc, previous);
            DeleteObject(font);
        }
    }
}

/// Measures the height [`Canvas::paragraph`] needs to show a whole text.
///
/// # Arguments
///
/// * `text` - The text to wrap.
/// * `size` - Font size in 96-DPI units.
/// * `bold` - Whether to use the semibold weight.
/// * `width` - Width to wrap at in 96-DPI units.
/// * `scale` - Physical pixels per 96-DPI unit.
///
/// # Returns
///
/// The height in 96-DPI units, after Windows rounds each line to whole pixels.
///
/// # Panics
///
/// The scale only divides a floating-point height, which cannot panic.
#[cfg(test)]
pub(crate) fn wrapped_height(text: &str, size: f32, bold: bool, width: f32, scale: f32) -> f32 {
    let mut rect = RECT {
        right: (width * scale) as i32,
        ..Default::default()
    };
    // SAFETY: the DC and font are live until deleted, and the text is NUL-terminated.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let font = font(size, bold, scale);
        let previous = SelectObject(dc, font);
        let format = (PARAGRAPH & !DT_END_ELLIPSIS) | DT_NOPREFIX | DT_CALCRECT;
        DrawTextW(dc, wide(text).as_ptr(), -1, &mut rect, format);
        SelectObject(dc, previous);
        DeleteObject(font);
        DeleteDC(dc);
    }
    rect.bottom as f32 / scale
}

/// Requests a repaint of the whole client area.
pub(crate) fn repaint(window: HWND) {
    // SAFETY: a null rectangle invalidates the caller's whole client area.
    unsafe { InvalidateRect(window, null(), 0) };
}
