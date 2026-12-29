//! Linux counters already exposed to this user. No external tools, writes or
//! privileged performance events. Treat an unsupported sensor as missing.
use super::super::gpu::Driver;
use super::{gpu_name, Drives, Gpu, Sensors};
use std::{
    fs::{read_dir, read_to_string as read},
    path::Path,
};

pub(super) struct Native {
    nvml: Option<Driver>,
}

impl Default for Native {
    fn default() -> Self {
        let nvml = Path::new("/proc/driver/nvidia/version")
            .exists()
            .then(Driver::open)
            .flatten();
        Self { nvml }
    }
}
impl Native {
    pub(super) fn read(&mut self, s: &mut Sensors, drives: &mut Drives) -> Gpu {
        disks(Path::new("/sys/block"), drives);
        cpu_probes(Path::new("/sys/class/hwmon"), s);
        if let Some(driver) = &self.nvml {
            let gpu = driver.sample();
            if gpu.model.is_some() || gpu.load.is_some() || gpu.ram.is_some() {
                return gpu;
            }
        }
        graphics(Path::new("/sys/class/drm"), s)
    }
}

fn disks(root: &Path, drives: &mut Drives) {
    // /sys/block lists whole devices. Excluding virtual devices also avoids
    // counting the same read twice via LVM, dm-crypt and RAID layers.
    for entry in read_dir(root).into_iter().flatten().flatten() {
        let dir = entry.path();
        if !dir.join("device").exists() || dir.join("partition").exists() {
            continue;
        }
        let Ok(stats) = read(dir.join("stat")) else {
            continue;
        };
        let mut f = stats.split_whitespace();
        let bytes = |v: &str| v.parse::<u64>().ok()?.checked_mul(512);
        if let (Some(a), Some(b)) = (f.nth(2).and_then(bytes), f.nth(3).and_then(bytes)) {
            drives.insert(entry.file_name().to_string_lossy().into_owned(), (a, b));
        }
    }
}

fn counter(root: &Path, name: &str) -> Option<u64> {
    read(root.join(name)).ok()?.trim().parse().ok()
}
fn value(root: &Path, name: &str, unit: u64, max: u32) -> Option<u32> {
    let n = counter(root, name)?.checked_add(unit / 2)? / unit;
    (n <= max as u64).then_some(n as u32)
}
fn cpu_probes(root: &Path, s: &mut Sensors) {
    for entry in read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = read(path.join("name")).unwrap_or_default();
        if name.trim() == "amd_energy" {
            continue;
        }
        for file in read_dir(&path).into_iter().flatten().flatten() {
            let file_name = file.file_name();
            let Some(key) = file_name.to_str().and_then(|s| s.strip_suffix("_label")) else {
                continue;
            };
            if !key.starts_with("fan") && !key.starts_with("in") && !key.starts_with("power") {
                continue;
            }
            let Ok(text) = read(file.path()) else {
                continue;
            };
            let label = text.trim().to_ascii_lowercase();
            let input = format!("{key}_input");
            match label.as_str() {
                "cpu" | "cpu fan" | "cpu_fan" | "cpu fan speed" if key.starts_with("fan") => {
                    s.cpu_fan = s.cpu_fan.or_else(|| value(&path, &input, 1, 30000))
                }
                "vcore" | "cpu vcore" | "vddcore" | "vcore voltage" if key.starts_with("in") => {
                    s.cpu_mv = s
                        .cpu_mv
                        .or_else(|| value(&path, &input, 1, 3000).filter(|&x| x > 0))
                }
                "cpu package" | "package power" | "cpu power" if key.starts_with("power") => {
                    s.cpu_power = s.cpu_power.or_else(|| {
                        value(&path, &input, 1000, 2_000_000)
                            .or_else(|| value(&path, &format!("{key}_average"), 1000, 2_000_000))
                    })
                }
                _ => (),
            }
        }
    }
}

