// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../src/fast_sqrt.rs"]
mod fast_sqrt;
#[path = "../src/solid_geometry.rs"]
mod solid_geometry;

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("expected Java solid geometry trace")?;
    let data = std::fs::read(input)?;
    let (width, height) = (u32_at(&data, 0) as usize, u32_at(&data, 4) as usize);
    let samples = u32_at(&data, 8) as usize;
    assert_eq!((width, height), (41, 33));
    assert!(samples > width * height);
    assert_eq!(data.len(), 12 + samples * 40 + width * height * 18);
    let mut raster = solid_geometry::SolidGeometry::new(width, height);
    for row in data[12..12 + samples * 40].as_chunks::<40>().0 {
        let x = u32_at(row, 0) as usize;
        let y = u32_at(row, 4) as usize;
        let f64_at = |offset| f64::from_be_bytes(row[offset..offset + 8].try_into().unwrap());
        raster.plot(x, y, f64_at(8), [f64_at(16), f64_at(24), f64_at(32)]);
    }
    let (mut occupied, mut normals) = (0, 0);
    for (i, row) in data[12 + samples * 40..]
        .as_chunks::<18>()
        .0
        .iter()
        .enumerate()
    {
        let (x, y) = (i % width, i / width);
        let depth = raster.depth_at(x, y);
        let normal = raster.normal_at(x, y);
        let detail = format!("at ({x}, {y})");
        assert_eq!(u8::from(depth.is_some()), row[0], "depth presence {detail}");
        assert_eq!(
            depth.unwrap_or(0.0).to_bits(),
            u32_at(row, 1),
            "depth {detail}"
        );
        assert_eq!(
            u8::from(normal.is_some()),
            row[5],
            "normal presence {detail}"
        );
        assert_eq!(
            normal.unwrap_or([0.0; 3]).map(f32::to_bits),
            [u32_at(row, 6), u32_at(row, 10), u32_at(row, 14)],
            "normal {detail}"
        );
        occupied += usize::from(depth.is_some());
        normals += usize::from(normal.is_some());
    }
    assert!(normals > 0 && normals < occupied && occupied < width * height);
    println!("Solid geometry: {samples} samples, {} bins, {occupied} depths and {normals} normals match Java bit-for-bit", width * height);
    Ok(())
}
