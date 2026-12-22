//! Only system-wide counters leave the computer. Rebase on suspend, interface
//! churn and counter resets; an unavailable counter is never reported as zero.
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::Instant,
};

#[cfg(windows)]
#[path = "computer_gpu.rs"]
mod gpu;
#[cfg(windows)]
#[path = "computer_windows.rs"]
mod host;
#[derive(Clone, Default)]
struct Sensors {
    cpu_name: Option<String>,
    cpu_mhz: Option<u64>,
    cpu_temp: Option<u32>,
    cpu_fan: Option<u32>,
    gpu_fan: Option<u32>,
    cpu_power: Option<u32>,
    cpu_mv: Option<u32>,
    ram_speed: Option<u32>,
    uptime: Option<u64>,
    disk: Option<(u64, u64)>,
    disk_read: Option<u64>,
    disk_write: Option<u64>,
}

#[derive(Default, Clone, Copy)]
struct Gpu {
    load: Option<u64>,
    ram: Option<(u64, u64)>,
    temp: Option<u32>,
    clock: Option<u32>,
    clock_limit: Option<u32>,
    mem_clock: Option<u32>,
    power: Option<u32>,
    model: Option<[u8; 32]>,
}

#[cfg(windows)]
fn hardware() -> (Gpu, Sensors) {
    use std::time::Duration;
    struct Cache {
        requested: Instant,
        running: bool,
        latest: Option<(Instant, Gpu, Sensors)>,
        retry: Option<Instant>,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let now = Instant::now();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(Cache {
            requested: now,
            running: false,
            latest: None,
            retry: None,
        })
    });
    let lock = move || cache.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = lock();
    state.requested = now;
    if !state.running && state.retry.is_none_or(|t| now >= t) {
        state.running = true;
        // On a hybrid laptop waking a GPU can take seconds. Do that outside
        // the sampler lock and release the driver once previews and pushes stop.
        if std::thread::Builder::new()
            .name("dsc-sensors".into())
            .spawn(move || {
                let driver = gpu::Driver::open();
                let mut system = host::Host::new();
                loop {
                    let sample = driver.as_ref().map(|d| d.sample()).unwrap_or_default();
                    let readings = system.sample();
                    {
                        let mut s = lock();
                        if s.requested.elapsed() > Duration::from_secs(5) {
                            s.running = false;
                            s.latest = None;
                            break;
                        }
                        s.latest = Some((Instant::now(), sample, readings));
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            })
            .is_err()
        {
            state.running = false;
            state.retry = Some(now + Duration::from_secs(30));
        }
    }
    state
        .latest
        .as_ref()
        .filter(|(at, _, _)| at.elapsed() < Duration::from_secs(3))
        .map(|(_, g, s)| (*g, s.clone()))
        .unwrap_or_default()
}
#[cfg(any(target_os="linux",target_os="macos"))]
#[path = "computer_unix.rs"]
mod unix;
#[cfg(any(target_os="linux",target_os="macos"))]
fn hardware() -> (Gpu, Sensors) {
    (Gpu::default(), unix::sample())
}
#[cfg(not(any(windows,target_os="linux",target_os="macos")))]
fn hardware() -> (Gpu, Sensors) {
    Default::default()
}

#[derive(Default)]
struct Counters {
    cpu: Option<(u64, u64)>, // total, idle
    ram: Option<(u64, u64)>, // used, total in MiB
    links: BTreeMap<String, (u64, u64)>,
}
#[cfg(windows)]
fn counters() -> Counters {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};
    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        length: u32,
        load: u32,
        total: u64,
        available: u64,
        other: [u64; 5],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        fn GlobalMemoryStatusEx(status: *mut Memory) -> i32;
    }
    let mut c = Counters::default();
    let (mut idle, mut kernel, mut user) = (0, 0, 0);
    let mut mem = Memory {
        length: std::mem::size_of::<Memory>() as u32,
        ..Default::default()
    };
    // Each pointer is an initialized, writable ABI-sized output. The interface
    // table owns its variable-length rows until FreeMibTable below.
    unsafe {
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
            c.cpu = Some((kernel + user, idle));
        }
        if GlobalMemoryStatusEx(&mut mem) != 0 {
            c.ram = Some(((mem.total - mem.available) >> 20, mem.total >> 20));
        }
        let mut table = std::ptr::null_mut();
        if GetIfTable2(&mut table) == 0 && !table.is_null() {
            let ptr = std::ptr::addr_of!((*table).Table)
                .cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>();
            for row in std::slice::from_raw_parts(ptr, (*table).NumEntries as usize) {
                if row.OperStatus == 1
                    && matches!(row.Type, 6 | 71 | 243 | 244)
                    && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
                {
                    c.links.insert(
                        row.InterfaceIndex.to_string(),
                        (row.InOctets, row.OutOctets),
                    );
                }
            }
            FreeMibTable(table.cast());
        }
    }
    c
}
#[cfg(target_os = "linux")]
fn counters() -> Counters {
    use std::fs::read_to_string;
    let mut c = Counters::default();
    if let Ok(stat) = read_to_string("/proc/stat") {
        let fields: Vec<u64> = stat
            .lines()
            .next()
            .unwrap_or("")
            .split_whitespace()
            .skip(1)
            .take(8)
            .filter_map(|n| n.parse().ok())
            .collect();
        if fields.len() >= 5 {
            c.cpu = Some((fields.iter().sum(), fields[3] + fields[4]));
        }
    }
    if let Ok(mem) = read_to_string("/proc/meminfo") {
        let field = |key: &str| {
            mem.lines()
                .find_map(|l| l.strip_prefix(key))?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        };
        if let (Some(t), Some(f)) = (field("MemTotal:"), field("MemAvailable:")) {
            c.ram = Some((t.saturating_sub(f) / 1024, t / 1024));
        }
    }
    if let Ok(dev) = read_to_string("/proc/net/dev") {
        for line in dev.lines() {
            let Some((name, bytes)) = line.split_once(':') else {
                continue;
            };
            let name = name.trim();
            if name == "lo"
                || !std::path::Path::new(&format!("/sys/class/net/{name}/device")).exists()
            {
                continue;
            }
            let mut fields = bytes.split_whitespace();
            if let (Some(rx), Some(tx)) = (fields.next(), fields.nth(7)) {
                if let (Ok(a), Ok(b)) = (rx.parse(), tx.parse()) {
                    c.links.insert(name.to_string(), (a, b));
                }
            }
        }
    }
    c
}
#[cfg(target_os = "macos")]
fn counters() -> Counters {
    let mut c = Counters::default();
    // HOST_CPU_LOAD_INFO and HOST_VM_INFO64 use units of 32-bit words.
    unsafe {
        extern "C" {
            fn mach_port_deallocate(task: u32, port: u32) -> i32;
            fn host_statistics64(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
            fn host_statistics(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
        }
        let host = libc::mach_host_self();
        let mut ticks = [0u32; 4];
        let mut count = 4;
        if host_statistics(host, 3, ticks.as_mut_ptr().cast(), &mut count) == 0 && count == 4 {
            c.cpu = Some((ticks.iter().map(|&v| v as u64).sum(), ticks[2] as u64));
        }
        let mut vm = [0u64; 64];
        let mut words = 128;
        let mut total = 0u64;
        let mut len = 8usize;
        if host_statistics64(host, 4, vm.as_mut_ptr().cast(), &mut words) == 0
            && words >= 4
            && libc::sysctlbyname(
                b"hw.memsize\0".as_ptr().cast(),
                (&mut total as *mut u64).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            ) == 0
        {
            let pages = vm.as_ptr().cast::<u32>();
            let free = *pages as u64 + *pages.add(2) as u64;
            let page = libc::sysconf(libc::_SC_PAGESIZE);
            if page > 0 {
                c.ram = Some((total.saturating_sub(free * page as u64) >> 20, total >> 20));
            }
        }
        #[allow(deprecated)]
        mach_port_deallocate(libc::mach_task_self(), host);
        let mut first = std::ptr::null_mut();
        if libc::getifaddrs(&mut first) == 0 {
            let mut ptr = first;
            while !ptr.is_null() {
                let item = &*ptr;
                ptr = item.ifa_next;
                if item.ifa_addr.is_null()
                    || item.ifa_data.is_null()
                    || (*item.ifa_addr).sa_family as i32 != libc::AF_LINK
                {
                    continue;
                }
                let name = std::ffi::CStr::from_ptr(item.ifa_name).to_string_lossy();
                if name.starts_with("en") {
                    let stats = &*item.ifa_data.cast::<libc::if_data>();
                    c.links.insert(
                        name.into_owned(),
                        (stats.ifi_ibytes as u64, stats.ifi_obytes as u64),
                    );
                }
            }
            libc::freeifaddrs(first);
        }
    }
    c
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn counters() -> Counters {
    Counters::default()
}
#[derive(Default)]
struct Sampler {
    last: Option<(Instant, Counters)>,
    series: [Vec<u64>; 5],
    times: Vec<Instant>,
    value: Value,
}
impl Sampler {
    fn update(&mut self, now: Instant, c: Counters, gpu: Gpu) -> Value {
        let (mut cpu, mut rx, mut tx) = (None, None, None);
        if let Some((then, old)) = &self.last {
            let dt = now.duration_since(*then).as_secs_f64();
            if dt <= 8.0 && dt > 0.0 {
                if let (Some((a, b)), Some((x, y))) = (old.cpu, c.cpu) {
                    if x > a && y >= b && y - b <= x - a {
                        cpu =
                            Some((100.0 * (1.0 - (y - b) as f64 / (x - a) as f64)).round() as u64);
                    }
                }
                if !c.links.is_empty() && c.links.keys().eq(old.links.keys()) {
                    let delta = c
                        .links
                        .iter()
                        .try_fold((0u64, 0u64), |(a, b), (id, &(x, y))| {
                            let (u, v) = old.links[id];
                            Some((
                                a.checked_add(x.checked_sub(u)?)?,
                                b.checked_add(y.checked_sub(v)?)?,
                            ))
                        });
                    if let Some((a, b)) = delta {
                        rx = Some((a as f64 / dt).round() as u64);
                        tx = Some((b as f64 / dt).round() as u64);
                    }
                }
            } else {
                self.series = Default::default();
                self.times.clear();
            }
        }
        let mem = c
            .ram
            .and_then(|(used, total)| (used * 100 + total / 2).checked_div(total));
        if self.times.len() >= 30 {
            self.times.remove(0);
        }
        self.times.push(now);
        for (history, n) in self.series.iter_mut().zip([cpu, mem, rx, tx, gpu.load]) {
            if let Some(n) = n {
                if history.len() >= 30 {
                    history.remove(0);
                }
                history.push(n);
            } else {
                history.clear()
            }
        }
        self.value = json!({"cpuPercent":cpu,"memoryUsedMiB":c.ram.map(|x|x.0),"memoryTotalMiB":c.ram.map(|x|x.1),"rxBps":rx,"txBps":tx,
            "cpuHistory":self.series[0],"memoryHistory":self.series[1],"rxHistory":self.series[2],"txHistory":self.series[3],
            "gpuPercent":gpu.load,"gpuHistory":self.series[4],"gpuTempC":gpu.temp,
            "vramUsedMiB":gpu.ram.map(|v|v.0),"vramTotalMiB":gpu.ram.map(|v|v.1),
            "sampleAgeMs":self.times.iter().map(|t| now.duration_since(*t).as_millis() as u64).collect::<Vec<_>>()});
        self.last = Some((now, c));
        self.value.clone()
    }
}
// The original v1 and v2 receivers accept exactly 9 and 15 keys respectively.
fn sensor_data(gpu: Gpu, s: Sensors) -> Value {
    let model = gpu
        .model
        .as_ref()
        .and_then(|v| std::str::from_utf8(v).ok())
        .map(|name| name.trim_end_matches('\0'));
    let mut fields = json!({"cpuName":s.cpu_name,"cpuMHz":s.cpu_mhz,"cpuTempC":s.cpu_temp,"cpuFanRPM":s.cpu_fan,"gpuFanRPM":s.gpu_fan,
        "cpuPowerMW":s.cpu_power,"cpuVoltageMV":s.cpu_mv,"memoryMTs":s.ram_speed,
        "gpuName":model,"gpuMHz":gpu.clock,"gpuMaxMHz":gpu.clock_limit,"gpuMemoryMHz":gpu.mem_clock,"gpuPowerMW":gpu.power,
        "uptimeSeconds":s.uptime,"diskUsedMiB":s.disk.map(|v|v.0),"diskTotalMiB":s.disk.map(|v|v.1),"diskReadBps":s.disk_read,"diskWriteBps":s.disk_write});
    fields.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    fields
}
fn wire_value(mut value: Value, version: u64) -> Value {
    if version < 3 {
        if let Some(body) = value.as_object_mut() {
            body.remove("sensors");
        }
    }
    if version < 2 {
        if let Some(body) = value.as_object_mut() {
            for key in [
                "gpuPercent",
                "gpuHistory",
                "gpuTempC",
                "vramUsedMiB",
                "vramTotalMiB",
                "sampleAgeMs",
            ] {
                body.remove(key);
            }
        }
    }
    value
}

pub fn snapshot(version: u64) -> Value {
    static STATE: OnceLock<Mutex<Sampler>> = OnceLock::new();
    let mut s = STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if s.last
        .as_ref()
        .is_some_and(|(at, _)| now.duration_since(*at).as_millis() < 950)
    {
        return wire_value(s.value.clone(), version);
    }
    let (gpu, sensors) = if version >= 2 {
        hardware()
    } else {
        Default::default()
    };
    s.update(now, counters(), gpu);
    s.value["sensors"] = sensor_data(gpu, sensors);
    wire_value(s.value.clone(), version)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_host_payload_and_irregular_sample_windows() {
        let mut sampler = Sampler::default();
        let t = Instant::now();
        let gpu = Gpu {
            load: Some(0),
            ram: Some((233, 1024)),
            temp: Some(46),
            ..Default::default()
        };
        let sample = |n| Counters {
            cpu: Some((n, n / 2)),
            ram: Some((9, 19)),
            ..Counters::default()
        };
        for n in 0..32 {
            sampler.update(
                t + std::time::Duration::from_millis(n * 1000),
                sample(n),
                gpu,
            );
        }
        let v = sampler.update(t + std::time::Duration::from_millis(33800), sample(38), gpu);
        assert_eq!(v["gpuHistory"].as_array().unwrap().len(), 30);
        assert_eq!(v["gpuHistory"][29], 0);
        assert_eq!(v["sampleAgeMs"][28], 2800);
        assert_eq!(v["sampleAgeMs"][29], 0);
        assert_eq!(v["vramTotalMiB"], 1024);
        let mut v = v;
        v["sensors"] = sensor_data(
            gpu,
            Sensors {
                cpu_temp: Some(64),
                gpu_fan: Some(0),
                ..Default::default()
            },
        );
        assert_eq!(
            wire_value(v.clone(), 3)["sensors"],
            json!({"cpuTempC":64,"gpuFanRPM":0})
        );
        assert_eq!(wire_value(v.clone(), 2).as_object().unwrap().len(), 15);
        let legacy = wire_value(v, 1);
        assert_eq!(legacy.as_object().unwrap().len(), 9);
        assert!(legacy.get("gpuPercent").is_none());
        let v = sampler.update(
            t + std::time::Duration::from_secs(51),
            sample(39),
            Gpu::default(),
        );
        assert_eq!(v["sampleAgeMs"], json!([0]));
        assert!(v["gpuHistory"].as_array().unwrap().is_empty());
        assert!(v["gpuPercent"].is_null());
    }
    #[test]
    fn counters_rebase_and_expire() {
        let mut sampler = Sampler::default();
        let t = Instant::now();
        let sample = |n| Counters {
            cpu: Some((n * 4, n)),
            ram: Some((512, 1024)),
            links: BTreeMap::from([("one".into(), (2 * n, 4 * n))]),
        };
        assert!(sampler.update(t, sample(1), Gpu::default())["rxBps"].is_null());
        let v = sampler.update(
            t + std::time::Duration::from_secs(2),
            sample(101),
            Gpu::default(),
        );
        assert_eq!(v["rxBps"], 100);
        assert_eq!(v["cpuPercent"], 75);
        assert!(sampler.update(
            t + std::time::Duration::from_secs(4),
            sample(0),
            Gpu::default()
        )["txBps"]
            .is_null());
        assert!(sampler.update(
            t + std::time::Duration::from_secs(30),
            sample(42),
            Gpu::default()
        )["cpuHistory"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}
