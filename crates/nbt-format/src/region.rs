//! MCR/MCA region files (`Substrate.Core.RegionFile`).
//!
//! Supported layouts:
//!
//! * Classic region files (`r.X.Z.mcr`) and Anvil region files
//!   (`r.X.Z.mca`) — 4 KiB sectors, 1024 offset/length entries and 1024
//!   timestamps in the first two sectors.
//! * Cubic Chunks region files (`r2.X.Y.Z.mcr` / `.mca`) — 256-byte sectors,
//!   still 1024 chunk columns per file.
//!
//! Chunks are stored as zlib-compressed NBT ("version 2"); version 1 gzip
//! chunks are read for compatibility.  Allocation mirrors the original Java
//! algorithm used by Substrate, including the `(length + 5) / sector + 1`
//! sector count and the 256-sector (1 MiB) chunk limit.
//!
//! Deviations from the upstream Substrate source, both required for cubic
//! region files to stay self-consistent (the reader already uses these
//! locations):
//!
//! * the timestamp table starts at `sector_ints * 4` bytes (4096) instead of
//!   `sector_bytes`, which would overlap the offset table for 256-byte
//!   sectors;
//! * file length padding uses `length % sector_bytes` rather than a hard-coded
//!   `& 0xfff` mask.
//!
//! For classic/Anvil files these are identical to the original behaviour.

use crate::compression::{compress_bytes, decompress_bytes, CompressionType};
use crate::error::{NbtError, Result};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SECTOR_BYTES: usize = 4096;
pub const SECTOR_INTS: usize = SECTOR_BYTES / 4;
pub const CUBIC_SECTOR_BYTES: usize = 256;

const VERSION_GZIP: u8 = 1;
const VERSION_DEFLATE: u8 = 2;
const CHUNK_HEADER_SIZE: usize = 5;

/// `Substrate.Core.RegionKey`
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RegionKey {
    pub x: i32,
    pub z: i32,
}

impl RegionKey {
    pub const INVALID: RegionKey = RegionKey {
        x: i32::MIN,
        z: i32::MIN,
    };

    pub fn new(x: i32, z: i32) -> RegionKey {
        RegionKey { x, z }
    }

    pub fn is_valid(&self) -> bool {
        *self != RegionKey::INVALID
    }
}

impl std::fmt::Display for RegionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({}, {})", self.x, self.z)
    }
}

/// Alias matching the original class name used by NBTExplorer.
pub type RegionCoordinates = RegionKey;

pub struct RegionFile {
    path: PathBuf,
    file: Option<File>,
    cubic: bool,
    sector_bytes: usize,
    sector_ints: usize,
    /// Offset/length table, `x + z * 32`.
    offsets: Vec<i32>,
    timestamps: Vec<i32>,
    sector_free: Vec<bool>,
    size_delta: i64,
}

impl RegionFile {
    /// Opens a classic/Anvil region file, creating it when missing.
    pub fn open(path: impl AsRef<Path>) -> Result<RegionFile> {
        Self::open_layout(path, SECTOR_BYTES, false)
    }

    /// Opens a Cubic Chunks region file (`r2.x.y.z.mca`), creating it when
    /// missing.
    pub fn open_cubic(path: impl AsRef<Path>) -> Result<RegionFile> {
        Self::open_layout(path, CUBIC_SECTOR_BYTES, true)
    }

    fn open_layout(path: impl AsRef<Path>, sector_bytes: usize, cubic: bool) -> Result<RegionFile> {
        let path = path.as_ref().to_path_buf();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| NbtError::Region(format!("Could not open region file: {e}")))?;

