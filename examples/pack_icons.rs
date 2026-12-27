use std::fs;
use std::io::Cursor;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::Command;

use image::imageops::FilterType;
use image::{ImageFormat, Rgba, RgbaImage};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_path = root.join("assets/foldcap-icon-dark.jpg");
    let out_dir = root.join("assets/icons");
    fs::create_dir_all(&out_dir).expect("create assets/icons");

    let img = image::open(&src_path).expect("open source icon").to_rgba8();
    let (w, h) = img.dimensions();
    assert!(
        w >= 128 && h >= 128,
        "source icon must be at least 128x128, got {w}x{h}"
    );

    // 仅沿中心带定位深色圆角方块真实边线（避开底部柔和投影，保证严格 1:1 正方形裁切）
    let (mut min_x, mut max_x) = (w, 0_u32);
    for y in (h / 2 - 40)..(h / 2 + 40) {
        for x in 0..w {
            let p = img.get_pixel(x, y).0;
            let lum = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            if lum < 165.0 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    let mut min_y = h;
    for x in (w / 2 - 40)..(w / 2 + 40) {
        for y in 0..h {
            let p = img.get_pixel(x, y).0;
            let lum = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            if lum < 165.0 {
                min_y = min_y.min(y);
                break;
            }
        }
    }
    assert!(
        max_x > min_x && min_y < h,
        "failed to locate dark icon tile bounds"
    );
    let side = (max_x - min_x + 1).min(h - min_y);
    println!("source={w}x{h}, exact square tile=({min_x},{min_y}) {side}x{side}");

    // 裁切严格正方形主体并缩放到 macOS HIG 标准 824x824 实心区（置于 1024x1024 透明画布居中）
    let cropped = image::imageops::crop_imm(&img, min_x, min_y, side, side).to_image();
    let mut tile = image::imageops::resize(&cropped, 824, 824, FilterType::Lanczos3);

    // 贴合原图圆角曲率的连续超椭圆透明遮罩（n=4.2，内收 4px 彻底去浅色抗锯齿边）
    let half = 412.0_f64;
    let rx = half - 4.0;
    let n = 4.2_f64;
    for y in 0..824 {
        let dy = ((y as f64 + 0.5) - half).abs() / rx;
        let dy_n = dy.powf(n);
        for x in 0..824 {
            let dx = ((x as f64 + 0.5) - half).abs() / rx;
            let val = (dx.powf(n) + dy_n).powf(1.0 / n);
            let dist_px = (1.0 - val) * rx;
            let alpha = ((dist_px + 0.75) / 1.5).clamp(0.0, 1.0);
            let px = tile.get_pixel_mut(x, y);
            px.0[3] = (alpha * 255.0).round() as u8;
        }
    }

    // 1. 输出标准 1024x1024 透明 macOS 主图标
    let mut canvas = RgbaImage::from_pixel(1024, 1024, Rgba([0, 0, 0, 0]));
    image::imageops::overlay(&mut canvas, &tile, 100, 100);
    canvas
        .save(out_dir.join("icon-1024.png"))
        .expect("save icon-1024.png");

    // 2. 输出紧贴 512x512 透明图标（供 Windows / Linux / README / Favicon 使用）
    let tight = image::imageops::resize(&tile, 512, 512, FilterType::Lanczos3);
    tight
        .save(out_dir.join("icon-512-tight.png"))
        .expect("save icon-512-tight.png");

    // 3. 在 macOS 上调用原生 iconutil 生成多分辨率 .icns
    #[cfg(target_os = "macos")]
    {
        let iconset = out_dir.join("AppIcon.iconset");
        let _ = fs::remove_dir_all(&iconset);
        fs::create_dir_all(&iconset).expect("create iconset");
        let specs = [
            (16, "icon_16x16.png"),
            (32, "icon_16x16@2x.png"),
            (32, "icon_32x32.png"),
            (64, "icon_32x32@2x.png"),
            (128, "icon_128x128.png"),
            (256, "icon_128x128@2x.png"),
            (256, "icon_256x256.png"),
            (512, "icon_256x256@2x.png"),
            (512, "icon_512x512.png"),
            (1024, "icon_512x512@2x.png"),
        ];
        for (sz, fname) in specs {
            let resized = image::imageops::resize(&canvas, sz, sz, FilterType::Lanczos3);
            resized.save(iconset.join(fname)).expect("save iconset png");
        }
        let status = Command::new("iconutil")
            .args([
                "-c",
                "icns",
                iconset.to_str().unwrap(),
                "-o",
                out_dir.join("AppIcon.icns").to_str().unwrap(),
            ])
            .status()
            .expect("run iconutil");
        assert!(status.success(), "iconutil failed");
        let _ = fs::remove_dir_all(&iconset);
    }

    // 4. 生成多尺寸 Windows .ico（内嵌 PNG 帧，原生支持 Win7+ 高清 Alpha 通道）
    write_png_ico(
        &tight,
        &[16, 32, 48, 64, 128, 256],
        &out_dir.join("AppIcon.ico"),
    );

    for entry in fs::read_dir(&out_dir).unwrap() {
        let p = entry.unwrap().path();
        println!(
            "generated: {} ({} bytes)",
            p.display(),
            fs::metadata(&p).unwrap().len()
        );
    }
}

fn write_png_ico(src: &RgbaImage, sizes: &[u32], out_path: &Path) {
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let resized = image::imageops::resize(src, sz, sz, FilterType::Lanczos3);
        let mut buf = Cursor::new(Vec::new());
        resized
            .write_to(&mut buf, ImageFormat::Png)
            .expect("encode ico png frame");
        frames.push((sz, buf.into_inner()));
    }

    let count = frames.len() as u16;
    let mut ico = Vec::new();
    // ICONDIR header (6 bytes)
    ico.extend_from_slice(&0_u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1_u16.to_le_bytes()); // type = ICO
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6_u32 + (frames.len() as u32) * 16;
    for (sz, data) in &frames {
        let dim = if *sz >= 256 { 0_u8 } else { *sz as u8 };
        ico.push(dim); // width
        ico.push(dim); // height
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1_u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32_u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &frames {
        ico.extend_from_slice(data);
    }
    fs::write(out_path, ico).expect("write AppIcon.ico");
}
