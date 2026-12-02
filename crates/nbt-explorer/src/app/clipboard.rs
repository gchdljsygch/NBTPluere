//! The system clipboard holds a tag name and serialized NBT payload in base64.

use super::App;
use nbt_model::shared::{deserialize_tag_from_bytes, serialize_tag_to_bytes};
use nbt_model::{deep_copy_shared, ClipboardData};

impl App {
    pub(super) fn set_clipboard(&mut self, data: ClipboardData) {
        if let Some(board) = self.clipboard.as_mut() {
            let _ = board.set_text(encode_clipboard(&data));
        }
        self.clipboard_data = Some(data);
    }

    pub(super) fn read_clipboard(&mut self) {
        let Some(board) = self.clipboard.as_mut() else {
            return;
        };
        let Ok(text) = board.get_text() else {
            return;
        };
        if let Some(data) = decode_clipboard(&text) {
            self.clipboard_data = Some(data);
        }
    }
}

fn encode_clipboard(data: &ClipboardData) -> String {
    let bytes = serialize_tag_to_bytes(&data.tag).unwrap_or_default();
    let name = data.name.clone().unwrap_or_default();
    format!(
        "NBTExplorer1:{}:{}",
        base64_encode(name.as_bytes()),
        base64_encode(&bytes)
    )
}

fn decode_clipboard(text: &str) -> Option<ClipboardData> {
    let rest = text.trim().strip_prefix("NBTExplorer1:")?;
    let (name_b64, data_b64) = rest.split_once(':')?;
    let name_bytes = base64_decode(name_b64)?;
    let data_bytes = base64_decode(data_b64)?;
    let tag = deserialize_tag_from_bytes(&data_bytes)?;
    Some(ClipboardData {
        name: Some(String::from_utf8_lossy(&name_bytes).into_owned()),
        tag: deep_copy_shared(&tag),
    })
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 0x3F] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(triple >> 6) as usize & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[triple as usize & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut values = Vec::new();
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        values.push(value);
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for chunk in values.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() > 2 {
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
        }
        if chunk.len() > 3 {
            out.push((chunk[2] << 6) | chunk[3]);
        }
    }
    Some(out)
}
