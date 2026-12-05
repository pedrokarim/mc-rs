//! Adresses de la machine annoncées en candidats de l'hôte.
//!
//! webrtc-util 0.17.3 lit sous Windows chaque adresse IPv6 avec les deux octets de chaque groupe
//! inversés (`sin6_addr.u.Word()` pris pour des segments) : 2001:861:… devient 120:6108:…, une
//! adresse que la machine ne porte pas. Sous Windows, la liste est donc refaite ici et passée à
//! webrtc-rs comme réseau de la machine (`SettingEngine::set_vnet` avec la variante `Net::Ifs`, qui
//! ouvre de vrais sockets : rien de virtuel).

#[cfg(any(windows, test))]
use std::net::Ipv6Addr;

use webrtc::util::vnet::net::Net;

/// Réseau de la machine pour une connexion, relevé à chaque fois comme webrtc-rs le fait sans
/// `set_vnet`. `None` : la lecture de webrtc-rs convient (hors Windows) ou a échoué.
#[cfg(windows)]
pub fn local_network() -> Option<Net> {
    use std::net::{IpAddr, SocketAddr, UdpSocket};
    use webrtc::util::vnet::interface::Interface;

    let is_local = |ip: Ipv6Addr| UdpSocket::bind(SocketAddr::new(IpAddr::V6(ip), 0)).is_ok();
    let addrs: Vec<_> = webrtc::util::ifaces::ifaces()
        .ok()?
        .into_iter()
        .filter_map(|iface| iface.addr)
        .filter_map(|addr| match addr.ip() {
            IpAddr::V4(v4) => Some(IpAddr::V4(v4)),
            IpAddr::V6(v6) => repair_ipv6(v6, is_local).map(IpAddr::V6),
        })
        .filter_map(|ip| Interface::convert(SocketAddr::new(ip, 0), None).ok())
        .collect();
    // Sous Windows, webrtc-util ne nomme aucune interface : `Net::new` les réunit toutes sous le
    // nom vide, comme ici.
    Some(Net::Ifs(vec![Interface::new(String::new(), addrs)]))
}

/// Réseau de la machine pour une connexion : la lecture de webrtc-rs convient hors Windows.
#[cfg(not(windows))]
pub fn local_network() -> Option<Net> {
    None
}

/// L'adresse telle que lue si la machine la porte, sinon la même aux octets de chaque groupe remis
/// dans l'ordre si c'est celle-là qu'elle porte, sinon `None` (adresse locale au lien, qui exige un
/// numéro d'interface, ou adresse en cours d'abandon). Tester les deux formes garde le bon résultat
/// le jour où webrtc-util lira juste.
#[cfg(any(windows, test))]
fn repair_ipv6(read: Ipv6Addr, is_local: impl Fn(Ipv6Addr) -> bool) -> Option<Ipv6Addr> {
    if is_local(read) {
        return Some(read);
    }
    let swapped = Ipv6Addr::from(read.segments().map(u16::swap_bytes));
    is_local(swapped).then_some(swapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Adresse relevée le 2026-12-05 : BDS annonce 2001:861:5409:6540:1893:de9b:5a29:97fe, que
    /// webrtc-util lit 120:6108:954:4065:9318:9bde:295a:fe97.
    #[test]
    fn swapped_groups_are_put_back() {
        let real: Ipv6Addr = "2001:861:5409:6540:1893:de9b:5a29:97fe".parse().unwrap();
        let read: Ipv6Addr = "120:6108:954:4065:9318:9bde:295a:fe97".parse().unwrap();
        assert_eq!(repair_ipv6(read, |ip| ip == real), Some(real));
        assert_eq!(repair_ipv6(real, |ip| ip == real), Some(real));
        assert_eq!(repair_ipv6(read, |_| false), None);
    }
}