        Self::from_file(path, file, sector_bytes, cubic)
    }

    fn from_file(path: PathBuf, file: File, sector_bytes: usize, cubic: bool) -> Result<Self> {
        let mut region = RegionFile {
            path,
            file: Some(file),
            cubic,
            sector_bytes,
            // Substrate keeps SectorInts at 4096/4 for the cubic subclass too.
            sector_ints: SECTOR_INTS,
            offsets: vec![0; SECTOR_INTS],
            timestamps: vec![0; SECTOR_INTS],
            sector_free: Vec::new(),
            size_delta: 0,
        };
        region.read_file()?;
        Ok(region)
    }

    /// Apply a whole editor save to a private copy, then switch all users of
    /// this region to the committed file handle and its new sector tables.
    pub fn edit_atomically(&mut self, edit: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let path = self.path.clone();
        self.file_mut()?;
        let staged = crate::atomic_save::replace(&path, |file| {
            std::io::copy(&mut File::open(&path)?, file)?;
            let mut region = Self::from_file(
                path.clone(),
                file.try_clone()?,
                self.sector_bytes,
                self.cubic,
            )?;
            edit(&mut region)?;
            // Windows requires our destination handle to be closed during replacement.
            self.close();
            Ok(region)
        });
        match staged {
            Ok(region) => {
                *self = region;
                Ok(())
            }
            Err(error) => {
                if self.file.is_none() {
                    self.file = Some(OpenOptions::new().read(true).write(true).open(path)?);
                }
                Err(error)
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_cubic(&self) -> bool {
        self.cubic
    }

    pub fn sector_bytes(&self) -> usize {
        self.sector_bytes
    }

    pub fn sector_ints(&self) -> usize {
        self.sector_ints
    }

    /// Number of sectors currently tracked (including the two header sectors).
    pub fn sector_count(&self) -> usize {
        self.sector_free.len()
    }

    /// `GetSizeDelta` — growth since the last call.
    pub fn take_size_delta(&mut self) -> i64 {
        let delta = self.size_delta;
        self.size_delta = 0;
        delta
    }

    fn file_mut(&mut self) -> Result<&mut File> {
        self.file
            .as_mut()
            .ok_or_else(|| NbtError::Region("Region file is closed".to_string()))
    }

    fn timestamp_table_offset(&self) -> u64 {
        // See module docs: reader and writer must agree, and `SectorInts * 4`
        // is the real header size for both layouts.
        (self.sector_ints * 4) as u64
    }

    fn header_sectors(&self) -> usize {
        (2 * self.sector_ints * 4).div_ceil(self.sector_bytes)
    }

    fn metadata_len(&self) -> Result<u64> {
        let file = self
            .file
            .as_ref()
            .ok_or_else(|| NbtError::Region("Region file is closed".to_string()))?;
        Ok(file
            .metadata()
            .map_err(|e| NbtError::Region(e.to_string()))?
            .len())
    }

    fn read_file(&mut self) -> Result<()> {
        let sector_bytes = self.sector_bytes;
        let sector_ints = self.sector_ints;

        let mut length = self.metadata_len()?;

        // Substrate: a file smaller than one sector is initialised with an
        // all-zero offset and timestamp table (SectorInts ints each).
        if length < sector_bytes as u64 {
            let zeros = vec![0u8; sector_ints * 4];
            {
                let file = self.file_mut()?;
                file.seek(SeekFrom::Start(0))
                    .map_err(|e| NbtError::Region(e.to_string()))?;
                // One zeroed offset table followed by one zeroed timestamp table.
                for _ in 0..2 {
                    file.write_all(&zeros)
                        .map_err(|e| NbtError::Region(e.to_string()))?;
                }
                file.flush().ok();
            }
            self.size_delta += (sector_bytes * 2) as i64;
            length = self.metadata_len()?;
        }

        // Grow to a whole number of sectors.
        let remainder = (length % sector_bytes as u64) as usize;
        if remainder != 0 {
            {
                let file = self.file_mut()?;
                file.seek(SeekFrom::End(0))
                    .map_err(|e| NbtError::Region(e.to_string()))?;
                file.write_all(&vec![0u8; remainder])
                    .map_err(|e| NbtError::Region(e.to_string()))?;
                file.flush().ok();
            }
            length = self.metadata_len()?;
        }

        let sector_count = (length / sector_bytes as u64) as usize;
        let header_sectors = self.header_sectors();
        if sector_count < header_sectors {
            return Err(NbtError::Region("Not a valid region file.".to_string()));
        }

        let mut sector_free = vec![true; sector_count];
        sector_free[..header_sectors].fill(false);

        // Offset table.
        let mut offsets_buffer = vec![0u8; sector_ints * 4];
        {
            let file = self.file_mut()?;
            file.seek(SeekFrom::Start(0))
                .map_err(|e| NbtError::Region(e.to_string()))?;
            read_full_or_zero(file, &mut offsets_buffer)?;
        }
        for i in 0..sector_ints {
            let bytes: [u8; 4] = offsets_buffer[i * 4..i * 4 + 4].try_into().unwrap();
            let offset = i32::from_be_bytes(bytes);
            self.offsets[i] = offset;
            let start = (offset as u32 >> 8) as usize;
            let end = start + (offset & 0xff) as usize;
            if let Some(sectors) = sector_free.get_mut(start..end) {
                sectors.fill(false);
            }
        }

        // Timestamp table (starts after the offset table, at SectorInts * 4).
        let timestamp_offset = self.timestamp_table_offset();
        let mut timestamp_buffer = vec![0u8; sector_ints * 4];
        {
            let file = self.file_mut()?;
            file.seek(SeekFrom::Start(timestamp_offset))
                .map_err(|e| NbtError::Region(e.to_string()))?;
            read_full_or_zero(file, &mut timestamp_buffer)?;
        }
        for i in 0..sector_ints {
            let bytes: [u8; 4] = timestamp_buffer[i * 4..i * 4 + 4].try_into().unwrap();
            self.timestamps[i] = i32::from_be_bytes(bytes);
        }

        self.sector_free = sector_free;
        Ok(())
    }

    fn index(x: i32, z: i32) -> Option<usize> {
        if (0..32).contains(&x) && (0..32).contains(&z) {
            Some(x as usize + z as usize * 32)
        } else {
            None
        }
    }

    pub fn has_chunk(&self, x: i32, z: i32) -> Option<bool> {
        Self::index(x, z).map(|index| self.offsets[index] != 0)
    }

    pub fn get_timestamp(&self, x: i32, z: i32) -> Option<i32> {
        Self::index(x, z).map(|index| self.timestamps[index])
    }

    /// Reads a chunk and returns its decompressed NBT payload.
    pub fn get_chunk_data(&mut self, x: i32, z: i32) -> Result<Option<Vec<u8>>> {
        let Some(index) = Self::index(x, z) else {
            return Ok(None);
        };
        let offset = self.offsets[index];
        if offset == 0 {
            return Ok(None);
        }

        let sector_number = (offset as u32 >> 8) as usize;
        let num_sectors = (offset & 0xFF) as usize;
        if sector_number + num_sectors > self.sector_free.len() {
            return Ok(None);
        }

        let sector_bytes = self.sector_bytes;
        let file = self.file_mut()?;
        file.seek(SeekFrom::Start((sector_number * sector_bytes) as u64))
            .map_err(|e| NbtError::Region(e.to_string()))?;

        let mut length_bytes = [0u8; 4];
        if read_full(file, &mut length_bytes)?.is_none() {
            return Ok(None);
        }
        let length = i32::from_be_bytes(length_bytes);
        if length < 0 {
            return Ok(None);
        }
        let length = length as usize;

        if length > sector_bytes * num_sectors {
            return Ok(None);
        }

        let mut version = [0u8; 1];
        if read_full(file, &mut version)?.is_none() {
            return Ok(None);
        }

        if length < 1 {
            return Err(NbtError::Region(format!(
                "Invalid chunk length {length} for chunk ({x}, {z})"
            )));
        }

        let mut data = vec![0u8; length - 1];
        if read_full(file, &mut data)?.is_none() {
            return Ok(None);
        }

        match version[0] {
            VERSION_GZIP => decompress_bytes(CompressionType::GZip, &data).map(Some),
            VERSION_DEFLATE => decompress_bytes(CompressionType::Zlib, &data).map(Some),
            _ => Ok(None),
        }
    }

    /// Compresses and stores a chunk payload (always zlib, version 2).
    pub fn write_chunk(&mut self, x: i32, z: i32, data: &[u8]) -> Result<()> {
        let Some(index) = Self::index(x, z) else {
            return Ok(());
        };
        let compressed = compress_bytes(CompressionType::Zlib, data)?;
        let length = compressed.len();

        let sector_bytes = self.sector_bytes;
        let offset = self.offsets[index];
        let mut sector_number = (offset as u32 >> 8) as usize;
        let sectors_allocated = (offset & 0xFF) as usize;
        let sectors_needed = (length + CHUNK_HEADER_SIZE) / sector_bytes + 1;

        // Maximum chunk size is 1 MiB (256 sectors).
        if sectors_needed >= 256 {
            return Err(NbtError::Region(format!(
                "Chunk ({x}, {z}) exceeds the sector limit"
            )));
        }

        let header_sectors = self.header_sectors();
        if sector_number >= header_sectors && sectors_allocated == sectors_needed {
            // Reuse the existing allocation.
            self.write_at(sector_number, &compressed)?;
        } else {
            // Free the old sectors.
            for i in 0..sectors_allocated {
                if (header_sectors..self.sector_free.len()).contains(&(sector_number + i)) {
                    self.sector_free[sector_number + i] = true;
                }
            }

            // Find a free run (faithful port of Substrate's scan).
            let mut run_start = self.sector_free.iter().position(|&free| free);
            let mut run_length = 0usize;
            if let Some(start) = run_start {
                for i in start..self.sector_free.len() {
                    if run_length != 0 {
                        if self.sector_free[i] {
                            run_length += 1;
                        } else {
                            run_length = 0;
                        }
                    } else if self.sector_free[i] {
                        run_start = Some(i);
                        run_length = 1;
                    }
                    if run_length >= sectors_needed {
                        break;
                    }
                }
            }

            if run_length >= sectors_needed {
                let start = run_start.expect("run exists");
                sector_number = start;
                self.set_offset(index, ((sector_number << 8) | sectors_needed) as i32)?;
                for i in 0..sectors_needed {
                    self.sector_free[sector_number + i] = false;
                }
                self.write_at(sector_number, &compressed)?;
            } else {
                // Grow the file.
                let empty = vec![0u8; sector_bytes];
                let start_sector = self.sector_free.len();
                {
                    let file = self.file_mut()?;
                    file.seek(SeekFrom::End(0))
                        .map_err(|e| NbtError::Region(e.to_string()))?;
                    for _ in 0..sectors_needed {
                        file.write_all(&empty)
                            .map_err(|e| NbtError::Region(e.to_string()))?;
                    }
                }
                for _ in 0..sectors_needed {
                    self.sector_free.push(false);
                }
                self.size_delta += (sector_bytes * sectors_needed) as i64;
                sector_number = start_sector;

                self.write_at(sector_number, &compressed)?;
                self.set_offset(index, ((sector_number << 8) | sectors_needed) as i32)?;
            }
        }

        let timestamp = now_timestamp();
        self.set_timestamp(index, timestamp)?;
        Ok(())
    }

    fn write_at(&mut self, sector_number: usize, data: &[u8]) -> Result<()> {
        let sector_bytes = self.sector_bytes;
        let file = self.file_mut()?;
        file.seek(SeekFrom::Start((sector_number * sector_bytes) as u64))
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.write_all(&((data.len() + 1) as i32).to_be_bytes())
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.write_all(&[VERSION_DEFLATE])
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.write_all(data)
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.flush().ok();
        Ok(())
    }

    fn set_offset(&mut self, index: usize, offset: i32) -> Result<()> {
        let file = self.file_mut()?;
        file.seek(SeekFrom::Start((index * 4) as u64))
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.write_all(&offset.to_be_bytes())
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.flush()?;
        self.offsets[index] = offset;
        Ok(())
    }

    fn set_timestamp(&mut self, index: usize, value: i32) -> Result<()> {
        let position = self.timestamp_table_offset() + (index * 4) as u64;
        let file = self.file_mut()?;
        file.seek(SeekFrom::Start(position))
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.write_all(&value.to_be_bytes())
            .map_err(|e| NbtError::Region(e.to_string()))?;
        file.flush()?;
        self.timestamps[index] = value;
        Ok(())
    }

    pub fn delete_chunk(&mut self, x: i32, z: i32) -> Result<()> {
        let Some(index) = Self::index(x, z) else {
            return Err(NbtError::Region(format!(
                "Invalid chunk coordinates ({x}, {z})"
            )));
        };
        let offset = self.offsets[index];
        let start = (offset as u32 >> 8) as usize;
        let end = start + (offset & 0xFF) as usize;
        if end > self.sector_free.len() {
            return Err(NbtError::Region(format!(
                "Invalid sector range for chunk ({x}, {z})"
            )));
        }
        // Older cubic files may point inside the tables. Remove their entry
        // without zeroing neighboring offsets or timestamps.
        let payload_start = start.max(self.header_sectors());
        if payload_start < end {
            let sector_bytes = self.sector_bytes;
            let empty = vec![0u8; sector_bytes];
            let file = self.file_mut()?;
            file.seek(SeekFrom::Start(payload_start as u64 * sector_bytes as u64))
                .map_err(|e| NbtError::Region(e.to_string()))?;
            for _ in payload_start..end {
                file.write_all(&empty)
                    .map_err(|e| NbtError::Region(e.to_string()))?;
            }
            file.flush()?;
        }
        self.set_timestamp(index, 0)?;
        self.set_offset(index, 0)
    }

    pub fn close(&mut self) {
        self.file = None;
    }

    /// `Substrate.Core.RegionFile.parseCoordinatesFromName()` — the base class
    /// pattern is `r\.(-?\d+)\.(-?\d+)\.mc[ar]$` matched against the full path.
    pub fn parse_coordinates_from_name(&self) -> RegionKey {
        let text = self.path.to_string_lossy();
        if self.cubic {
            parse_cubic_name(&text)
        } else {
            parse_region_name(&text)
        }
    }
}

impl Drop for RegionFile {
    fn drop(&mut self) {
        self.file = None;
    }
}

fn read_full(file: &mut File, buffer: &mut [u8]) -> Result<Option<()>> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file
            .read(&mut buffer[filled..])
            .map_err(|e| NbtError::Region(e.to_string()))?
        {
            0 => return Ok(None),
            n => filled += n,
        }
    }
    Ok(Some(()))
}

