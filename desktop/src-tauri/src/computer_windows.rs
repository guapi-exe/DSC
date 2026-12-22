//! Optional Windows telemetry, sampled by a worker, never by the GUI or sync loop.
use super::Sensors;
#[path = "computer_hwinfo.rs"]
mod hwinfo;
use std::{
    ffi::c_void,
    fs::OpenOptions,
    os::windows::io::AsRawHandle,
    ptr,
    time::{Duration, Instant},
};
type Handle = *mut c_void;
#[link(name = "kernel32")]
extern "system" {
    fn DeviceIoControl(
        device: Handle,
        code: u32,
        input: *const u32,
        ilen: u32,
        output: *mut u32,
        olen: u32,
        written: *mut u32,
        overlap: Handle,
    ) -> i32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeNameForVolumeMountPointW(root: *const u16, volume: *mut u16, len: u32) -> i32;
    fn GetDiskFreeSpaceExW(
        root: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn GetSystemFirmwareTable(provider: u32, id: u32, buf: *mut u8, bytes: u32) -> u32;
    fn GetTickCount64() -> u64;
}
#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(source: *const u16, userdata: usize, query: *mut Handle) -> u32;
    fn PdhAddEnglishCounterW(
        query: Handle,
        path: *const u16,
        data: usize,
        counter: *mut Handle,
    ) -> u32;
    fn PdhCollectQueryData(query: Handle) -> u32;
    fn PdhGetFormattedCounterValue(
        counter: Handle,
        format: u32,
        kind: *mut u32,
        output: *mut CounterValue,
    ) -> u32;
    fn PdhCloseQuery(query: Handle) -> u32;
}
#[repr(C)]
#[derive(Default)]
struct CounterValue {
    status: u32,
    value: f64,
}
#[derive(Default)]
struct Query {
    handle: Handle,
    clock: Handle,
    read: Handle,
    write: Handle,
}
impl Drop for Query {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                PdhCloseQuery(self.handle);
            }
        }
    }
}
impl Query {
    fn open() -> Self {
        let mut q = Self::default();
        unsafe {
            if PdhOpenQueryW(ptr::null(), 0, &mut q.handle) != 0 {
                return q;
            }
            let add = |name: &str| {
                let mut v = ptr::null_mut();
                let name: Vec<_> = name.encode_utf16().chain([0]).collect();
                if PdhAddEnglishCounterW(q.handle, name.as_ptr(), 0, &mut v) == 0 {
                    v
                } else {
                    ptr::null_mut()
                }
            };
            q.clock = add(r"\Processor Information(_Total)\Processor Frequency");
            q.read = add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
            q.write = add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
        }
        q
    }
    fn sample(&self, s: &mut Sensors) {
        unsafe {
            if self.handle.is_null() || PdhCollectQueryData(self.handle) != 0 {
                return;
            }
            let number = |h: Handle, max: f64| {
                let mut v = CounterValue::default();
                (!h.is_null()
                    && PdhGetFormattedCounterValue(h, 0x200 | 0x8000, ptr::null_mut(), &mut v) == 0
                    && v.status <= 1
                    && (0.0..=max).contains(&v.value))
                .then_some(v.value.round() as u64)
            };
            s.cpu_mhz = number(self.clock, 30000.).filter(|v| *v > 0);
            s.disk_read = number(self.read, 1e14);
            s.disk_write = number(self.write, 1e14);
        }
    }
}
// Only the DSTS (status) operation on three whitelisted IDs. No device writes,
// no fan control or ACPI initialization. Bit 16 is the ASUS presence indicator.
fn asus(s: &mut Sensors) {
    let Ok(dev) = OpenOptions::new().read(true).open(r"\\.\ATKACPI") else {
        return;
    };
    let get = |id: u32, max: u32| {
        let request = [0x53545344, 8, id, 0];
        let mut reply = [0u32; 4];
        let mut n = 0;
        let ok = unsafe {
            DeviceIoControl(
                dev.as_raw_handle(),
                0x22240c,
                request.as_ptr(),
                16,
                reply.as_mut_ptr(),
                16,
                &mut n,
                ptr::null_mut(),
            )
        };
        let value = reply[0] & 0xffff;
        (ok != 0 && n >= 4 && reply[0] & 0x10000 != 0 && value <= max).then_some(value)
    };
    s.cpu_temp = get(0x00120094, 130).filter(|v| *v > 0);
    s.cpu_fan = get(0x00110013, 120).map(|v| v * 100);
    s.gpu_fan = get(0x00110014, 120).map(|v| v * 100);
}

