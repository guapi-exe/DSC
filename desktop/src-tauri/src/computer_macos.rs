use super::{gpu_name, Drives, Gpu, Sensors};
use std::{
    ffi::{c_void, CStr},
    ptr,
};

// getifaddrs returns 32-bit counters on Darwin. They wrap every 4 GiB.
pub(crate) fn links() -> Option<Drives> {
    let mut mib = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
    let mut size = 0;
    let mut query = |buffer: *mut c_void, len: &mut usize| unsafe {
        libc::sysctl(mib.as_mut_ptr(), 6, buffer, len, ptr::null_mut(), 0) == 0
    };
    if !query(ptr::null_mut(), &mut size) || size > 8 * 1024 * 1024 {
        return None;
    }
    let mut bytes = vec![0u8; size];
    if !query(bytes.as_mut_ptr().cast(), &mut size) {
        return None;
    }
    let mut data = bytes.get(..size)?;
    let mut links = Drives::new();
    while data.len() >= 4 {
        let len = u16::from_ne_bytes([data[0], data[1]]) as usize;
        if len < 4 || len > data.len() {
            return None;
        }
        let msg = &data[..len];
        data = &data[len..];
        if msg[3] as i32 != libc::RTM_IFINFO2 || len < std::mem::size_of::<libc::if_msghdr2>() {
            continue;
        }
        let info = unsafe { msg.as_ptr().cast::<libc::if_msghdr2>().read_unaligned() };
        let mut name = [0; libc::IF_NAMESIZE];
        if unsafe { libc::if_indextoname(info.ifm_index as u32, name.as_mut_ptr()) }.is_null() {
            continue;
        }
        let name = unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy();
        if name.starts_with("en") {
            links.insert(
                name.into_owned(),
                (info.ifm_data.ifi_ibytes, info.ifm_data.ifi_obytes),
            );
        }
    }
    Some(links)
}

type Ref = *const c_void;
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const i8) -> Ref;
    fn IOServiceGetMatchingServices(main: u32, dict: Ref, iter: *mut u32) -> i32;
    fn IOIteratorNext(iter: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IORegistryEntryGetRegistryEntryID(entry: u32, id: *mut u64) -> i32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: Ref, allocator: Ref, options: u32) -> Ref;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(v: Ref);
    fn CFGetTypeID(v: Ref) -> usize;
    fn CFStringCreateWithCString(allocator: Ref, key: *const i8, encoding: u32) -> Ref;
    fn CFStringGetCString(s: Ref, bytes: *mut i8, size: isize, encoding: u32) -> u8;
    fn CFStringGetTypeID() -> usize;
    fn CFDataGetTypeID() -> usize;
    fn CFDataGetLength(d: Ref) -> isize;
    fn CFDataGetBytePtr(d: Ref) -> *const u8;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(n: Ref, kind: isize, out: *mut c_void) -> u8;
}

