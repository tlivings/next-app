use super::*;
use serde::de::DeserializeOwned;
use snow::{Builder, TransportState};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::time::Duration;

const MAX_MESSAGE: usize = 8 * 1024 * 1024;
const CHUNK: usize = 60 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn readable(socket: &impl AsRawFd, timeout: Duration) -> Result<bool> {
    let mut fd = libc::pollfd {
        fd: socket.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // The descriptor stays borrowed for the duration of this one-element poll.
    let n = unsafe { libc::poll(&mut fd, 1, timeout.as_millis() as i32) };
    if n >= 0 {
        return Ok(n != 0);
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::Interrupted {
        return Ok(false);
    }
    Err(error.into())
}

fn builder() -> Builder<'static> {
    Builder::new("Noise_IK_25519_ChaChaPoly_BLAKE2s".parse().unwrap())
        .prologue(b"gtd/project-sync/1")
        .unwrap()
}

#[derive(Serialize, Deserialize)]
pub struct Identity {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    private: Vec<u8>,
    pub public: Vec<u8>,
    #[serde(skip)]
    external: Option<std::sync::Arc<[u8; 32]>>,
}

impl Identity {
    #[cfg(feature = "host")]
    pub fn new() -> Result<Self> {
        let key = builder().generate_keypair()?;
        Ok(Self {
            private: key.private,
            public: key.public,
            external: None,
        })
    }

    pub(super) fn external(public: [u8; 32], key: std::sync::Arc<[u8; 32]>) -> Self {
        Self {
            private: vec![],
            public: public.into(),
            external: Some(key),
        }
    }

    pub(super) fn stored(&self) -> bool {
        !self.private.is_empty()
    }
}

pub struct Channel {
    socket: TcpStream,
    transport: TransportState,
    packet: Vec<u8>,
    data: Vec<u8>,
    #[cfg(feature = "host")]
    pub peer: String,
}

fn send_frame(socket: &mut TcpStream, packet: &mut [u8], n: usize) -> Result<()> {
    packet[..2].copy_from_slice(&u16::try_from(n)?.to_be_bytes());
    socket.write_all(&packet[..2 + n])?;
    Ok(())
}

fn frame<'a>(socket: &mut TcpStream, buf: &'a mut [u8]) -> Result<&'a [u8]> {
    let mut size = [0; 2];
    socket.read_exact(&mut size)?;
    let buf = buf
        .get_mut(..usize::from(u16::from_be_bytes(size)))
        .ok_or("Oversized frame")?;
    socket.read_exact(buf)?;
    Ok(buf)
}

impl Channel {
    pub fn connect(id: &Identity, remote: &Remote) -> Result<Self> {
        let socket = TcpStream::connect_timeout(&remote.address, TIMEOUT)?;
        Self::handshake(socket, id, Some(&remote.public))
    }

    pub fn handshake(mut socket: TcpStream, id: &Identity, remote: Option<&[u8]>) -> Result<Self> {
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        let private = id
            .external
            .as_deref()
            .map_or(id.private.as_slice(), |k| k.as_slice());
        let base = builder().local_private_key(private)?;
        let mut state = match remote {
            Some(key) => base.remote_public_key(key)?.build_initiator()?,
            #[cfg(feature = "host")]
            None => base.build_responder()?,
            #[cfg(not(feature = "host"))]
            None => return Err("Responder requires the sync host feature".into()),
        };
        let mut buf = [0; 258];
        while !state.is_handshake_finished() {
            if state.is_my_turn() {
                let n = state.write_message(&[], &mut buf[2..])?;
                send_frame(&mut socket, &mut buf, n)?;
            } else {
                let packet = frame(&mut socket, &mut buf[..256])?;
                if state.read_message(packet, &mut [0; 256])? != 0 {
                    return Err("Unexpected handshake payload".into());
                }
            }
        }
        let peer_key = state.get_remote_static().ok_or("Missing peer identity")?;
        #[cfg(feature = "host")]
        let peer = hex(peer_key);
        #[cfg(not(feature = "host"))]
        let _ = peer_key;
        Ok(Self {
            socket,
            transport: state.into_transport_mode()?,
            packet: vec![0; 2 + CHUNK + 16],
            data: Vec::new(),
            #[cfg(feature = "host")]
            peer,
        })
    }

    pub fn readable(&self, timeout: Duration) -> Result<bool> {
        readable(&self.socket, timeout)
    }

    pub fn send(&mut self, value: &impl Serialize) -> Result<()> {
        let data = &mut self.data;
        data.clear();
        serde_json::to_writer(&mut *data, value)?;
        if data.len() > MAX_MESSAGE {
            return Err("Sync message too large".into());
        }
        for chunk in
            std::iter::once(&(data.len() as u32).to_be_bytes()[..]).chain(data.chunks(CHUNK))
        {
            let n = self.transport.write_message(chunk, &mut self.packet[2..])?;
            send_frame(&mut self.socket, &mut self.packet, n)?;
        }
        Ok(())
    }

    pub fn read<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut size = [0; 4];
        if self
            .transport
            .read_message(frame(&mut self.socket, &mut self.packet)?, &mut size)?
            != 4
        {
            return Err("Missing length".into());
        }
        let len = u32::from_be_bytes(size) as usize;
        if len > MAX_MESSAGE {
            return Err("Sync message too large".into());
        }
        self.data.resize(len, 0);
        for part in self.data.chunks_mut(CHUNK) {
            if self
                .transport
                .read_message(frame(&mut self.socket, &mut self.packet)?, part)?
                != part.len()
            {
                return Err("Invalid chunk".into());
            }
        }
        Ok(serde_json::from_slice(&self.data)?)
    }
}
