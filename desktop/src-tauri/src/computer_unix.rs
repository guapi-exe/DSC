//! Optional v3 hardware data. No command execution or administrator access.
use super::Sensors;
use std::ffi::CStr;

fn model(raw: &str) -> Option<String> {
    // Firmware accepts at most 32 printable ASCII bytes.
    let s: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(32)
        .collect();
    (!s.trim().is_empty()).then(|| s.trim().to_string())
}
fn disk(root: &CStr) -> Option<(u64, u64)> {
    let mut buf = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: root is NUL terminated and statvfs initializes buf on success.
    let st = unsafe {
        if libc::statvfs(root.as_ptr(), buf.as_mut_ptr()) != 0 {
            return None;
        }
        buf.assume_init()
    };
    let block = if st.f_frsize > 0 {
        st.f_frsize
    } else {
        st.f_bsize
    } as u128;
    let total = (st.f_blocks as u128 * block) >> 20;
    let used = (st.f_blocks.checked_sub(st.f_bfree)? as u128 * block) >> 20;
    (1..=100_000_000_000_000u128)
        .contains(&total)
        .then_some((used as u64, total as u64))
}

#[cfg(target_os = "linux")]
fn cpu_temp(dir: &std::path::Path) -> Option<u32> {
    use std::fs::read_to_string as read;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let file = match read(path.join("name")).ok()?.trim() {
                "coretemp" | "cpu_thermal" | "cpu-thermal" => "temp1_input",
                // Tctl is a fan control target. Only present Tdie as a temperature.
                "k10temp" if read(path.join("temp2_label")).ok()?.trim() == "Tdie" => "temp2_input",
                _ => return None,
            };
            let mc: u32 = read(path.join(file)).ok()?.trim().parse().ok()?;
            (1..=150_000).contains(&mc).then(|| (mc + 500) / 1000)
        })
        .max()
}
#[cfg(target_os = "linux")]
pub(super) fn sample() -> Sensors {
    use std::fs::read_to_string as read;
    let cpu = read("/proc/cpuinfo").unwrap_or_default();
    let field = |key: &str| {
        cpu.lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim())
    };
    let cpu_mhz = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|v| v / 1000)
        .or_else(|| field("cpu MHz")?.split('.').next()?.parse().ok())
        .filter(|v| (1..=30000).contains(v));
    Sensors {
        cpu_name: field("model name")
            .or_else(|| field("Hardware"))
            .and_then(model),
        cpu_mhz,
        cpu_temp: cpu_temp(std::path::Path::new("/sys/class/hwmon")),
        uptime: read("/proc/uptime")
            .ok()
            .and_then(|v| v.split('.').next()?.parse().ok()),
        disk: disk(c"/"),
        ..Default::default()
    }
}

#[cfg(target_os = "macos")]
pub(super) fn sample() -> Sensors {
    fn sysctl(key: &CStr, buf: &mut [u8]) -> Option<usize> {
        let mut n = buf.len();
        // SAFETY: sysctl is read-only with a valid key and a bounded output buffer.
        let rc = unsafe {
            libc::sysctlbyname(
                key.as_ptr(),
                buf.as_mut_ptr().cast(),
                &mut n,
                std::ptr::null_mut(),
                0,
            )
        };
        (rc == 0 && n <= buf.len()).then_some(n)
    }
    let mut brand = [0u8; 256];
    let cpu_name = sysctl(c"machdep.cpu.brand_string", &mut brand)
        .and_then(|n| model(&String::from_utf8_lossy(&brand[..n])));
    // kern.boottime starts with a 64-bit time_t on supported 64-bit Macs.
    let mut boot = [0u8; std::mem::size_of::<libc::timeval>()];
    let uptime = sysctl(c"kern.boottime", &mut boot).and_then(|n| {
        let start = u64::from_ne_bytes(boot[..n].get(..8)?.try_into().ok()?);
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs()
            .checked_sub(start)
    });
    Sensors {
        cpu_name,
        uptime,
        disk: disk(c"/System/Volumes/Data").or_else(|| disk(c"/")),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_readings_fit_screen_protocol() {
        assert_eq!(model("  Apple   M4 Pro\0").as_deref(), Some("Apple M4 Pro"));
        assert_eq!(model("\t温度\0"), None);
        let (used, total) = disk(c"/").unwrap();
        assert!(used <= total && total > 0);
        assert!(sample().uptime.is_some());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn ignores_amd_control_offsets_and_unrelated_probes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("hwmon1");
        std::fs::create_dir(&dir).unwrap();
        let save = |key: &str, v: &str| std::fs::write(dir.join(key), v).unwrap();
        save("name", "nvme");
        save("temp1_input", "69000");
        assert_eq!(cpu_temp(tmp.path()), None);
        save("name", "k10temp");
        assert_eq!(cpu_temp(tmp.path()), None);
        save("temp2_label", "Tdie\n");
        save("temp2_input", "49500");
        assert_eq!(cpu_temp(tmp.path()), Some(50));
        save("temp2_input", "180000");
        assert_eq!(cpu_temp(tmp.path()), None);
    }
}
