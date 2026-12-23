//! Writing a chunk whole: one that is new, and one whose record no longer gives it.

use crate::pack::{ENC_RAW, ENC_ZSTD, RecordHeader};
use crate::{ChunkId, ChunkStore, StoreError};

impl ChunkStore {
    /// [`ChunkStore::put`] that takes nobody's word for a chunk that is stored: one
    /// that does not read as `data` is written again, and is read from there on.
    pub fn restore(&mut self, data: &[u8]) -> Result<ChunkId, StoreError> {
        let id = ChunkId::of(data);
        if !self.stored(id)? || self.verify_chunk(id).is_err() {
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