// Own every IOKit iterator, service, CF Create and Copy result. Dictionary
// members are borrowed and converted while their containing object is alive.
struct Service(u32);
impl Drop for Service {
    fn drop(&mut self) {
        unsafe {
            IOObjectRelease(self.0);
        }
    }
}
struct Cf(Ref);
impl Drop for Cf {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.0);
        }
    }
}
const UTF8: u32 = 0x08000100;
impl Cf {
    fn key(name: &CStr) -> Option<Self> {
        let key = unsafe { CFStringCreateWithCString(ptr::null(), name.as_ptr(), UTF8) };
        (!key.is_null()).then(|| Self(key))
    }
    fn number(&self, key: &CStr) -> Option<u64> {
        let key = Self::key(key)?;
        unsafe {
            if CFGetTypeID(self.0) != CFDictionaryGetTypeID() {
                return None;
            }
            let n = CFDictionaryGetValue(self.0, key.0);
            if n.is_null() || CFGetTypeID(n) != CFNumberGetTypeID() {
                return None;
            }
            let mut val = 0i64;
            if CFNumberGetValue(n, 4, ptr::addr_of_mut!(val).cast()) == 0 {
                return None;
            }
            u64::try_from(val).ok()
        }
    }
    fn name(&self) -> Option<[u8; 32]> {
        unsafe {
            let kind = CFGetTypeID(self.0);
            if kind == CFStringGetTypeID() {
                let mut buf = [0i8; 256];
                if CFStringGetCString(self.0, buf.as_mut_ptr(), 256, UTF8) == 0 {
                    return None;
                }
                return gpu_name(CStr::from_ptr(buf.as_ptr()).to_str().ok()?);
            }
            if kind != CFDataGetTypeID() {
                return None;
            }
            let len = CFDataGetLength(self.0);
            let bytes = CFDataGetBytePtr(self.0);
            if !(1..=256).contains(&len) || bytes.is_null() {
                return None;
            }
            gpu_name(std::str::from_utf8(std::slice::from_raw_parts(bytes, len as usize)).ok()?)
        }
    }
}
impl Service {
    fn property(&self, name: &CStr) -> Option<Cf> {
        let key = Cf::key(name)?;
        let value = unsafe { IORegistryEntryCreateCFProperty(self.0, key.0, ptr::null(), 0) };
        (!value.is_null()).then(|| Cf(value))
    }
    fn list(class: &CStr) -> Vec<Self> {
        let mut out = Vec::new();
        unsafe {
            let dict = IOServiceMatching(class.as_ptr());
            let mut iter = 0;
            if dict.is_null() || IOServiceGetMatchingServices(0, dict, &mut iter) != 0 || iter == 0
            {
                return out;
            }
            let iter = Self(iter);
            loop {
                let entry = IOIteratorNext(iter.0);
                if entry == 0 {
                    break;
                }
                out.push(Self(entry));
            }
        }
        out
    }
}

#[derive(Default)]
pub(super) struct Native;
impl Native {
    pub(super) fn read(&mut self, s: &mut Sensors, drives: &mut Drives) -> Gpu {
        for drive in Service::list(c"IOBlockStorageDriver") {
            let mut id = 0;
            if unsafe { IORegistryEntryGetRegistryEntryID(drive.0, &mut id) } != 0 {
                continue;
            }
            let Some(stats) = drive.property(c"Statistics") else {
                continue;
            };
            if let (Some(r), Some(w)) = (
                stats.number(c"Bytes (Read)"),
                stats.number(c"Bytes (Write)"),
            ) {
                drives.insert(id.to_string(), (r, w));
            }
        }
        let mut gpu = Gpu::default();
        for service in Service::list(c"IOAccelerator") {
            let Some(stats) = service.property(c"PerformanceStatistics") else {
                continue;
            };
            let load = stats.number(c"Device Utilization %").filter(|&n| n <= 100);
            if gpu.load >= load && gpu.model.is_some() {
                continue;
            }
            let model = service
                .property(c"model")
                .and_then(|v| v.name())
                .or_else(|| {
                    s.cpu_name
                        .as_deref()
                        .filter(|n| n.starts_with("Apple M"))
                        .and_then(gpu_name)
                });
            // Do not report unified system memory as dedicated video RAM.
            let unified = s
                .cpu_name
                .as_deref()
                .is_some_and(|n| n.starts_with("Apple M"));
            let ram = stats
                .number(c"vramUsedBytes")
                .filter(|_| !unified)
                .zip(stats.number(c"vramFreeBytes"))
                .and_then(|(used, free)| {
                    let total = used.checked_add(free)?;
                    (total >= 1 << 20 && total < 1 << 48).then_some((used >> 20, total >> 20))
                });
            gpu = Gpu {
                model,
                load,
                ram,
                ..Default::default()
            };
            if gpu.load.is_some() {
                break;
            }
        }
        gpu
    }
}