/// Substrate reads header tables into zero-filled buffers; short reads leave
/// zeros in place instead of failing.
fn read_full_or_zero(file: &mut File, buffer: &mut [u8]) -> Result<()> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file
            .read(&mut buffer[filled..])
            .map_err(|e| NbtError::Region(e.to_string()))?
        {
            0 => break,
            n => filled += n,
        }
    }
    Ok(())
}

fn now_timestamp() -> i32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    secs as i32
}

/// Parses `...r.X.Z.mca|mcr` from the end of a path.
///
/// Equivalent to Substrate's unanchored regex on the full file name.
pub fn parse_region_name(path: &str) -> RegionKey {
    let Some(stem) = strip_region_extension(path) else {
        return RegionKey::INVALID;
    };
    let Some((rest, z)) = split_trailing_int(stem) else {
        return RegionKey::INVALID;
    };
    let Some(rest) = rest.strip_suffix('.') else {
        return RegionKey::INVALID;
    };
    let Some((rest, x)) = split_trailing_int(rest) else {
        return RegionKey::INVALID;
    };
    let Some(rest) = rest.strip_suffix('.') else {
        return RegionKey::INVALID;
    };
    if !rest.ends_with('r') {
        return RegionKey::INVALID;
    }
    RegionKey::new(x, z)
}

