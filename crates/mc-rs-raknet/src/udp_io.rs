//! Lecture et écriture du socket UDP hors de la boucle principale.
//!
//! RakLib fait tourner RakNet dans son propre thread (`RakLibServer`), séparé du thread principal de
//! PocketMine-MP, et donne au socket des tampons de 8 Mio (`ServerSocket`). Ici, deux tâches tokio lisent et
//! écrivent le socket : la boucle principale ne fait plus d'appel système par datagramme, et le socket est
//! vidé même quand un tick est long. Sans elles, trente joueurs qui chargent des chunks passaient plus de
//! la moitié de la boucle dans `send_to`, et les datagrammes reçus débordaient du tampon du système
//! (dev-docs/40-PERFORMANCE.md).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::mpsc;

/// Tampons d'émission et de réception du socket (RakLib `ServerSocket` : `1024 * 1024 * 8`).
const SOCKET_BUFFER_BYTES: usize = 8 * 1024 * 1024;

/// Plus grand datagramme lu (la MTU RakNet est plafonnée à 1492 octets).
const MAX_DATAGRAM_BYTES: usize = 2048;

/// Un datagramme et son pair.
pub type Datagram = (Vec<u8>, SocketAddr);

/// File des datagrammes à envoyer, écrits dans l'ordre par la tâche d'émission.
pub type Outbound = mpsc::UnboundedSender<Datagram>;

/// Les deux files du socket : datagrammes reçus et datagrammes à envoyer.
pub struct UdpIo {
    pub outbound: Outbound,
    inbound: mpsc::UnboundedReceiver<Datagram>,
}

impl UdpIo {
    /// Agrandit les tampons du socket et lance ses tâches de lecture et d'écriture.
    pub fn start(socket: UdpSocket) -> Self {
        let sock = socket2::SockRef::from(&socket);
        for (what, result) in [
            ("réception", sock.set_recv_buffer_size(SOCKET_BUFFER_BYTES)),
            ("émission", sock.set_send_buffer_size(SOCKET_BUFFER_BYTES)),
        ] {
            if let Err(e) = result {
                tracing::warn!("Tampon de {what} du socket UDP non agrandi : {e}");
            }
        }
        let socket = Arc::new(socket);
        let (outbound, mut to_send) = mpsc::unbounded_channel::<Datagram>();
        let (received, inbound) = mpsc::unbounded_channel::<Datagram>();
        let writer = Arc::clone(&socket);
        tokio::spawn(async move {
            while let Some((data, addr)) = to_send.recv().await {
                let _ = writer.send_to(&data, addr).await;
            }
        });
        tokio::spawn(async move {
            let mut buf = [0u8; MAX_DATAGRAM_BYTES];
            let mut errors: u64 = 0;
            loop {
                match socket.recv_from(&mut buf).await {
                    Ok((len, addr)) => {
                        if len > 0 && received.send((buf[..len].to_vec(), addr)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        // Erreur journalisée à la première occurrence puis toutes les 500, avec une pause pour
                        // qu'une erreur continue (WSAECONNRESET sous Windows) ne fasse pas tourner la tâche à vide.
                        if errors.is_multiple_of(500) {
                            tracing::warn!(
                                "recv_from error #{errors}: kind={:?} raw_os={:?} msg={}",
                                e.kind(),
                                e.raw_os_error(),
                                e
                            );
                        }
                        errors += 1;
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                }
            }
        });
        Self { outbound, inbound }
    }

    /// Prochain datagramme reçu ; attend s'il n'y en a pas. `None` si la tâche de lecture s'est arrêtée.
    pub async fn recv(&mut self) -> Option<Datagram> {
        self.inbound.recv().await
    }

    /// Datagramme déjà reçu, sans attendre.
    pub fn try_recv(&mut self) -> Option<Datagram> {
        self.inbound.try_recv().ok()
    }

    /// Met un datagramme dans la file d'émission.
    pub fn send(&self, data: Vec<u8>, addr: SocketAddr) {
        let _ = self.outbound.send((data, addr));
    }
}
