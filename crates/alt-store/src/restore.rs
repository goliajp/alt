//! Writing a chunk whole: one that is new, and one whose record no longer gives it.

use crate::pack::{ENC_RAW, ENC_ZSTD, RecordHeader};
use crate::{ChunkId, ChunkStore, StoreError};

impl StoreError {
    /// Whether this says that what is stored is not what was stored: not where the
    /// system failed to read it, which may read the next time.
    pub fn is_damage(&self) -> bool {
        match self {
            Self::Format(_) | Self::NotFound(_) | Self::Corrupt { .. } => true,
            // a record that says it is longer than its file
            Self::Io(error) => error.kind() == std::io::ErrorKind::UnexpectedEof,
            Self::IndexWrite(_) | Self::BlobNotFound(_) | Self::TooLarge(_) => false,
        }
    }
}

impl ChunkStore {
    /// [`ChunkStore::put`] that takes nobody's word for a chunk that is stored: one
    /// that does not read as `data` is written again, and is read from there on.
    pub fn restore(&mut self, data: &[u8]) -> Result<ChunkId, StoreError> {
        let id = ChunkId::of(data);
        let whole = self.stored(id)?
            && match self.verify_chunk(id) {
                Ok(()) => true,
                Err(error) if error.is_damage() => false,
                Err(error) => return Err(error),
            };
        if !whole {
            self.append_whole(id, data)?;
        }
        Ok(id)
    }

    /// Appends `data`, whose id is `id`, as a record that needs no other.
    pub(crate) fn append_whole(&mut self, id: ChunkId, data: &[u8]) -> Result<(), StoreError> {
        let orig_len = u32::try_from(data.len()).map_err(|_| StoreError::TooLarge(data.len()))?;

        let compressed = if data.len() < self.opts.raw_threshold {
            None
        } else {
            Some(alt_zstd::encode_all(data, self.opts.zstd_level))
        };
        let (encoding, payload): (u8, &[u8]) = match &compressed {
            Some(z) if z.len() < data.len() => (ENC_ZSTD, z),
            _ => (ENC_RAW, data),
        };

        let header = RecordHeader {
            id,
            encoding,
            orig_len,
            stored_len: payload.len() as u32,
        };
        self.append_record(&header, payload)
    }
}
