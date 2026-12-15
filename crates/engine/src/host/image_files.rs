const MAX_IMAGE_DIMENSION: u32 = 32768;
const MAX_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;
#[derive(Clone, Debug)]
pub(super) struct DecodedImage {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<u8>,
    pub(super) has_alpha: bool,
}
fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err(format!("invalid image dimensions {}x{}", width, height));
    }
    if width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(format!("image dimensions exceed limits {}x{}", width, height));
    }
    Ok(())
}
pub(super) fn png_has_transparency(bytes: &[u8]) -> Result<bool, String> {
    const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if bytes.len() < 29 || bytes[..8] != SIGNATURE {
        return Err("invalid PNG transparency source".into());
    }
    if bytes[25] == 4 || bytes[25] == 6 {
        return Ok(true);
    }
    let mut at = 8usize;
    while at + 12 <= bytes.len() {
        let length = u32::from_be_bytes([
            bytes[at],
            bytes[at + 1],
            bytes[at + 2],
            bytes[at + 3],
        ]) as usize;
        let kind = &bytes[at + 4..at + 8];
        if length > bytes.len() - at - 12 {
            return Err("truncated PNG transparency chunk".into());
        }
        if kind == b"IDAT" || kind == b"IEND" {
            return Ok(false);
        }
        if kind == b"tRNS" {
            return Ok(length > 0);
        }
        at += length + 12;
    }
    Err("PNG transparency metadata incomplete".into())
}
pub(super) fn decode_png(bytes: &[u8]) -> Result<DecodedImage, String> {
    let has_alpha = png_has_transparency(bytes)?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    // Expand palette/tRNS and narrow 16-bit samples so every path yields 8-bit RGBA.
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16,
    );
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("PNG header decode failed: {error}"))?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    validate_dimensions(width, height)?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|error| format!("PNG decode failed: {error}"))?;
    if frame.width != width || frame.height != height {
        return Err("PNG frame dimensions mismatch".into());
    }
    if frame.bit_depth != png::BitDepth::Eight {
        return Err(format!("unsupported PNG bit depth {:?}", frame.bit_depth));
    }
    let source = &buffer[..frame.buffer_size()];
    let pixel_count = width as usize * height as usize;
    let mut pixels = Vec::with_capacity(pixel_count * 4);
    match frame.color_type {
        png::ColorType::Rgba => {
            if source.len() != pixel_count * 4 {
                return Err("PNG RGBA buffer length mismatch".into());
            }
            pixels.extend_from_slice(source);
        }
        png::ColorType::Rgb => {
            if source.len() != pixel_count * 3 {
                return Err("PNG RGB buffer length mismatch".into());
            }
            for pixel in source.chunks_exact(3) {
                pixels.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            if source.len() != pixel_count {
                return Err("PNG grayscale buffer length mismatch".into());
            }
            for &value in source {
                pixels.extend_from_slice(&[value, value, value, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            if source.len() != pixel_count * 2 {
                return Err("PNG grayscale alpha buffer length mismatch".into());
            }
            for pixel in source.chunks_exact(2) {
                pixels.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
        }
        png::ColorType::Indexed => {
            return Err("PNG palette expansion failed".into());
        }
    }
    Ok(DecodedImage {
        width,
        height,
        pixels,
        has_alpha,
    })
}
fn read_u16_le(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn read_u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
fn read_i32_le(bytes: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
pub(super) fn decode_bmp(bytes: &[u8]) -> Result<DecodedImage, String> {
    if bytes.len() < 26 || &bytes[..2] != b"BM" {
        return Err("invalid BMP signature".into());
    }
    let pixel_offset = read_u32_le(bytes, 10).ok_or("truncated BMP header")? as usize;
    let dib_size = read_u32_le(bytes, 14).ok_or("truncated BMP header")?;
    let (width, height, bpp, compression, colors_used, palette_entry_size, palette_offset) =
        match dib_size {
            12 => (
                i64::from(read_u16_le(bytes, 18).ok_or("truncated BMP core header")?),
                i64::from(read_u16_le(bytes, 20).ok_or("truncated BMP core header")?),
                u32::from(read_u16_le(bytes, 24).ok_or("truncated BMP core header")?),
                0,
                0,
                3usize,
                26usize,
            ),
            size if size >= 40 => {
                let header_size = 14usize
                    .checked_add(usize::try_from(size).map_err(|_| "invalid BMP header size")?)
                    .ok_or("invalid BMP header size")?;
                (
                    i64::from(read_i32_le(bytes, 18).ok_or("truncated BMP header")?),
                    i64::from(read_i32_le(bytes, 22).ok_or("truncated BMP header")?),
                    u32::from(read_u16_le(bytes, 28).ok_or("truncated BMP header")?),
                    read_u32_le(bytes, 30).ok_or("truncated BMP header")?,
                    read_u32_le(bytes, 46).unwrap_or(0),
                    4usize,
                    header_size,
                )
            }
            _ => return Err(format!("unsupported BMP header size {}", dib_size)),
        };
    if palette_offset > bytes.len() {
        return Err("truncated BMP header".into());
    }
    if compression != 0 {
        return Err(format!("unsupported BMP compression {}", compression));
    }
    if width <= 0 || height == 0 {
        return Err(format!("invalid BMP dimensions {}x{}", width, height));
    }
    let top_down = height < 0;
    let width_u32 = u32::try_from(width).map_err(|_| "invalid BMP width")?;
    let height_u32 = u32::try_from(height.unsigned_abs())
        .map_err(|_| "invalid BMP height")?;
    validate_dimensions(width_u32, height_u32)?;
    if !matches!(bpp, 8 | 24 | 32) {
        return Err(format!("unsupported BMP bit depth {}", bpp));
    }
    let palette = if bpp == 8 {
        let count = if colors_used == 0 { 256 } else { colors_used };
        if count == 0 || count > 256 {
            return Err(format!("invalid BMP palette size {}", count));
        }
        let palette_bytes = count as usize * palette_entry_size;
        let palette_end = palette_offset
            .checked_add(palette_bytes)
            .ok_or("invalid BMP palette offset")?;
        if palette_end > bytes.len() {
            return Err("truncated BMP palette".into());
        }
        let mut palette = Vec::with_capacity(256);
        for index in 0..count as usize {
            let at = palette_offset + index * palette_entry_size;
            palette.push([bytes[at + 2], bytes[at + 1], bytes[at]]);
        }
        Some(palette)
    } else {
        None
    };
    let width_usize = width_u32 as usize;
    let height_usize = height_u32 as usize;
    let row_stride = ((width_usize * bpp as usize + 31) / 32) * 4;
    let image_bytes = row_stride
        .checked_mul(height_usize)
        .ok_or("invalid BMP image size")?;
    let image_end = pixel_offset
        .checked_add(image_bytes)
        .ok_or("invalid BMP pixel offset")?;
    if image_end > bytes.len() {
        return Err("truncated BMP pixel data".into());
    }
    let mut pixels = Vec::with_capacity(width_usize * height_usize * 4);
    for output_row in 0..height_usize {
        let source_row = if top_down {
            output_row
        } else {
            height_usize - 1 - output_row
        };
        let row_start = pixel_offset + source_row * row_stride;
        match bpp {
            8 => {
                let palette = palette.as_deref().unwrap_or(&[]);
                for column in 0..width_usize {
                    let index = usize::from(bytes[row_start + column]);
                    let entry = palette.get(index).ok_or("BMP palette index out of range")?;
                    pixels.extend_from_slice(&[entry[0], entry[1], entry[2], 255]);
                }
            }
            24 => {
                for column in 0..width_usize {
                    let at = row_start + column * 3;
                    pixels.extend_from_slice(&[
                        bytes[at + 2],
                        bytes[at + 1],
                        bytes[at],
                        255,
                    ]);
                }
            }
            _ => {
                for column in 0..width_usize {
                    let at = row_start + column * 4;
                    pixels.extend_from_slice(&[
                        bytes[at + 2],
                        bytes[at + 1],
                        bytes[at],
                        255,
                    ]);
                }
            }
        }
    }
    Ok(DecodedImage {
        width: width_u32,
        height: height_u32,
        pixels,
        has_alpha: false,
    })
}
#[cfg(test)]
pub(super) fn encode_test_png(
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
    palette: Option<&[u8]>,
    trns: Option<&[u8]>,
) -> Vec<u8> {
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if let Some(palette) = palette {
            encoder.set_palette(palette.to_vec());
        }
        if let Some(trns) = trns {
            encoder.set_trns(trns.to_vec());
        }
        let mut writer = encoder.write_header().expect("PNG test header");
        writer.write_image_data(data).expect("PNG test pixels");
    }
    output
}
#[cfg(test)]
pub(super) fn build_bmp24(width: u32, height: i32, top_down_pixels: &[[u8; 3]]) -> Vec<u8> {
    let height_abs = height.unsigned_abs();
    let stride = ((width as usize * 3 + 3) / 4) * 4;
    let image_size = stride * height_abs as usize;
    let mut bytes = vec![0u8; 54 + image_size];
    bytes[0] = b'B';
    bytes[1] = b'M';
    bytes[2..6].copy_from_slice(&((54 + image_size) as u32).to_le_bytes());
    bytes[10..14].copy_from_slice(&54u32.to_le_bytes());
    bytes[14..18].copy_from_slice(&40u32.to_le_bytes());
    bytes[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    bytes[22..26].copy_from_slice(&height.to_le_bytes());
    bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&24u16.to_le_bytes());
    bytes[34..38].copy_from_slice(&(image_size as u32).to_le_bytes());
    for y in 0..height_abs as usize {
        let source_y = if height < 0 { y } else { height_abs as usize - 1 - y };
        let row = &top_down_pixels[source_y * width as usize..(source_y + 1) * width as usize];
        for (x, rgb) in row.iter().enumerate() {
            let at = 54 + y * stride + x * 3;
            bytes[at] = rgb[2];
            bytes[at + 1] = rgb[1];
            bytes[at + 2] = rgb[0];
        }
    }
    bytes
}
#[cfg(test)]
fn build_bmp8(width: u32, height: u32, palette: &[[u8; 3]], indices: &[u8]) -> Vec<u8> {
    let stride = ((width as usize + 3) / 4) * 4;
    let image_size = stride * height as usize;
    let palette_size = palette.len() * 4;
    let offset = 54 + palette_size;
    let mut bytes = vec![0u8; offset + image_size];
    bytes[0] = b'B';
    bytes[1] = b'M';
    bytes[2..6].copy_from_slice(&((offset + image_size) as u32).to_le_bytes());
    bytes[10..14].copy_from_slice(&(offset as u32).to_le_bytes());
    bytes[14..18].copy_from_slice(&40u32.to_le_bytes());
    bytes[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    bytes[22..26].copy_from_slice(&(height as i32).to_le_bytes());
    bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&8u16.to_le_bytes());
    bytes[34..38].copy_from_slice(&(image_size as u32).to_le_bytes());
    bytes[46..50].copy_from_slice(&(palette.len() as u32).to_le_bytes());
    for (i, rgb) in palette.iter().enumerate() {
        let at = 54 + i * 4;
        bytes[at] = rgb[2];
        bytes[at + 1] = rgb[1];
        bytes[at + 2] = rgb[0];
    }
    for y in 0..height as usize {
        let source_y = height as usize - 1 - y;
        for x in 0..width as usize {
            bytes[offset + y * stride + x] = indices[source_y * width as usize + x];
        }
    }
    bytes
}
#[cfg(test)]
fn build_bmp32(width: u32, height: u32, bgra: &[[u8; 4]]) -> Vec<u8> {
    let image_size = width as usize * height as usize * 4;
    let mut bytes = vec![0u8; 54 + image_size];
    bytes[0] = b'B';
    bytes[1] = b'M';
    bytes[2..6].copy_from_slice(&((54 + image_size) as u32).to_le_bytes());
    bytes[10..14].copy_from_slice(&54u32.to_le_bytes());
    bytes[14..18].copy_from_slice(&40u32.to_le_bytes());
    bytes[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    bytes[22..26].copy_from_slice(&(height as i32).to_le_bytes());
    bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&32u16.to_le_bytes());
    bytes[34..38].copy_from_slice(&(image_size as u32).to_le_bytes());
    for y in 0..height as usize {
        let source_y = height as usize - 1 - y;
        for x in 0..width as usize {
            let pixel = bgra[source_y * width as usize + x];
            let at = 54 + (y * width as usize + x) * 4;
            bytes[at..at + 4].copy_from_slice(&pixel);
        }
    }
    bytes
}
#[cfg(test)]
mod tests {
    use super::*;
    fn minimal_png_header(color_type: u8) -> Vec<u8> {
        vec![
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0,
            1, 0, 0, 0, 1, 8, color_type, 0, 0, 0, 0, 0, 0, 0,
        ]
    }
    #[test]
    fn png_has_transparency_matches_reference_probe() {
        let mut png = minimal_png_header(6);
        assert!(png_has_transparency(&png).unwrap());
        png[25] = 4;
        assert!(png_has_transparency(&png).unwrap());
        png[25] = 2;
        png.extend_from_slice(&[0, 0, 0, 0, b'I', b'D', b'A', b'T', 0, 0, 0, 0]);
        assert!(!png_has_transparency(&png).unwrap());
        png.truncate(33);
        png.extend_from_slice(&[0, 0, 0, 2, b't', b'R', b'N', b'S', 0, 0, 0, 0, 0, 0]);
        assert!(png_has_transparency(&png).unwrap());
        assert!(png_has_transparency(&[1, 2, 3]).is_err());
    }
    #[test]
    fn image_png_decode_color_types_and_alpha() {
        let rgba = encode_test_png(
            2,
            1,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &[10, 20, 30, 0, 40, 50, 60, 128],
            None,
            None,
        );
        let decoded = decode_png(&rgba).unwrap();
        assert!(decoded.has_alpha);
        assert_eq!((decoded.width, decoded.height), (2, 1));
        assert_eq!(decoded.pixels, vec![10, 20, 30, 0, 40, 50, 60, 128]);
        let rgb = encode_test_png(
            1,
            1,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            &[1, 2, 3],
            None,
            None,
        );
        let decoded = decode_png(&rgb).unwrap();
        assert!(!decoded.has_alpha);
        assert_eq!(decoded.pixels, vec![1, 2, 3, 255]);
        let gray = encode_test_png(
            2,
            1,
            png::ColorType::Grayscale,
            png::BitDepth::Eight,
            &[0, 200],
            None,
            None,
        );
        let decoded = decode_png(&gray).unwrap();
        assert!(!decoded.has_alpha);
        assert_eq!(
            decoded.pixels,
            vec![0, 0, 0, 255, 200, 200, 200, 255]
        );
        let gray_alpha = encode_test_png(
            1,
            1,
            png::ColorType::GrayscaleAlpha,
            png::BitDepth::Eight,
            &[77, 33],
            None,
            None,
        );
        let decoded = decode_png(&gray_alpha).unwrap();
        assert!(decoded.has_alpha);
        assert_eq!(decoded.pixels, vec![77, 77, 77, 33]);
        let palette = [
            encode_test_png(
                2,
                1,
                png::ColorType::Indexed,
                png::BitDepth::Eight,
                &[0, 1],
                Some(&[10, 20, 30, 40, 50, 60]),
                None,
            ),
            encode_test_png(
                2,
                1,
                png::ColorType::Indexed,
                png::BitDepth::Eight,
                &[0, 1],
                Some(&[10, 20, 30, 40, 50, 60]),
                Some(&[0, 255]),
            ),
        ];
        let decoded = decode_png(&palette[0]).unwrap();
        assert!(!decoded.has_alpha);
        assert_eq!(
            decoded.pixels,
            vec![10, 20, 30, 255, 40, 50, 60, 255]
        );
        let decoded = decode_png(&palette[1]).unwrap();
        assert!(decoded.has_alpha);
        assert_eq!(decoded.pixels, vec![10, 20, 30, 0, 40, 50, 60, 255]);
    }
    #[test]
    fn image_bmp_decode_rgb24_rgb32_and_palette() {
        let bmp24 = build_bmp24(
            2,
            2,
            &[[10, 20, 30], [40, 50, 60], [70, 80, 90], [100, 110, 120]],
        );
        let decoded = decode_bmp(&bmp24).unwrap();
        assert!(!decoded.has_alpha);
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(
            decoded.pixels,
            vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255
            ]
        );
        let bmp24_top = build_bmp24(2, -2, &[[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]);
        let decoded = decode_bmp(&bmp24_top).unwrap();
        assert_eq!(
            decoded.pixels,
            vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
        );
        let bmp32 = build_bmp32(1, 1, &[[1, 2, 3, 0x7f]]);
        let decoded = decode_bmp(&bmp32).unwrap();
        assert!(!decoded.has_alpha);
        assert_eq!(decoded.pixels, vec![3, 2, 1, 255]);
        let bmp8 = build_bmp8(
            2,
            1,
            &[[30, 20, 10], [60, 50, 40]],
            &[1, 0],
        );
        let decoded = decode_bmp(&bmp8).unwrap();
        assert_eq!(
            decoded.pixels,
            vec![60, 50, 40, 255, 30, 20, 10, 255]
        );
        let mut compressed = bmp24.clone();
        compressed[30..34].copy_from_slice(&3u32.to_le_bytes());
        assert!(decode_bmp(&compressed).is_err());
        assert!(decode_bmp(&bmp24[..40]).is_err());
    }
}
