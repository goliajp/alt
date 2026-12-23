//! Storing a blob: its chunks, then the nodes above them, then its record.

use super::BlobStore;
use crate::node::{NodeEntry, encode_node};
use crate::{BlobId, ChunkId, ChunkStore, StoreError};

impl BlobStore {
    /// Stores a byte stream, deduplicating chunk-wise against everything
    /// already in the store.
    pub fn put(&mut self, data: &[u8]) -> Result<BlobId, StoreError> {
        let id = BlobId::of(data);
        if !self.contains(id)? {
            self.write(id, data, ChunkStore::put)?;
        }
        Ok(id)
    }

    /// [`Self::put`] of a blob whose stored copy is damaged or lacks a part: every
    /// chunk and node that does not read as it is to is written again, and what
    /// reads is left where it is. Says whether anything was written.
    pub fn restore(&mut self, data: &[u8]) -> Result<bool, StoreError> {
        let before = self.appended_lens()?;
        self.write(BlobId::of(data), data, ChunkStore::restore)?;
        Ok(self.appended_lens()? != before)
    }

    fn write(
        &mut self,
        id: BlobId,
        data: &[u8],
        chunk: impl Fn(&mut ChunkStore, &[u8]) -> Result<ChunkId, StoreError>,
    ) -> Result<(), StoreError> {
        let pieces: Vec<&[u8]> = alt_cdc::chunks(data, self.opts.cdc).collect();
        if pieces.len() <= 1 {
            // empty or single-chunk: the chunk is the blob, no manifest
            chunk(&mut self.chunks, data)?;
            return Ok(());
        }

        let mut level: Vec<NodeEntry> = pieces
            .iter()
            .map(|piece| {
                Ok(NodeEntry {
                    id: chunk(&mut self.chunks, piece)?,
                    span: piece.len() as u64,
                })
            })
            .collect::<Result<_, StoreError>>()?;

        let mut depth = 0u8;
        while level.len() > 1 {
            let mut next = Vec::with_capacity(level.len().div_ceil(self.opts.fanout));
            for group in level.chunks(self.opts.fanout) {
                let node = encode_node(depth, group);
                next.push(NodeEntry {
                    id: chunk(&mut self.chunks, &node)?,
                    span: group.iter().map(|e| e.span).sum(),
                });
            }
            depth = depth
                .checked_add(1)
                .ok_or(StoreError::Format("manifest tree too deep"))?;
            level = next;
        }

        let (root, bytes) = (level[0].id, data.len() as u64);
        let held = match self.map()?.get(id) {
            // a record that does not read says nothing of where the blob is
            Err(StoreError::Format(_)) => None,
            held => held?,
        };
        if held != Some((root, bytes)) {
            self.map_mut()?.append(id, root, bytes)?;
        }
        Ok(())
    }
}
