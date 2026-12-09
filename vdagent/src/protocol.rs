//! SPICE guest agent wire format (spice-protocol's `vd_agent.h`): the clipboard
//! and pointer subset.
//!
//! The virtio port carries chunks: `VDIChunkHeader { port: u32, size: u32 }`
//! followed by `size` bytes. Chunk payloads, per port, concatenate into
//! messages: `VDAgentMessage { protocol: u32, type: u32, opaque: u64, size: u32 }`
//! followed by `size` bytes. Everything is little-endian. A message always
//! starts at a chunk boundary, and long messages span several chunks of at
//! most `MAX_CHUNK_DATA` bytes.

/// Messages to and from the SPICE client (the host's viewer, e.g. UTM).
pub const CLIENT_PORT: u32 = 1;
/// Messages from the SPICE server itself (e.g. CLIENT_DISCONNECTED).
pub const SERVER_PORT: u32 = 2;

const PROTOCOL: u32 = 1;
const CHUNK_HEADER: usize = 8;
const MESSAGE_HEADER: usize = 20;
const MAX_CHUNK_DATA: usize = 2048;
/// Anything bigger is a framing error, not a clipboard.
const MAX_MESSAGE: usize = 512 << 20;

pub mod msg {
    pub const MOUSE_STATE: u32 = 1;
    pub const CLIPBOARD: u32 = 4;
    pub const ANNOUNCE_CAPABILITIES: u32 = 6;
    pub const CLIPBOARD_GRAB: u32 = 7;
    pub const CLIPBOARD_REQUEST: u32 = 8;
    pub const CLIPBOARD_RELEASE: u32 = 9;
    pub const CLIENT_DISCONNECTED: u32 = 13;
}

/// Capability bit numbers (`VD_AGENT_CAP_*`).
pub mod cap {
    pub const MOUSE_STATE: u32 = 0;
    pub const CLIPBOARD_BY_DEMAND: u32 = 5;
    pub const GUEST_LINEEND_LF: u32 = 8;
}

/// Clipboard data types (`VD_AGENT_CLIPBOARD_*`).
pub mod ctype {
    pub const NONE: u32 = 0;
    pub const UTF8_TEXT: u32 = 1;
    pub const IMAGE_PNG: u32 = 2;
    pub const IMAGE_BMP: u32 = 3;
    pub const IMAGE_TIFF: u32 = 4;
    pub const IMAGE_JPG: u32 = 5;
}

#[derive(Debug)]
pub struct Message {
    pub port: u32,
    pub kind: u32,
    pub data: Vec<u8>,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Reassembles messages from the raw byte stream read off the port.
#[derive(Default)]
pub struct Decoder {
    raw: Vec<u8>,
    /// Message bytes so far, for CLIENT_PORT and SERVER_PORT.
    ports: [Vec<u8>; 2],
}

impl Decoder {
    pub fn reset(&mut self) {
        self.raw.clear();
        self.ports.iter_mut().for_each(Vec::clear);
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Message> {
        self.raw.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut at = 0;
        while self.raw.len() - at >= CHUNK_HEADER {
            let port = u32_at(&self.raw, at);
            let size = u32_at(&self.raw, at + 4) as usize;
            if self.raw.len() - at - CHUNK_HEADER < size {
                break;
            }
            let data = &self.raw[at + CHUNK_HEADER..at + CHUNK_HEADER + size];
            at += CHUNK_HEADER + size;
            let idx = match port {
                CLIENT_PORT => 0,
                SERVER_PORT => 1,
                _ => {
                    log::debug!("chunk for unknown port {port}, dropped");
                    continue;
                }
            };
            let buf = &mut self.ports[idx];
            buf.extend_from_slice(data);
            while buf.len() >= MESSAGE_HEADER {
                let protocol = u32_at(buf, 0);
                let len = u32_at(buf, 16) as usize;
                if protocol != PROTOCOL || len > MAX_MESSAGE {
                    log::warn!("bad message header (protocol {protocol}, size {len}), resyncing");
                    buf.clear();
                    break;
                }
                if buf.len() < MESSAGE_HEADER + len {
                    break;
                }
                out.push(Message {
                    port,
                    kind: u32_at(buf, 4),
                    data: buf[MESSAGE_HEADER..MESSAGE_HEADER + len].to_vec(),
                });
                buf.drain(..MESSAGE_HEADER + len);
            }
        }
        self.raw.drain(..at);
        out
    }
}

/// Frames one message to the client as port chunks.
pub fn encode(kind: u32, data: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(MESSAGE_HEADER + data.len());
    message.extend_from_slice(&PROTOCOL.to_le_bytes());
    message.extend_from_slice(&kind.to_le_bytes());
    message.extend_from_slice(&0u64.to_le_bytes());
    message.extend_from_slice(&(data.len() as u32).to_le_bytes());
    message.extend_from_slice(data);

    let mut out = Vec::with_capacity(message.len() + message.len() / MAX_CHUNK_DATA * 8 + 8);
    for chunk in message.chunks(MAX_CHUNK_DATA) {
        out.extend_from_slice(&CLIENT_PORT.to_le_bytes());
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

/// `VDAgentAnnounceCapabilities { request: u32, caps: u32[] }`.
pub fn announce_capabilities(request: bool) -> Vec<u8> {
    let caps: u32 = (1 << cap::MOUSE_STATE) | (1 << cap::CLIPBOARD_BY_DEMAND) | (1 << cap::GUEST_LINEEND_LF);
    let mut data = Vec::with_capacity(8);
    data.extend_from_slice(&(request as u32).to_le_bytes());
    data.extend_from_slice(&caps.to_le_bytes());
    data
}

pub fn u32_list(data: &[u8]) -> Vec<u32> {
    data.chunks_exact(4).map(|c| u32_at(c, 0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_across_chunks_and_reads() {
        let payload: Vec<u8> = (0..5000u32).map(|i| i as u8).collect();
        let mut wire = encode(msg::CLIPBOARD, &payload);
        wire.extend(encode(msg::CLIPBOARD_RELEASE, &[]));
        let mut dec = Decoder::default();
        let mut got = Vec::new();
        for piece in wire.chunks(777) {
            got.extend(dec.feed(piece));
        }
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].kind, msg::CLIPBOARD);
        assert_eq!(got[0].data, payload);
        assert_eq!(got[1].kind, msg::CLIPBOARD_RELEASE);
        assert!(got[1].data.is_empty());
    }
}
