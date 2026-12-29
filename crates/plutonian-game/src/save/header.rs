//! The fixed-size, uncompressed file header that listing and full reads share.
use super::*;
use std::ops::Range;

// Byte offsets after the eight `HEADER` bytes. Integers are little-endian.
const CODEC: usize = 8;
const NAME_LEN: usize = 9;
const DAY: Range<usize> = 10..14;
const STORED_LEN: Range<usize> = 14..18;
const DECODED_LEN: Range<usize> = 18..22;
const NAME: Range<usize> = 22..118;
const RESERVED: Range<usize> = 118..FILE_HEADER_LEN;

/// The only codec of this format version: uncompressed bitcode.
const RAW_CODEC: u8 = 0;

/// The preview and payload length read from the start of a save.
/// Valid metadata is a preview, never proof that the payload loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FileHeader {
    pub(super) name: String,
    /// Zero-based morning stored in the checkpoint.
    pub(super) day: u32,
    pub(super) payload_len: usize,
}

impl FileHeader {
    pub(super) fn encode(&self) -> io::Result<[u8; FILE_HEADER_LEN]> {
        if self.payload_len > MAX_SAVE_BYTES - FILE_HEADER_LEN {
            return Err(invalid_save("Save file is too large"));
        }
        if self.name.len() > NAME.len() {
            return Err(invalid_save("The player name is too long to save"));
        }
        let name_len = u8::try_from(self.name.len()).map_err(invalid_save)?;
        let payload_len = u32::try_from(self.payload_len)
            .map_err(invalid_save)?
            .to_le_bytes();
        let mut bytes = [0; FILE_HEADER_LEN];
        bytes[..HEADER.len()].copy_from_slice(HEADER);
        bytes[CODEC] = RAW_CODEC;
        bytes[NAME_LEN] = name_len;
        bytes[DAY].copy_from_slice(&self.day.to_le_bytes());
        bytes[STORED_LEN].copy_from_slice(&payload_len);
        bytes[DECODED_LEN].copy_from_slice(&payload_len);
        bytes[NAME][..self.name.len()].copy_from_slice(self.name.as_bytes());
        Ok(bytes)
    }

    /// Read exactly the header from the start of a save of `file_len` bytes,
    /// never requesting any payload byte from `reader`.
    pub(super) fn read(reader: &mut impl Read, file_len: u64) -> io::Result<Self> {
        let mut bytes = [0; FILE_HEADER_LEN];
        reader
            .read_exact(&mut bytes)
            .map_err(|error| match error.kind() {
                io::ErrorKind::UnexpectedEof => invalid_save("Save file is truncated"),
                _ => error,
            })?;
        Self::parse(&bytes, file_len)
    }

    fn parse(bytes: &[u8; FILE_HEADER_LEN], file_len: u64) -> io::Result<Self> {
        let number = |range: Range<usize>| {
            u32::from_le_bytes(bytes[range].try_into().expect("integer fields are 4 bytes"))
        };
        if !bytes.starts_with(HEADER) {
            return Err(invalid_save("Invalid or unsupported save header"));
        }
        if bytes[CODEC] != RAW_CODEC {
            return Err(invalid_save("Unsupported save codec"));
        }

        let name_field = &bytes[NAME];
        let (name, padding) = name_field
            .split_at_checked(usize::from(bytes[NAME_LEN]))
            .ok_or_else(|| invalid_save("Invalid player name length"))?;
        let name = std::str::from_utf8(name).map_err(invalid_save)?;
        if !crate::player::PlayerName::valid(name) {
            return Err(invalid_save("Invalid player name"));
        }
        if padding
            .iter()
            .chain(&bytes[RESERVED])
            .any(|&byte| byte != 0)
        {
            return Err(invalid_save("Unused save header bytes are not zero"));
        }

        let stored_len = number(STORED_LEN);
        if stored_len == 0 || stored_len != number(DECODED_LEN) {
            return Err(invalid_save("Invalid save payload length"));
        }
        let payload_len = usize::try_from(stored_len).map_err(invalid_save)?;
        if payload_len > MAX_SAVE_BYTES - FILE_HEADER_LEN {
            return Err(invalid_save("Save file is too large"));
        }
        let expected_len = payload_len
            .checked_add(FILE_HEADER_LEN)
            .and_then(|len| u64::try_from(len).ok());
        if expected_len != Some(file_len) {
            return Err(invalid_save("Save file length does not match its header"));
        }

        Ok(Self {
            name: name.to_owned(),
            day: number(DAY),
            payload_len,
        })
    }
}
