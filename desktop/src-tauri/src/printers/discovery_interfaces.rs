#[cfg(windows)]
use super::discovery::local_ip;
#[cfg(windows)]
use std::collections::BTreeSet;
use std::net::Ipv4Addr;
#[cfg(windows)]
pub(super) fn interfaces() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    use windows_sys::Win32::{
        NetworkManagement::{
            IpHelper::{
                GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
                GAA_FLAG_SKIP_FRIENDLY_NAME, GAA_FLAG_SKIP_MULTICAST, IF_TYPE_SOFTWARE_LOOPBACK,
                IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_UNICAST_ADDRESS_LH,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{IpDadStatePreferred, AF_INET, SOCKADDR_IN},
    };
    // Microsoft recommends an initial 15 KiB buffer. Retry growth at most three
    // times while adapters change; fallback discovery remains available on error.
    // https://learn.microsoft.com/windows/win32/api/iphlpapi/nf-iphlpapi-getadaptersaddresses
    const BUFFER_OVERFLOW: u32 = 111;
    let mut size = 15 * 1024u32;
    let flags = GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER
        | GAA_FLAG_SKIP_FRIENDLY_NAME;
    for _ in 0..3 {
        if size == 0 || size > 1024 * 1024 {
            return vec![];
        }
        // u64 storage supplies the alignment required by the API's unions.
        let mut storage = vec![0u64; (size as usize).div_ceil(8)];
        let first = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let capacity = storage.len() * 8;
        let start = storage.as_ptr() as usize;
        let within = |ptr: *const u8, length: usize| {
            let offset = (ptr as usize).checked_sub(start);
            !ptr.is_null()
                && offset
                    .and_then(|n| n.checked_add(length))
                    .is_some_and(|n| n <= capacity)
        };
        // SAFETY: owned, aligned buffer lives for the entire call/traversal. The
        // API receives its byte capacity and no callbacks or borrowed strings.
        let result = unsafe {
            GetAdaptersAddresses(AF_INET as u32, flags, std::ptr::null(), first, &mut size)
        };
        if result == BUFFER_OVERFLOW {
            continue;
        }
        if result != 0 {
            return vec![];
        }
        let mut broadcasts = BTreeSet::new();
        let mut next = first;
        for _ in 0..128 {
            if !within(next.cast(), std::mem::size_of::<IP_ADAPTER_ADDRESSES_LH>()) {
                break;
            }
            // SAFETY: the OS supplied this linked node inside the checked buffer.
            // Unaligned copy avoids making assumptions about link-node alignment.
            let adapter = unsafe { next.read_unaligned() };
            next = adapter.Next;
            let up = adapter.OperStatus == IfOperStatusUp;
            let loopback = adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK;
            if !up || loopback {
                continue;
            }
            let mut unicast = adapter.FirstUnicastAddress;
            for _ in 0..256 {
                if !within(
                    unicast.cast(),
                    std::mem::size_of::<IP_ADAPTER_UNICAST_ADDRESS_LH>(),
                ) {
                    break;
                }
                // SAFETY: same bounded OS-owned linked-buffer traversal.
                let address = unsafe { unicast.read_unaligned() };
                unicast = address.Next;
                let prefix = address.OnLinkPrefixLength;
                if !(1..=30).contains(&prefix)
                    || address.DadState != IpDadStatePreferred
                    || address.Address.iSockaddrLength < std::mem::size_of::<SOCKADDR_IN>() as i32
                    || !within(
                        address.Address.lpSockaddr.cast(),
                        std::mem::size_of::<SOCKADDR_IN>(),
                    )
                {
                    continue;
                }
                // SAFETY: bounds checked; AF_INET is checked before using its IPv4 union.
                let socket = unsafe {
                    address
                        .Address
                        .lpSockaddr
                        .cast::<SOCKADDR_IN>()
                        .read_unaligned()
                };
                if socket.sin_family != AF_INET {
                    continue;
                }
                let ip = Ipv4Addr::from(unsafe { socket.sin_addr.S_un.S_addr }.to_ne_bytes());
                let mask = Ipv4Addr::from(u32::MAX << (32 - prefix));
                if local_ip(ip) {
                    broadcasts.insert((ip, mask));
                }
            }
        }
        return broadcasts.into_iter().collect();
    }
    vec![]
}

#[cfg(unix)]
pub(super) fn interfaces() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    crate::connection::unix_interfaces()
}
