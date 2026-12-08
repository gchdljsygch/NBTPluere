use crate::CompressionType;
use nbt_text::{I18n, Key};
use std::{error::Error, fmt, io, path::PathBuf};

#[derive(Debug)]
pub enum RegionError {
    Open(io::Error),
    Closed,
    InvalidFile,
    InvalidLength { length: usize, x: i32, z: i32 },
    SectorLimit { x: i32, z: i32 },
    InvalidCoordinates { x: i32, z: i32 },
    InvalidRange { x: i32, z: i32 },
}
impl RegionError {
    pub fn render(&self, i18n: I18n) -> String {
        match self {
            Self::Open(e) => i18n.format(Key::RegionOpen, &[e]),
            Self::Closed => i18n.text(Key::RegionClosed).into(),
            Self::InvalidFile => i18n.text(Key::InvalidRegion).into(),
            Self::InvalidLength { length, x, z } => i18n.format(Key::ChunkLength, &[length, x, z]),
            Self::SectorLimit { x, z } => i18n.format(Key::ChunkLimit, &[x, z]),
            Self::InvalidCoordinates { x, z } => i18n.format(Key::ChunkCoords, &[x, z]),
            Self::InvalidRange { x, z } => i18n.format(Key::ChunkRange, &[x, z]),
        }
    }
}
impl fmt::Display for RegionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render(I18n::default()))
    }
}
impl Error for RegionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Open(e) => Some(e),
            _ => None,
        }
    }
}
#[derive(Debug)]
pub enum NbtError {
    Io(io::Error),
    EndOfStream,
    NegativeLength,
    InvalidType(u8),
    NoRoot,
    UnsupportedFormat(&'static str),
    Compression {
        codec: CompressionType,
        source: io::Error,
    },
    Region(RegionError),
    NestingLimit(usize),
    ReadOnly,
    ReplaceBackup {
        path: PathBuf,
        source: io::Error,
    },
}
impl NbtError {
    pub fn render(&self, i18n: I18n) -> String {
        match self {
            Self::Io(e) => e.to_string(),
            Self::Region(e) => e.render(i18n),
            Self::EndOfStream => i18n.text(Key::EndOfStream).into(),
            Self::NegativeLength => i18n.text(Key::NegativeLength).into(),
            Self::InvalidType(t) => i18n.format(Key::InvalidType, &[t]),
            Self::NoRoot => i18n.text(Key::NoRoot).into(),
            Self::UnsupportedFormat(format) => i18n.format(Key::UnsupportedFormat, &[format]),
            Self::Compression { codec, source } => i18n.format(
                Key::Decompress,
                &[
                    &match codec {
                        CompressionType::None => "raw",
                        CompressionType::GZip => "gzip",
                        CompressionType::Zlib => "zlib",
                        CompressionType::Deflate => "deflate",
                    },
                    source,
                ],
            ),
            Self::NestingLimit(n) => i18n.format(Key::NestingLimit, &[n]),
            Self::ReadOnly => i18n.text(Key::ReadOnly).into(),
            Self::ReplaceBackup { path, source } => {
                i18n.format(Key::ReplaceBackup, &[&path.display(), source])
            }
        }
    }
}
impl fmt::Display for NbtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render(I18n::default()))
    }
}
impl Error for NbtError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(e)
            | Self::Compression { source: e, .. }
            | Self::ReplaceBackup { source: e, .. } => Some(e),
            Self::Region(e) => Some(e),
            _ => None,
        }
    }
}
impl From<io::Error> for NbtError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<RegionError> for NbtError {
    fn from(e: RegionError) -> Self {
        Self::Region(e)
    }
}
pub type Result<T> = std::result::Result<T, NbtError>;
