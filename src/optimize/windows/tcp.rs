//! Retain local listeners and one busy marker per PID. Remote endpoints never leave the OS buffer.
use super::{Raw, Socket};
use std::{
    collections::HashSet,
    mem::{offset_of, size_of, size_of_val},
    net::{Ipv4Addr, Ipv6Addr},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
        MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
};

pub(super) fn collect(raw: &mut Raw, scope: Option<&HashSet<u32>>) {
    let mut busy = HashSet::new();
    let mut table = vec![0u32; 4096];
    raw.connections_known = true;
    for family in [AF_INET, AF_INET6] {
        if !read(family, &mut table) {
            raw.connections_known = false;
            continue;
        }
        let count = table[0] as usize;
        let (offset, stride) = if family == AF_INET {
            (
                offset_of!(MIB_TCPTABLE_OWNER_PID, table),
                size_of::<MIB_TCPROW_OWNER_PID>(),
            )
        } else {
            (
                offset_of!(MIB_TCP6TABLE_OWNER_PID, table),
                size_of::<MIB_TCP6ROW_OWNER_PID>(),
            )
        };
        if count > size_of_val(&table[..]).saturating_sub(offset) / stride {
            raw.connections_known = false;
            continue;
        }
        for index in 0..count {
            // SAFETY: the OS supplied this table for the requested family. The count and
            // row layout were checked against the returned buffer. Rows contain integers only.
            let (pid, state, port, address) = unsafe {
                let row = table.as_ptr().cast::<u8>().add(offset + index * stride);
                if family == AF_INET {
                    let r = row.cast::<MIB_TCPROW_OWNER_PID>().read_unaligned();
                    (
                        r.dwOwningPid,
                        r.dwState,
                        r.dwLocalPort,
                        std::net::IpAddr::V4(Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes())),
                    )
                } else {
                    let r = row.cast::<MIB_TCP6ROW_OWNER_PID>().read_unaligned();
                    (
                        r.dwOwningPid,
                        r.dwState,
                        r.dwLocalPort,
                        std::net::IpAddr::V6(Ipv6Addr::from(r.ucLocalAddr)),
                    )
                }
            };
            if pid == 0 || scope.is_some_and(|ids| !ids.contains(&pid)) {
                continue;
            }
            let listening = state == MIB_TCP_STATE_LISTEN as u32;
            if listening || busy.insert(pid) {
                raw.sockets.push(Socket {
                    pid,
                    address: if listening {
                        address.to_string()
                    } else {
                        String::new()
                    },
                    port: u16::from_be(port as u16),
                    listening,
                });
            }
        }
    }
}

fn read(family: u16, table: &mut Vec<u32>) -> bool {
    // The table can grow while we query it. Bound both retries and allocation.
    for _ in 0..4 {
        let mut bytes = size_of_val(&table[..]) as u32;
        // SAFETY: the aligned, writable output buffer spans exactly 'bytes' bytes.
        let result = unsafe {
            GetExtendedTcpTable(
                table.as_mut_ptr().cast(),
                &mut bytes,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        match result {
            NO_ERROR if bytes >= 4 && bytes as usize <= size_of_val(&table[..]) => {
                table.truncate(bytes as usize / size_of::<u32>());
                return true;
            }
            ERROR_INSUFFICIENT_BUFFER if (4..=64 * 1024 * 1024).contains(&bytes) => {
                table.resize((bytes as usize).div_ceil(size_of::<u32>()), 0);
            }
            _ => return false,
        }
    }
    false
}
