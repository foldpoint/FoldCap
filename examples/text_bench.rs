//! Run once per process. Optional first argument saves a rendering sample after profiling.
use foldcap::core::text::{draw_text, measure_text};
use std::time::Instant;
use tiny_skia::{Color, Pixmap};

#[cfg(target_os = "macos")]
fn memory() -> (u64, u64) {
    // SAFETY: Both calls write to correctly sized, live output structures.
    unsafe {
        let mut task: libc::proc_taskinfo = std::mem::zeroed();
        let len = size_of_val(&task) as i32;
        assert_eq!(
            libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDTASKINFO,
                0,
                (&raw mut task).cast(),
                len
            ),
            len
        );
        let mut usage = std::mem::zeroed();
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, &mut usage), 0);
        (task.pti_resident_size, usage.ru_maxrss as u64)
    }
}

#[cfg(not(target_os = "macos"))]
fn memory() -> (&'static str, &'static str) {
    ("unmeasured", "unmeasured")
}

fn main() {
    const LINE: &str =
        "文字标注中（支持中文输入法 / Cmd+V 粘贴）· Enter 完成 · Shift+Enter 换行 · Esc 结束";
    let mut canvas = Pixmap::new(1200, 180).unwrap();
    canvas.fill(Color::from_rgba8(32, 36, 44, 255));
    let before = memory();
    let start = Instant::now();
    std::hint::black_box(measure_text("", 16.0));
    let load = start.elapsed();
    let loaded = memory();
    let start = Instant::now();
    draw_text(&mut canvas, LINE, 12., 10., 16., Color::WHITE);
    let first = start.elapsed();
    let drawn = memory();
    let start = Instant::now();
    for _ in 0..100 {
        draw_text(&mut canvas, LINE, 12., 10., 16., Color::WHITE);
    }
    let repeat = start.elapsed() / 100;
    println!(
        "load={load:?} draw={first:?} repeat={repeat:?} (rss,peak) bytes: before={before:?} loaded={loaded:?} drawn={drawn:?}"
    );
    if let Some(path) = std::env::args_os().nth(1) {
        canvas.fill(Color::from_rgba8(32, 36, 44, 255));
        draw_text(&mut canvas, LINE, 12., 10., 16., Color::WHITE);
        for (y, px) in [(42., 14.), (76., 28.), (124., 35.5)] {
            let committed = "截图 1920 × 1080  FoldCap Agjp  预编辑 ";
            let offset = measure_text(committed, px).0;
            draw_text(&mut canvas, committed, 12., y, px, Color::WHITE);
            draw_text(
                &mut canvas,
                "zhong'wen 中文",
                12. + offset,
                y,
                px,
                Color::from_rgba8(115, 202, 255, 255),
            );
            println!("px={px} offset={offset}");
        }
        canvas.save_png(path).unwrap();
    }
}
