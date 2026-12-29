//! Optional NVIDIA counters. Load the system driver without a build-time dependency.
//! The module and the NVML session live on the sampler worker, never on the UI thread.
use super::Gpu;
use std::{ffi::c_void, ptr};

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const i8) -> *const c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
}
struct Module(*mut c_void);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            #[cfg(windows)]
            FreeLibrary(self.0);
            #[cfg(target_os = "linux")]
            libc::dlclose(self.0);
        }
    }
}
// NVML v1 memory layout, in bytes. The v2 symbol uses a different layout.
#[repr(C)]
#[derive(Default)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}
#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

type Device = *mut c_void;
type Start = unsafe extern "C" fn() -> i32;
type Lookup = unsafe extern "C" fn(u32, *mut Device) -> i32;
type Usage = unsafe extern "C" fn(Device, *mut Utilization) -> i32;
type Vram = unsafe extern "C" fn(Device, *mut Memory) -> i32;
type Temp = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
type Read = unsafe extern "C" fn(Device, *mut u32) -> i32;
type Name = unsafe extern "C" fn(Device, *mut u8, u32) -> i32;
pub(super) struct Driver {
    _module: Module,
    close: Start,
    lookup: Lookup,
    usage: Usage,
    memory: Vram,
    temp: Option<Temp>,
    name: Option<Name>,
    clock: Option<Temp>,
    max_clock: Option<Temp>,
    power: Option<Read>,
}
impl Drop for Driver {
    fn drop(&mut self) {
        unsafe {
            (self.close)();
        }
    }
}
impl Driver {
    pub(super) fn open() -> Option<Self> {
        #[cfg(windows)]
        const SYSTEM32: u32 = 0x800;
        #[cfg(windows)]
        let path: Vec<_> = "nvml.dll\0".encode_utf16().collect();
        // All pointers are resolved against the same module, held until after shutdown.
        unsafe {
            #[cfg(windows)]
            let lib = LoadLibraryExW(path.as_ptr(), ptr::null_mut(), SYSTEM32);
            #[cfg(target_os = "linux")]
            let lib = libc::dlopen(
                c"libnvidia-ml.so.1".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            );
            if lib.is_null() {
                return None;
            }
            let module = Module(lib);
            macro_rules! entry {
                ($name:literal,$ty:ty) => {{
                    #[cfg(windows)]
                    let raw = GetProcAddress(lib, concat!($name, "\0").as_ptr().cast());
                    #[cfg(target_os = "linux")]
                    let raw = libc::dlsym(lib, concat!($name, "\0").as_ptr().cast()).cast_const();
                    if raw.is_null() {
                        None
                    } else {
                        Some(std::mem::transmute::<*const c_void, $ty>(raw))
                    }
                }};
            }
            let init = entry!("nvmlInit_v2", Start)?;
            let close = entry!("nvmlShutdown", Start)?;
            let lookup = entry!("nvmlDeviceGetHandleByIndex_v2", Lookup)?;
            let usage = entry!("nvmlDeviceGetUtilizationRates", Usage)?;
            let memory = entry!("nvmlDeviceGetMemoryInfo", Vram)?;
            let temp = entry!("nvmlDeviceGetTemperature", Temp);
            let name = entry!("nvmlDeviceGetName", Name);
            let clock = entry!("nvmlDeviceGetClockInfo", Temp);
            let max_clock = entry!("nvmlDeviceGetMaxClockInfo", Temp);
            let power = entry!("nvmlDeviceGetPowerUsage", Read);
            if init() != 0 {
                return None;
            }
            Some(Self {
                _module: module,
                close,
                lookup,
                usage,
                memory,
                temp,
                name,
                clock,
                max_clock,
                power,
            })
        }
    }
    pub(super) fn sample(&self) -> Gpu {
        let mut result = Gpu::default();
        // Reacquire device 0 after sleep. Do not mix VRAM or temperature from a
        // different adapter into this GPU's history. Unsupported readings stay absent.
        unsafe {
            let mut device = ptr::null_mut();
            if (self.lookup)(0, &mut device) != 0 || device.is_null() {
                return result;
            }
            let mut u = Utilization::default();
            if (self.usage)(device, &mut u) == 0 && u.gpu <= 100 {
                result.load = Some(u.gpu as u64);
            }
            let mut v = Memory::default();
            if (self.memory)(device, &mut v) == 0
                && v.total >= (1 << 20)
                && v.total < (1u64 << 48)
                && v.used <= v.total
            {
                result.ram = Some((v.used >> 20, v.total >> 20));
            }
            let mut name = [0u8; 128];
            if self
                .name
                .is_some_and(|f| f(device, name.as_mut_ptr(), 128) == 0)
            {
                if let Ok(model) = std::str::from_utf8(
                    &name[..name.iter().position(|c| *c == 0).unwrap_or(name.len())],
                ) {
                    let short = model
                        .trim_start_matches("NVIDIA ")
                        .trim_start_matches("GeForce ")
                        .trim_end_matches(" GPU");
                    if short.is_ascii()
                        && !short.is_empty()
                        && short.len() <= 32
                        && !short.chars().any(char::is_control)
                    {
                        let mut label = [0; 32];
                        label[..short.len()].copy_from_slice(short.as_bytes());
                        result.model = Some(label);
                    }
                }
            }
            let mhz = |query: Option<Temp>, domain| {
                let mut n = 0;
                (query?(device, domain, &mut n) == 0 && n <= 60000).then_some(n)
            };
            result.clock = mhz(self.clock, 0);
            result.clock_limit = mhz(self.max_clock, 0).filter(|x| *x > 0);
            result.mem_clock = mhz(self.clock, 2);
            let mut mw = 0;
            if self.power.is_some_and(|f| f(device, &mut mw) == 0) && mw <= 3_000_000 {
                result.power = Some(mw);
            }
            let mut t = 0;
            if self.temp.is_some_and(|f| f(device, 0, &mut t) == 0) && t <= 150 {
                result.temp = Some(t);
            }
        }
        result
    }
}
