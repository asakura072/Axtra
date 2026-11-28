use super::*;
use std::io::Write;
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};

enum Socket {
    Stream(TcpStream),
    Listener(TcpListener),
    Datagram(UdpSocket),
}

static SOCKETS: Registry<Socket> = Registry::new();

fn socket_kind(expected: &str) -> Fault {
    Fault::new("ResourceError", format!("expected {expected}"))
}

impl State {
    #[inline(always)]
    pub(super) fn std_net<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
        c: Handle,
    ) -> FaultResult<Handle> {
        let error = os_error("NetworkError");
        if matches!(OP, TCP_CONNECT..=UDP_BIND) {
            let address = self.word(a)?;
            let socket = match OP {
                TCP_CONNECT => TcpStream::connect(address.as_ref()).map(Socket::Stream),
                TCP_LISTEN => TcpListener::bind(address.as_ref()).map(Socket::Listener),
                UDP_BIND => UdpSocket::bind(address.as_ref()).map(Socket::Datagram),
                _ => unreachable!(),
            }
            .map_err(error)?;
            return Ok(self.std_box_uint(SOCKETS.insert(socket)));
        }
        if OP == RESOLVE {
            let name = self.word(a)?;
            let address = if name.parse::<std::net::IpAddr>().is_ok() || !name.contains(':') {
                std::borrow::Cow::Owned(if name.contains(':') {
                    format!("[{name}]:0")
                } else {
                    format!("{name}:0")
                })
            } else {
                name
            };
            let mut resolved = address
                .to_socket_addrs()
                .map_err(error)?
                .collect::<Vec<_>>();
            resolved.sort_unstable();
            resolved.dedup();
            return Ok(self.std_box_strings(resolved.into_iter().map(|addr| addr.to_string())));
        }
        let id = self.std_uint(a)?;
        if OP == NET_CLOSE {
            SOCKETS.remove(id)?;
            return Ok(0);
        }
        let socket = SOCKETS.get(id)?;
        match (OP, &*socket) {
            (NET_ACCEPT, Socket::Listener(listener)) => {
                let (stream, _) = listener.accept().map_err(error)?;
                Ok(self.std_box_uint(SOCKETS.insert(Socket::Stream(stream))))
            }
            (NET_READ, Socket::Stream(stream)) => {
                let bytes = limited_read(stream, self.std_uint(b)?).map_err(error)?;
                Ok(self.std_box_bytes(&bytes))
            }
            (NET_WRITE, Socket::Stream(stream)) => {
                let written = (&*stream).write(&self.std_bytes(b)?).map_err(error)?;
                Ok(self.std_box_uint(written as u64))
            }
            (NET_SHUTDOWN, Socket::Stream(stream)) => {
                let how = match self.word(b)?.as_ref() {
                    "read" => Shutdown::Read,
                    "write" => Shutdown::Write,
                    "both" => Shutdown::Both,
                    _ => {
                        return Err(value_error(
                            "shutdown direction must be read, write or both",
                        ));
                    }
                };
                stream.shutdown(how).map_err(error)?;
                Ok(0)
            }
            (LOCAL_ADDRESS, socket) => {
                let address = match socket {
                    Socket::Stream(socket) => socket.local_addr(),
                    Socket::Listener(socket) => socket.local_addr(),
                    Socket::Datagram(socket) => socket.local_addr(),
                }
                .map_err(error)?;
                Ok(self.std_box_text(address.to_string()))
            }
            (REMOTE_ADDRESS, Socket::Stream(stream)) => {
                let address = stream.peer_addr().map_err(error)?;
                Ok(self.std_box_text(address.to_string()))
            }
            (SET_TIMEOUT, Socket::Stream(_) | Socket::Datagram(_)) => {
                let seconds = self.native_real(b)?.0;
                let timeout = duration(seconds)?;
                let timeout = (seconds > 0.0).then_some(timeout.max(Duration::from_nanos(1)));
                match &*socket {
                    Socket::Stream(socket) => {
                        socket
                            .set_read_timeout(timeout)
                            .map_err(os_error("NetworkError"))?;
                        socket.set_write_timeout(timeout)
                    }
                    Socket::Datagram(socket) => {
                        socket
                            .set_read_timeout(timeout)
                            .map_err(os_error("NetworkError"))?;
                        socket.set_write_timeout(timeout)
                    }
                    Socket::Listener(_) => unreachable!(),
                }
                .map_err(error)?;
                Ok(0)
            }
            (SET_NONBLOCKING, socket) => {
                let enabled = self.boolean(b);
                match socket {
                    Socket::Stream(socket) => socket.set_nonblocking(enabled),
                    Socket::Listener(socket) => socket.set_nonblocking(enabled),
                    Socket::Datagram(socket) => socket.set_nonblocking(enabled),
                }
                .map_err(error)?;
                Ok(0)
            }
            (SEND_TO, Socket::Datagram(socket)) => {
                let bytes = self.std_bytes(b)?;
                let written = socket
                    .send_to(&bytes, self.word(c)?.as_ref())
                    .map_err(error)?;
                Ok(self.std_box_uint(written as u64))
            }
            (RECV_FROM, Socket::Datagram(socket)) => {
                let mut bytes = vec![0; self.std_uint(b)?.min(u16::MAX.into()) as usize];
                let (length, address) = socket.recv_from(&mut bytes).map_err(error)?;
                let data = self.std_box_bytes(&bytes[..length]);
                let address = self.std_box_text(address.to_string());
                Ok(self.std_record(&[("data", data), ("address", address)]))
            }
            (NET_ACCEPT, _) => Err(socket_kind("a TCP listener")),
            (SEND_TO | RECV_FROM, _) => Err(socket_kind("a UDP socket")),
            (SET_TIMEOUT, _) => Err(socket_kind("a TCP connection or UDP socket")),
            _ => Err(socket_kind("a TCP connection")),
        }
    }
}
