//! Error type shared by the crate.
//!
//! The message strings mirror Substrate's `NBTException` constants because the
//! original application prints exception messages straight to the console on
//! some paths.

use std::fmt;

/// `NBTException.MSG_GZIP_ENDOFSTREAM`
pub const MSG_ENDOFSTREAM: &str = "Gzip Error: Unexpected end of stream";
/// `NBTException.MSG_READ_NEG`
pub const MSG_READ_NEG: &str = "Read Error: Negative length";
/// `NBTException.MSG_READ_TYPE`
pub const MSG_READ_TYPE: &str = "Read Error: Invalid value type";

#[derive(Debug)]
pub enum NbtError {
    Io(std::io::Error),
    /// Unexpected end of stream while reading a tag.
    EndOfStream,
    /// A length prefix was negative.
    NegativeLength,
    /// A tag/type byte was outside the known range.
    InvalidType(u8),
    /// The file/stream did not contain a compound root tag.
    NoRoot,
    /// Decompression failed.
    Compression(String),
    /// A region file operation failed.
    Region(String),
    /// Payload/value was not valid for the requested operation.
    InvalidData(String),
}

impl fmt::Display for NbtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NbtError::Io(e) => write!(f, "{}", e),
            NbtError::EndOfStream => f.write_str(MSG_ENDOFSTREAM),
            NbtError::NegativeLength => f.write_str(MSG_READ_NEG),
            NbtError::InvalidType(t) => write!(f, "{} ({})", MSG_READ_TYPE, t),
            NbtError::NoRoot => f.write_str("Not an NBT file: root tag is not TAG_Compound"),
            NbtError::Compression(m) => f.write_str(m),
            NbtError::Region(m) => f.write_str(m),
            NbtError::InvalidData(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for NbtError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NbtError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for NbtError {
    fn from(e: std::io::Error) -> Self {
        NbtError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, NbtError>;
