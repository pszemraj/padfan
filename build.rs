#[path = "src/icon.rs"]
mod icon;

use std::io;
use std::path::PathBuf;

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let path = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo supplies OUT_DIR"))
        .join("padfan.ico");
    std::fs::write(&path, ico())?;
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(path.to_str().expect("icon path must be valid Unicode"));
    resource.compile()
}

fn ico() -> Vec<u8> {
    const SIZES: [u32; 4] = [16, 32, 48, 256];
    let images = SIZES.map(dib);
    // ICONDIR (reserved, type = icon, count), then one ICONDIRENTRY per size.
    let mut bytes = vec![0, 0, 1, 0];
    bytes.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (size, image) in SIZES.into_iter().zip(&images) {
        // ICO encodes a 256-pixel dimension as zero.
        bytes.extend_from_slice(&[size as u8, size as u8, 0, 0]);
        bytes.extend_from_slice(&1u16.to_le_bytes()); // planes
        bytes.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        bytes.extend_from_slice(&(image.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    for image in images {
        bytes.extend_from_slice(&image);
    }
    bytes
}

fn dib(size: u32) -> Vec<u8> {
    let rgba = icon::rgba(size);
    let row_bytes = size as usize * 4;
    let mask_stride = (size as usize).div_ceil(32) * 4;
    let mut bytes = Vec::new();
    // 40-byte BITMAPINFOHEADER, followed by BGRA image and 1-bit AND mask.
    // The DIB height covers both bitmaps; BI_RGB and the remaining fields are zero.
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes.extend_from_slice(&(2 * size).to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.resize(40, 0);

    // Both DIB bitmaps are bottom-up. Reorder RGBA without changing alpha.
    for row in rgba.chunks_exact(row_bytes).rev() {
        for pixel in row.as_chunks::<4>().0 {
            bytes.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }
    // One mask bit per transparent pixel, MSB first, padded to a DWORD per row.
    for row in rgba.chunks_exact(row_bytes).rev() {
        let mut mask = vec![0; mask_stride];
        for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] == 0 {
                mask[x / 8] |= 0x80 >> (x % 8);
            }
        }
        bytes.extend_from_slice(&mask);
    }
    bytes
}
