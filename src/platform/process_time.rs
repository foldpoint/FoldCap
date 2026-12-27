//! 首帧提交后先读取同一时基的当前时间，再查询当前进程的创建时间。
//! 读取失败或系统时间倒退时返回 None，不能用进入 main 的时刻替代。

#[cfg(target_os = "macos")]
pub(crate) fn process_age_ms() -> Option<u64> {
    use std::mem::{MaybeUninit, size_of};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: 缓冲区类型和大小与 PROC_PIDTBSDINFO 匹配，仅在完整写入后读取。
    let info = unsafe {
        if libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return None;
        }
        info.assume_init()
    };
    if info.pbi_start_tvsec == 0 || info.pbi_start_tvusec >= 1_000_000 {
        return None;
    }
    let start =
        Duration::from_secs(info.pbi_start_tvsec) + Duration::from_micros(info.pbi_start_tvusec);
    now.checked_sub(start)?.as_millis().try_into().ok()
}

#[cfg(windows)]
pub(crate) fn process_age_ms() -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    fn ticks(time: FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    let mut now = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let [mut start, mut exit, mut kernel, mut user] = [now; 4];
    // SAFETY: 当前进程伪句柄无需关闭，各输出参数都是独立的 FILETIME。
    unsafe {
        GetSystemTimeAsFileTime(&mut now);
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut start,
            &mut exit,
            &mut kernel,
            &mut user,
        ) == 0
        {
            return None;
        }
    }
    let start = ticks(start);
    if start == 0 {
        return None;
    }
    // FILETIME 以 100 ns 为单位，两个接口在 Windows 7 均可用。
    Some(ticks(now).checked_sub(start)? / 10_000)
}

#[cfg(target_os = "linux")]
pub(crate) fn process_age_ms() -> Option<u64> {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime 写入有效的 timespec，sysconf 无指针参数。
    let hz = unsafe {
        if libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) != 0 {
            return None;
        }
        libc::sysconf(libc::_SC_CLK_TCK)
    };
    let now_ns =
        u128::try_from(now.tv_sec).ok()? * 1_000_000_000 + u128::try_from(now.tv_nsec).ok()?;
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    linux_age_ms(&stat, hz.try_into().ok()?, now_ns)
}

#[cfg(any(target_os = "linux", test))]
fn linux_age_ms(stat: &str, hz: u64, now_ns: u128) -> Option<u64> {
    // comm（字段 2）中允许空格和右括号。末尾右括号后的第 20 项为 starttime。
    let ticks = stat
        .rsplit_once(')')?
        .1
        .split_ascii_whitespace()
        .nth(19)?
        .parse::<u64>()
        .ok()?;
    let start_ns = (u128::from(ticks) * 1_000_000_000).checked_div(u128::from(hz))?;
    (now_ns.checked_sub(start_ns)? / 1_000_000).try_into().ok()
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub(crate) fn process_age_ms() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    #[test]
    fn reads_current_process_creation_time() {
        let age = process_age_ms().expect("OS process creation time");
        assert!(
            age < 86_400_000,
            "unexpected age for a test process: {age} ms"
        );
    }

    #[test]
    fn linux_stat_uses_start_ticks_and_handles_unavailable_times() {
        let stat = "9 (a ) b) S 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 125 23";
        assert_eq!(linux_age_ms(stat, 100, 1_257_999_999), Some(7));
        assert_eq!(linux_age_ms(stat, 100, 1_250_000_000), Some(0));
        assert_eq!(linux_age_ms(stat, 100, 1_249_999_999), None);
        assert_eq!(linux_age_ms(stat, 0, 1_250_000_000), None);
        assert_eq!(linux_age_ms("9 (a) S", 100, 1_250_000_000), None);
    }
}
