use march_map::{MapError, RgbImage, read_bmp, write_bmp};

fn image(width: u32, height: u32) -> RgbImage {
    let pixels = (0..width * height)
        .map(|i| [i as u8, (i * 7) as u8, 255 - i as u8])
        .collect();
    RgbImage {
        width,
        height,
        pixels,
    }
}

#[test]
fn round_trips_odd_width() {
    let img = image(3, 2);
    let bytes = write_bmp(&img);
    // 54 header bytes + 2 rows of 9 bytes padded to 12.
    assert_eq!(bytes.len(), 54 + 24);
    assert_eq!(read_bmp(&bytes).unwrap(), img);
}

#[test]
fn rows_are_top_down_in_memory() {
    let img = image(2, 2);
    let bytes = write_bmp(&img);
    // The file is bottom-up: the first stored row is the image's last row,
    // stored as BGR.
    let first = &bytes[54..57];
    let bottom_left = img.pixels[2];
    assert_eq!(first, [bottom_left[2], bottom_left[1], bottom_left[0]]);
}

#[test]
fn top_down_bitmap() {
    let img = image(2, 3);
    let mut bytes = write_bmp(&img);
    // Turn it into a top-down file: negative height, rows reversed.
    bytes[22..26].copy_from_slice(&(-3i32).to_le_bytes());
    let row = 8; // 6 bytes padded to 8
    let data: Vec<u8> = bytes[54..].chunks(row).rev().flatten().copied().collect();
    bytes.truncate(54);
    bytes.extend(data);
    assert_eq!(read_bmp(&bytes).unwrap(), img);
}

#[test]
fn rejects_8_bit() {
    let mut bytes = write_bmp(&image(2, 2));
    bytes[28..30].copy_from_slice(&8u16.to_le_bytes());
    assert!(matches!(read_bmp(&bytes), Err(MapError::Bitmap(_))));
}

#[test]
fn truncated_is_error() {
    let bytes = write_bmp(&image(4, 4));
    assert!(matches!(read_bmp(&bytes[..60]), Err(MapError::Bitmap(_))));
    assert!(matches!(read_bmp(&bytes[..10]), Err(MapError::Bitmap(_))));
}

#[test]
fn indexed_round_trip_odd_width() {
    use march_map::{IndexedImage, read_bmp8, write_bmp8};
    let img = IndexedImage {
        width: 5,
        height: 3,
        palette: (0..=255u8).map(|i| [i, i, i]).collect(),
        pixels: (0..15u8).map(|i| i * 10).collect(),
    };
    let bytes = write_bmp8(&img);
    let back = read_bmp8(&bytes).unwrap();
    assert_eq!(back, img);
    assert_eq!(back.pixels[5], 50, "row 1 starts at index 5 (top-down)");
    // A 24-bit file is refused with a reason.
    let rgb = write_bmp(&image(2, 2));
    assert!(matches!(read_bmp8(&rgb), Err(MapError::Bitmap(_))));
}
