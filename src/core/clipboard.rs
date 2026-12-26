use std::borrow::Cow;

use arboard::{Clipboard, ImageData};
use image::RgbaImage;

pub fn copy_image(img: &RgbaImage) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("初始化系统剪贴板失败: {e}"))?;
    let data = ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: Cow::Borrowed(img.as_raw()),
    };
    clipboard
        .set_image(data)
        .map_err(|e| format!("写入图片到剪贴板失败: {e}"))
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("初始化系统剪贴板失败: {e}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("写入文本到剪贴板失败: {e}"))
}

pub fn read_text() -> Option<String> {
    Clipboard::new().ok().and_then(|mut c| c.get_text().ok())
}
