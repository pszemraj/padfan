//! Shared fan artwork for the tray and embedded Windows executable icon.

/// Renders a square, antialiased PC-fan icon.
///
/// # Arguments
///
/// * `size` - Side length in pixels; callers use fixed sizes from 16 to 256.
///
/// # Returns
///
/// Row-major RGBA bytes, with transparency outside the fan housing.
///
/// # Panics
///
/// Excessively large sizes can overflow the pixel-capacity calculation in debug
/// builds. The fixed application icon sizes do not overflow.
pub(crate) fn rgba(size: u32) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    let scale = 32.0 / f64::from(size);
    for y in 0..size {
        for x in 0..size {
            let mut sums = [0u32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px =
                        (f64::from(x) + (f64::from(sx) + 0.5) / f64::from(SAMPLES)) * scale - 16.0;
                    let py =
                        (f64::from(y) + (f64::from(sy) + 0.5) / f64::from(SAMPLES)) * scale - 16.0;
                    let color = sample(px, py);
                    let alpha = u32::from(color[3]);
                    for channel in 0..3 {
                        sums[channel] += u32::from(color[channel]) * alpha;
                    }
                    sums[3] += alpha;
                }
            }
            for &sum in &sums[..3] {
                pixels.push((sum + sums[3] / 2).checked_div(sums[3]).unwrap_or(0) as u8);
            }
            pixels.push(((sums[3] + SAMPLES * SAMPLES / 2) / (SAMPLES * SAMPLES)) as u8);
        }
    }
    pixels
}

fn sample(x: f64, y: f64) -> [u8; 4] {
    const DARK: [u8; 4] = [22, 39, 52, 255];
    const CYAN: [u8; 4] = [69, 201, 225, 255];
    const LIGHT: [u8; 4] = [238, 250, 255, 255];
    let qx = x.abs() - 12.0;
    let qy = y.abs() - 12.0;
    let housing = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 3.0;
    if housing > 0.0 {
        return [0; 4];
    }
    if housing > -1.2 {
        return CYAN;
    }
    if (x.abs() - 11.5).hypot(y.abs() - 11.5) < 1.0 {
        return LIGHT;
    }
    let radius = x.hypot(y);
    if radius > 11.5 {
        return DARK;
    }
    if radius > 10.8 {
        return CYAN;
    }
    if radius < 1.7 {
        return CYAN;
    }
    if radius < 3.0 {
        return DARK;
    }
    let (mut u, mut v) = (x, y);
    for _ in 0..4 {
        if ((u - 5.0) / 6.0).powi(2) + ((v - 2.8) / 3.0).powi(2) <= 1.0 {
            return LIGHT;
        }
        (u, v) = (-v, u);
    }
    DARK
}
