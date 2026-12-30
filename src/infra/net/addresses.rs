use anyhow::Result;
use std::{io, net::Ipv4Addr, ptr};

pub(crate) fn overlay(ip: Ipv4Addr) -> bool {
    u32::from(ip) >> 22 == 0x191
}

pub fn addresses() -> Result<Vec<String>> {
    let mut lan = Vec::new();
    let mut tail = None;
    interfaces(|ip, _, physical| {
        if overlay(ip) {
            tail = Some(ip);
        } else if physical
            && !ip.is_loopback()
            && !ip.is_unspecified()
            && lan.len() < 4
            && !lan.contains(&ip)
        {
            lan.push(ip);
        }
    })?;
    let mut addresses: Vec<_> = lan
        .into_iter()
        .chain(tail)
        .map(|ip| ip.to_string())
        .collect();
    let label = crate::infra::platform::hostname()?;
    if label.len() <= 63
        && label
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        addresses.push(format!("{label}.local"));
    }
    Ok(addresses)
}

/// Whether an address is in the network of an interface of this computer, and not in Tailscale's.
pub(crate) fn nearby(ip: Ipv4Addr) -> bool {
    let mut found = false;
    let known = interfaces(|own, mask, physical| {
        let same = (u32::from(own) ^ u32::from(ip)) & u32::from(mask) == 0;
        found |= physical && same && !own.is_loopback() && !overlay(ip);
    });
    known.is_ok() && found
}

/// Emits each address with its mask, and whether it belongs to a real network.
#[cfg(unix)]
fn interfaces(mut emit: impl FnMut(Ipv4Addr, Ipv4Addr, bool)) -> io::Result<()> {
    let mut head = ptr::null_mut();
    // getifaddrs owns both lists and addresses until freeifaddrs.
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut item = head;
        while let Some(interface) = item.as_ref() {
            item = interface.ifa_next;
            let address = interface.ifa_addr;
            if !address.is_null()
                && i32::from((*address).sa_family) == libc::AF_INET
                && interface.ifa_flags & libc::IFF_UP as u32 != 0
            {
                let read = |at: *mut libc::sockaddr| {
                    let ip = (*at.cast::<libc::sockaddr_in>()).sin_addr.s_addr;
                    Ipv4Addr::from(ip.to_ne_bytes())
                };
                let mask = interface.ifa_netmask;
                emit(
                    read(address),
                    if mask.is_null() {
                        Ipv4Addr::BROADCAST
                    } else {
                        read(mask)
                    },
                    interface.ifa_flags & libc::IFF_BROADCAST as u32 != 0,
                );
            }
        }
        libc::freeifaddrs(head);
    }
    Ok(())
}

#[cfg(windows)]
#[cfg(windows)]
fn interfaces(mut emit: impl FnMut(Ipv4Addr, Ipv4Addr, bool)) -> io::Result<()> {
    use windows_sys::Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA},
        NetworkManagement::{
            IpHelper::{GAA_FLAG_INCLUDE_GATEWAYS, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH},
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
    };
    let mut size = 15_360u32;
    // The adapter list contains pointers into the same aligned buffer.
    unsafe {
        loop {
            let count = (size as usize).div_ceil(size_of::<IP_ADAPTER_ADDRESSES_LH>());
            let mut buffer = vec![IP_ADAPTER_ADDRESSES_LH::default(); count];
            let mut item = buffer.as_mut_ptr();
            match GetAdaptersAddresses(
                u32::from(AF_INET),
                GAA_FLAG_INCLUDE_GATEWAYS,
                ptr::null(),
                item,
                &mut size,
            ) {
                ERROR_BUFFER_OVERFLOW => continue,
                ERROR_NO_DATA => break,
                0 => (),
                code => return Err(io::Error::from_raw_os_error(code as i32)),
            }
            while let Some(interface) = item.as_ref() {
                item = interface.Next;
                if interface.OperStatus != IfOperStatusUp {
                    continue;
                }
                let mut address = interface.FirstUnicastAddress;
                while let Some(entry) = address.as_ref() {
                    address = entry.Next;
                    let socket = entry.Address.lpSockaddr;
                    if !socket.is_null() && (*socket).sa_family == AF_INET {
                        let ip = (*socket.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
                        emit(
                            Ipv4Addr::from(ip.to_ne_bytes()),
                            Ipv4Addr::from(
                                u32::MAX
                                    .checked_shl(32 - u32::from(entry.OnLinkPrefixLength.min(32)))
                                    .unwrap_or(0),
                            ),
                            !interface.FirstGatewayAddress.is_null(),
                        );
                    }
                }
            }
            break;
        }
        Ok(())
    }
}
