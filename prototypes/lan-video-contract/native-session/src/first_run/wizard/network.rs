//! Local IP Helper snapshots only. No DNS, probing or adapter names.
use super::invitation::Lan;
use std::{net::Ipv4Addr, ptr, slice};
use windows_sys::Win32::{
    NetworkManagement::{
        IpHelper::{
            FreeMibTable, GetBestRoute, GetIfEntry2, GetUnicastIpAddressTable,
            IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, MIB_IF_ROW2, MIB_IPFORWARDROW,
            MIB_IPROUTE_TYPE_DIRECT, MIB_UNICASTIPADDRESS_ROW, MIB_UNICASTIPADDRESS_TABLE,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, IpDadStatePreferred},
};

struct Table(*mut MIB_UNICASTIPADDRESS_TABLE);
impl Drop for Table {
    fn drop(&mut self) {
        // SAFETY: sole owner of a successful GetUnicastIpAddressTable allocation.
        unsafe { FreeMibTable(self.0.cast()) };
    }
}

pub(super) fn available() -> Vec<(Lan, &'static str)> {
    let mut result = Vec::new();
    let mut table = ptr::null_mut();
    // SAFETY: out pointer is live through the synchronous call. On success
    // IP Helper owns initialization of the header and variable-length array.
    if unsafe { GetUnicastIpAddressTable(AF_INET, &mut table) } != 0 || table.is_null() {
        return result;
    }
    let table = Table(table);
    // SAFETY: the successful call returned NumEntries contiguous rows after
    // the header (including ABI padding). No mutation or free until Drop.
    let rows: &[MIB_UNICASTIPADDRESS_ROW] = unsafe {
        slice::from_raw_parts(
            ptr::addr_of!((*table.0).Table).cast(),
            (*table.0).NumEntries as usize,
        )
    };
    for row in rows {
        if row.SkipAsSource != 0 || row.DadState != IpDadStatePreferred {
            continue;
        }
        // SAFETY: AF_INET query, the IPv4 union field stores a network-order
        // DWORD. Preserve its bytes in memory, including on little-endian PCs.
        let ip = unsafe { Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()) };
        let Some(lan) = Lan::new(ip, row.OnLinkPrefixLength, row.InterfaceIndex) else {
            continue;
        };
        // SAFETY: MIB_IF_ROW2 is zero-initializable plain data. With LUID
        // zero GetIfEntry2 looks up InterfaceIndex and fills this local row.
        let mut interface: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
        interface.InterfaceIndex = lan.index;
        // SAFETY: mutable pointer valid and exclusive for this synchronous query.
        if unsafe { GetIfEntry2(&mut interface) } != 0 || interface.OperStatus != IfOperStatusUp {
            continue;
        }
        let medium = match interface.Type {
            IF_TYPE_ETHERNET_CSMACD => "Ethernet",
            IF_TYPE_IEEE80211 => "Wi-Fi",
            _ => continue,
        };
        result.push((lan, medium));
    }
    result
}

pub(super) fn direct(lan: Lan, destination: Ipv4Addr) -> bool {
    // SAFETY: plain output record is zero-initializable. GetBestRoute fills
    // it synchronously. Read the IPv4 route type union only on success.
    unsafe {
        let mut route: MIB_IPFORWARDROW = std::mem::zeroed();
        GetBestRoute(u32::from_ne_bytes(destination.octets()), 0, &mut route) == 0
            && route.dwForwardIfIndex == lan.index
            && route.Anonymous1.ForwardType == MIB_IPROUTE_TYPE_DIRECT
    }
}