// Count each mounted fixed volume once. Only combined byte counts leave the host.
fn storage() -> Option<(u64, u64)> {
    let mut volumes = Vec::new();
    let (mut used, mut total) = (0u64, 0u64);
    unsafe {
        let mask = GetLogicalDrives();
        for index in 0..26 {
            if mask & (1 << index) == 0 {
                continue;
            }
            let path = [65 + index as u16, 58, 92, 0];
            let mut id = [0u16; 64];
            if GetDriveTypeW(path.as_ptr()) != 3
                || GetVolumeNameForVolumeMountPointW(path.as_ptr(), id.as_mut_ptr(), 64) == 0
                || volumes.contains(&id)
            {
                continue;
            }
            let (mut size, mut free) = (0, 0);
            if GetDiskFreeSpaceExW(path.as_ptr(), ptr::null_mut(), &mut size, &mut free) != 0
                && free <= size
            {
                volumes.push(id);
                total = total.checked_add(size)?;
                used = used.checked_add(size - free)?;
            }
        }
    }
    (total >= 1 << 20).then_some((used >> 20, total >> 20))
}
#[cfg(target_arch = "x86_64")]
fn cpu_name() -> Option<String> {
    use std::arch::x86_64::__cpuid;
    #[allow(unused_unsafe)]
    unsafe {
        if __cpuid(0x80000000).eax < 0x80000004 {
            return None;
        }
        let mut bytes = Vec::with_capacity(48);
        for i in 2..=4 {
            let r = __cpuid(0x80000000 + i);
            for n in [r.eax, r.ebx, r.ecx, r.edx] {
                bytes.extend(n.to_le_bytes());
            }
        }
        let raw = std::str::from_utf8(&bytes).ok()?.trim_matches(['\0', ' ']);
        let raw = raw
            .split(" w/ ")
            .next()?
            .split(" @ ")
            .next()?
            .split(" with ")
            .next()?
            .split(" Gen ")
            .last()?;
        let short = raw
            .trim_start_matches("AMD ")
            .trim_start_matches("Intel(R) ")
            .replace("(TM)", "")
            .replace("(R)", "")
            .replace(" CPU", "");
        let name = short.split_whitespace().collect::<Vec<_>>().join(" ");
        (!name.is_empty()
            && name.len() <= 32
            && name.is_ascii()
            && !name.chars().any(char::is_control))
        .then_some(name)
    }
}
// Type 17, configured transfer rate. Never export SMBIOS identifiers or strings.
fn memory_speed() -> Option<u32> {
    let table = u32::from_be_bytes(*b"RSMB");
    let bytes = unsafe { GetSystemFirmwareTable(table, 0, ptr::null_mut(), 0) };
    if !(8..=4_194_304).contains(&bytes) {
        return None;
    }
    let mut buffer = vec![0u8; bytes as usize];
    if unsafe { GetSystemFirmwareTable(table, 0, buffer.as_mut_ptr(), bytes) } != bytes {
        return None;
    }
    let mut data = &buffer[8..];
    let mut speed = None;
    while data.len() >= 4 && data[0] != 127 {
        let len = data[1] as usize;
        if len < 4 || len > data.len() {
            return None;
        }
        if data[0] == 17 && len >= 34 && data[12..14] != [0, 0] {
            let mt = u16::from_le_bytes([data[32], data[33]]) as u32;
            if (100..=60000).contains(&mt) {
                if speed.is_some_and(|x| x != mt) {
                    return None;
                }
                speed = Some(mt);
            }
        }
        let end = data[len..].windows(2).position(|s| s == [0, 0])?;
        data = &data[len + end + 2..];
    }
    speed
}
pub(super) struct Host {
    speed: Option<u32>,
    query: Query,
    last_disk: Option<Instant>,
    disk: Option<(u64, u64)>,
}
impl Host {
    pub(super) fn new() -> Self {
        Self {
            query: Query::open(),
            speed: memory_speed(),
            last_disk: None,
            disk: None,
        }
    }
    pub(super) fn sample(&mut self) -> Sensors {
        let mut s = Sensors::default();
        s.uptime = Some(unsafe { GetTickCount64() } / 1000);
        #[cfg(target_arch = "x86_64")]
        {
            s.cpu_name = cpu_name();
        }
        self.query.sample(&mut s);
        asus(&mut s);
        s.ram_speed = self.speed;
        hwinfo::supplement(&mut s);
        if self
            .last_disk
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            self.disk = storage();
            self.last_disk = Some(Instant::now());
        }
        s.disk = self.disk;
        s
    }
}