/// Parses `...r2.X.Y.Z.mca|mcr`; returns X (group 1) and Z (group 3), exactly
/// like `CubicRegionFile.parseCoordinatesFromName`.
pub fn parse_cubic_name(path: &str) -> RegionKey {
    let Some(stem) = strip_region_extension(path) else {
        return RegionKey::INVALID;
    };
    let Some((rest, z)) = split_trailing_int(stem) else {
        return RegionKey::INVALID;
    };
    let Some(rest) = rest.strip_suffix('.') else {
        return RegionKey::INVALID;
    };
    let Some((rest, _y)) = split_trailing_int(rest) else {
        return RegionKey::INVALID;
    };
    let Some(rest) = rest.strip_suffix('.') else {
        return RegionKey::INVALID;
    };
    let Some((rest, x)) = split_trailing_int(rest) else {
        return RegionKey::INVALID;
    };
    let Some(rest) = rest.strip_suffix('.') else {
        return RegionKey::INVALID;
    };
    if !rest.ends_with("r2") {
        return RegionKey::INVALID;
    }
    RegionKey::new(x, z)
}

fn strip_region_extension(path: &str) -> Option<&str> {
    path.strip_suffix(".mca")
        .or_else(|| path.strip_suffix(".mcr"))
}

/// Splits an optional `-` sign followed by digits from the end.
fn split_trailing_int(text: &str) -> Option<(&str, i32)> {
    let bytes = text.as_bytes();
    let mut start = bytes.len();
    while start > 0 && bytes[start - 1].is_ascii_digit() {
        start -= 1;
    }
    if start == bytes.len() {
        return None;
    }
    let digits_start = start;
    let mut number_start = start;
    if number_start > 0 && bytes[number_start - 1] == b'-' {
        number_start -= 1;
    }
    let value: i32 = text[number_start..].parse().ok()?;
    let _ = digits_start;
    Some((&text[..number_start], value))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let mut path = std::env::temp_dir();
            path.push(format!(
                "nbt-format-test-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn file(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn region_name_parsing() {
        assert_eq!(
            parse_region_name(r"E:\world\region\r.-1.2.mca"),
            RegionKey::new(-1, 2)
        );
        assert_eq!(parse_region_name("r.0.0.mcr"), RegionKey::new(0, 0));
        assert_eq!(parse_region_name("r.0.0.mca"), RegionKey::new(0, 0));
        assert_eq!(parse_region_name("xr.3.4.mca"), RegionKey::new(3, 4));
        assert_eq!(parse_region_name("r.0.0.nbt"), RegionKey::INVALID);
        assert_eq!(parse_region_name("r.a.0.mca"), RegionKey::INVALID);
        assert_eq!(parse_cubic_name("r2.1.2.3.mca"), RegionKey::new(1, 3));
        assert_eq!(parse_cubic_name("r2.-1.-2.-3.mcr"), RegionKey::new(-1, -3));
        assert_eq!(parse_cubic_name("r.1.2.mca"), RegionKey::INVALID);
    }

    #[test]
    fn creates_header_and_round_trips_chunk() {
        let dir = TempDir::new("region-roundtrip");
        let path = dir.file("r.0.0.mca");
        {
            let mut region = RegionFile::open(&path).unwrap();
            assert_eq!(region.sector_bytes(), 4096);
            assert_eq!(region.sector_count(), 2);
            assert_eq!(region.get_chunk_data(3, 4).unwrap(), None);
            assert_eq!(region.has_chunk(3, 4), Some(false));
            region.write_chunk(3, 4, b"hello chunk").unwrap();
            assert_eq!(region.has_chunk(3, 4), Some(true));
            let data = region.get_chunk_data(3, 4).unwrap().unwrap();
            assert_eq!(data, b"hello chunk");
        }
        {
            let region = RegionFile::open(&path).unwrap();
            assert_eq!(region.has_chunk(3, 4), Some(true));
        }
        {
            let mut region = RegionFile::open(&path).unwrap();
            let data = region.get_chunk_data(3, 4).unwrap().unwrap();
            assert_eq!(data, b"hello chunk");
            region.delete_chunk(3, 4).unwrap();
            assert_eq!(region.has_chunk(3, 4), Some(false));
        }
        let region = RegionFile::open(&path).unwrap();
        assert_eq!(region.has_chunk(3, 4), Some(false));
    }

    #[test]
    fn chunk_header_uses_version_2_and_be_length() {
        let dir = TempDir::new("region-header");
        let path = dir.file("r.0.0.mca");
        let mut region = RegionFile::open(&path).unwrap();
        region.write_chunk(0, 0, b"abc").unwrap();
        drop(region);

        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 3 * 4096);
        // offset table entry 0: sector 2, one sector allocated.
        assert_eq!(&bytes[0..4], &[0, 0, 2, 1]);
        // chunk header at sector 2.
        let sector = 2 * 4096;
        let length = i32::from_be_bytes(bytes[sector..sector + 4].try_into().unwrap());
        assert!(length > 0);
        assert_eq!(bytes[sector + 4], 2);
    }

    #[test]
    fn cubic_layout_uses_256_byte_sectors() {
        let dir = TempDir::new("region-cubic");
        let path = dir.file("r2.0.0.0.mca");
        let mut region = RegionFile::open_cubic(&path).unwrap();
        assert_eq!(region.sector_bytes(), 256);
        assert_eq!(region.sector_count(), 32);
        region.write_chunk(1, 2, b"cubic").unwrap();
        assert_eq!(region.get_chunk_data(1, 2).unwrap().unwrap(), b"cubic");
        drop(region);
        let bytes = std::fs::read(&path).unwrap();
        // Offsets table entry index 1+2*32 = 65, at byte 260.
        let index = 1 + 2 * 32;
        let offset = i32::from_be_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap());
        assert_ne!(offset, 0);
        // Timestamps start at 4096 and must not clobber offsets.
        let ts = i32::from_be_bytes(
            bytes[4096 + index * 4..4096 + index * 4 + 4]
                .try_into()
                .unwrap(),
        );
        assert!(ts > 0);
    }

    #[test]
    fn invalid_region_is_rejected() {
        let dir = TempDir::new("region-invalid");
        let path = dir.file("r2.0.0.0.mca");
        // Exactly one cubic sector: the reader needs two header sectors.
        std::fs::File::create(&path)
            .unwrap()
            .write_all(&[0u8; 256])
            .unwrap();
        assert!(RegionFile::open_cubic(&path).is_err());
    }
}