fn clocks(text: &str) -> (Option<u32>, Option<u32>) {
    let mut current = None;
    let mut peak = None;
    for line in text.lines() {
        let Some((_, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim().to_ascii_lowercase();
        let Some(mhz) = v
            .split_once("mhz")
            .and_then(|(n, _)| n.trim().parse::<u32>().ok())
            .filter(|&v| v <= 60000)
        else {
            continue;
        };
        if v.ends_with('*') {
            current = Some(mhz);
        }
        peak = peak.max(Some(mhz));
    }
    (current, peak.filter(|&n| n != 0))
}

fn graphics(root: &Path, s: &mut Sensors) -> Gpu {
    let mut candidates: Vec<_> = read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let index = entry
                .file_name()
                .to_str()?
                .strip_prefix("card")?
                .parse::<u32>()
                .ok()?;
            let card = entry.path();
            let dir = card.join("device");
            if read(dir.join("power/runtime_status")).is_ok_and(|v| v.trim() == "suspended") {
                return None;
            }
            let maker = match read(dir.join("vendor")).ok()?.trim() {
                "0x1002" => "AMD Radeon",
                "0x8086" => "Intel Graphics",
                "0x10de" => "NVIDIA",
                _ => return None,
            };
            let product = read(dir.join("product_name"))
                .ok()
                .and_then(|v| gpu_name(&v));
            let mut gpu = Gpu {
                model: product.or_else(|| gpu_name(maker)),
                ..Default::default()
            };
            gpu.load = counter(&dir, "gpu_busy_percent").filter(|&n| n <= 100);
            if let (Some(used), Some(total)) = (
                counter(&dir, "mem_info_vram_used"),
                counter(&dir, "mem_info_vram_total"),
            ) {
                if total >= 1 << 20 && total < 1 << 48 && used <= total {
                    gpu.ram = Some((used >> 20, total >> 20));
                }
            }
            (gpu.clock, gpu.clock_limit) =
                clocks(&read(dir.join("pp_dpm_sclk")).unwrap_or_default());
            gpu.mem_clock = clocks(&read(dir.join("pp_dpm_mclk")).unwrap_or_default()).0;
            if maker == "Intel Graphics" {
                gpu.clock = value(&card, "gt_cur_freq_mhz", 1, 60000)
                    .or_else(|| value(&card, "gt/gt0/rps_cur_freq_mhz", 1, 60000));
                gpu.clock_limit = value(&card, "gt_max_freq_mhz", 1, 60000)
                    .or_else(|| value(&card, "gt/gt0/rps_max_freq_mhz", 1, 60000));
            }
            let mut fan = None;
            for probe in read_dir(dir.join("hwmon")).into_iter().flatten().flatten() {
                let hw = probe.path();
                gpu.temp = gpu.temp.or_else(|| value(&hw, "temp1_input", 1000, 150));
                gpu.clock = gpu
                    .clock
                    .or_else(|| value(&hw, "freq1_input", 1_000_000, 60000));
                gpu.mem_clock = gpu
                    .mem_clock
                    .or_else(|| value(&hw, "freq2_input", 1_000_000, 60000));
                gpu.power = gpu.power.or_else(|| {
                    value(&hw, "power1_average", 1000, 3_000_000)
                        .or_else(|| value(&hw, "power1_input", 1000, 3_000_000))
                });
                fan = fan.or_else(|| value(&hw, "fan1_input", 1, 30000));
            }
            Some((index, gpu, fan))
        })
        .collect();
    // Use the same adapter for all fields, preferring a device with real load
    // counters. The lowest card number wins a tie regardless of enumeration.
    candidates.sort_by_key(|(i, g, _)| (g.load.is_none(), g.ram.is_none(), *i));
    if let Some((_, gpu, fan)) = candidates.first() {
        s.gpu_fan = *fan;
        *gpu
    } else {
        Gpu::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};
    #[test]
    fn one_adapter_at_a_time_and_correct_sensor_units() {
        let root = tempfile::tempdir().unwrap();
        let card = root.path().join("card1/device");
        let hw = card.join("hwmon/hwmon5");
        create_dir_all(&hw).unwrap();
        for (name, value) in [
            ("vendor", "0x1002\n"),
            ("mem_info_vram_total", "8589934592"),
            ("mem_info_vram_used", "536870912"),
            ("gpu_busy_percent", "73"),
            ("pp_dpm_sclk", "0: 500Mhz\n1: 1732Mhz *\n2: 2210Mhz\n"),
            ("pp_dpm_mclk", "0: 1000MHz *\n"),
        ] {
            write(card.join(name), value).unwrap();
        }
        for (name, value) in [
            ("temp1_input", "64200"),
            ("fan1_input", "753"),
            ("power1_average", "81200000"),
        ] {
            write(hw.join(name), value).unwrap();
        }
        let intel = root.path().join("card0/device");
        create_dir_all(&intel).unwrap();
        write(intel.join("vendor"), "0x8086").unwrap();
        let mut s = Sensors::default();
        let g = graphics(root.path(), &mut s);
        assert_eq!(
            (g.load, g.temp, g.power, s.gpu_fan),
            (Some(73), Some(64), Some(81200), Some(753))
        );
        assert_eq!(
            (g.clock, g.clock_limit, g.mem_clock),
            (Some(1732), Some(2210), Some(1000))
        );
        assert_eq!(g.ram, Some((512, 8192)));
        create_dir_all(card.join("power")).unwrap();
        write(card.join("power/runtime_status"), "suspended").unwrap();
        let g = graphics(root.path(), &mut s);
        assert_eq!((g.load, g.temp, g.ram, s.gpu_fan), (None, None, None, None));
    }
    #[test]
    fn counts_whole_disks_and_ignores_device_mapper() {
        let root = tempfile::tempdir().unwrap();
        create_dir_all(root.path().join("nvme0n1/device")).unwrap();
        create_dir_all(root.path().join("dm-0")).unwrap();
        for name in ["nvme0n1", "dm-0"] {
            write(
                root.path().join(name).join("stat"),
                "12 0 8 17 21 0 32 89 0 0 0",
            )
            .unwrap();
        }
        let mut drives = Drives::new();
        disks(root.path(), &mut drives);
        assert_eq!(drives, Drives::from([("nvme0n1".into(), (4096, 16384))]));
    }
}
