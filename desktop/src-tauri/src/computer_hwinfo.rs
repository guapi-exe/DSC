//! Optional HWiNFO Sensors Shared Memory v2. No process launch, driver or disk export.
//! Copy a bounded snapshot under the producer's mutex. Validate every stride, label,
//! unit and time before using it as a supplement to the native counters.
use super::{Handle, Sensors};
use std::time::{SystemTime, UNIX_EPOCH};
#[link(name = "kernel32")]
extern "system" {
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn MapViewOfFile(handle: Handle, access: u32, hi: u32, lo: u32, size: usize) -> *const u8;
    fn UnmapViewOfFile(addr: *const u8) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn ReleaseMutex(h: Handle) -> i32;
}
struct Owned(Handle);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn copy(map: &Owned, len: usize) -> Option<Vec<u8>> {
    if !(44..=4_194_304).contains(&len) {
        return None;
    }
    unsafe {
        let data = MapViewOfFile(map.0, 4, 0, 0, len);
        if data.is_null() {
            return None;
        }
        let mut bytes = vec![0u8; len];
        std::ptr::copy_nonoverlapping(data, bytes.as_mut_ptr(), len);
        UnmapViewOfFile(data);
        Some(bytes)
    }
}
fn word(data: &[u8], at: usize) -> usize {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize
}
fn section(header: &[u8]) -> Option<(usize, usize, usize)> {
    if header.len() < 44 || &header[..4] != b"SiWH" || word(header, 4) != 1 {
        return None;
    }
    let (start, step, count) = (word(header, 32), word(header, 36), word(header, 40));
    if start < 44 || !(316..=4096).contains(&step) || count > 8192 {
        return None;
    }
    let end = start.checked_add(step * count)?;
    Some((start, step, end))
}
fn snapshot() -> Option<Vec<u8>> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        let f = OpenFileMappingW(4, 0, wide(r"Global\HWiNFO_SENS_SM2").as_ptr());
        if f.is_null() {
            return None;
        }
        let map = Owned(f);
        let m = OpenMutexW(0x00100001, 0, wide(r"Global\HWiNFO_SM2_MUTEX").as_ptr());
        if m.is_null() {
            return None;
        }
        let guard = Owned(m);
        match WaitForSingleObject(guard.0, 4) {
            0 => {}
            0x80 => {
                ReleaseMutex(guard.0);
                return None;
            }
            _ => return None,
        }
        let result = copy(&map, 44)
            .and_then(|b| section(&b))
            .and_then(|(_, _, len)| copy(&map, len));
        ReleaseMutex(guard.0);
        result
    }
}
fn text(data: &[u8]) -> &str {
    std::str::from_utf8(data.split(|x| *x == 0).next().unwrap_or_default())
        .unwrap_or("")
        .trim()
}
fn apply(s: &mut Sensors, bytes: &[u8], now: u64) {
    let Some((start, step, end)) = section(bytes) else {
        return;
    };
    let at = u64::from_le_bytes(bytes[12..20].try_into().unwrap());
    if end != bytes.len() || at.abs_diff(now) > 10 {
        return;
    }
    for row in bytes[start..end].chunks_exact(step) {
        let v = f64::from_le_bytes(row[284..292].try_into().unwrap());
        if !v.is_finite() || v < 0.0 {
            continue;
        }
        match (word(row, 0), text(&row[12..140]), text(&row[268..284])) {
            (5, "CPU Package Power" | "CPU Package Power (SMU)", "W") if v <= 2000.0 => {
                s.cpu_power = Some((v * 1000.).round() as u32)
            }
            (
                2,
                "CPU Core Voltage"
                | "CPU Core Voltage (SVI2 TFN)"
                | "CPU VDDCR_VDD Voltage (SVI3 TFN)"
                | "Vcore",
                "V",
            ) if v <= 3.0 => s.cpu_mv = Some((v * 1000.).round() as u32),
            (1, "CPU Package" | "CPU (Tctl/Tdie)", _)
                if (1.0..=130.0).contains(&v)
                    && s.cpu_temp.is_none()
                    && matches!(row[268..284].split(|&x| x == 0).next(),
                        Some(b"C" | b"\xb0C" | b"\xc2\xb0C")) =>
            {
                s.cpu_temp = Some(v.round() as u32)
            }
            (3, "CPU Fan", "RPM") if v <= 30000.0 && s.cpu_fan.is_none() => {
                s.cpu_fan = Some(v.round() as u32)
            }
            (3, "GPU Fan", "RPM") if v <= 30000.0 && s.gpu_fan.is_none() => {
                s.gpu_fan = Some(v.round() as u32)
            }
            _ => {}
        }
    }
}
pub(super) fn supplement(s: &mut Sensors) {
    if let (Some(bytes), Ok(epoch)) = (snapshot(), SystemTime::now().duration_since(UNIX_EPOCH)) {
        apply(s, &bytes, epoch.as_secs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hwinfo_ignores_stale_truncated_and_wrong_units() {
        let mut data = vec![0u8; 48 + 460];
        data[..4].copy_from_slice(b"SiWH");
        data[4] = 1;
        data[12] = 10;
        data[32] = 48;
        data[36..40].copy_from_slice(&460u32.to_le_bytes());
        data[40] = 1;
        let offset = 48;
        data[offset] = 5;
        data[offset + 12..offset + 29].copy_from_slice(b"CPU Package Power");
        data[offset + 284..offset + 292].copy_from_slice(&35.7_f64.to_le_bytes());
        let mut s = Sensors::default();
        apply(&mut s, &data, 10);
        assert_eq!(s.cpu_power, None);
        data[offset + 268] = b'W';
        apply(&mut s, &data, 100);
        apply(&mut s, &data[..120], 10);
        assert_eq!(s.cpu_power, None);
        apply(&mut s, &data, 12);
        assert_eq!(s.cpu_power, Some(35700));
    }
}
