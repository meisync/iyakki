//! A result or a base bundle on its way: by digest, in chunks, resumable. This is the bookkeeping only (which chunks are here, is it
//! whole, is it the bundle that was promised); the bytes and the hashing are the caller's. It follows what `fleet_hub/work.rs` already
//! does for hand-back bundles (32 KiB chunks, "have" answers, resume), with the digest of the whole added.

use serde::{Deserialize, Serialize};

use crate::ids::*;

/// The largest chunk (the fleet's frame limit leaves room for this and the envelope).
pub const MAX_CHUNK: u32 = 64 * 1024;

/// "I will send you this": the digest of the whole, its size and the chunk size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub digest: Digest,
    pub size: u64,
    pub chunk: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Put {
    Stored,
    /// The chunk was here already (a repeat): fine.
    Duplicate,
}

/// The receiving side's record of one bundle. Plain data: it is saved, so a transfer goes on after a restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assembly {
    pub offer: Offer,
    pub have: Vec<bool>,
}

impl Assembly {
    pub fn new(offer: Offer, max_size: u64) -> WorkResult<Assembly> {
        check_digest(&offer.digest)?;
        if offer.chunk == 0 {
            return Err(WorkError::new(ErrorCode::BadRequest, "a chunk size of 0"));
        }
        if offer.chunk > MAX_CHUNK {
            return Err(WorkError::new(ErrorCode::TooLarge, format!("chunks of at most {MAX_CHUNK} bytes")));
        }
        if offer.size > max_size {
            return Err(WorkError::new(ErrorCode::TooLarge, format!("the bundle is {} bytes; the limit is {max_size}", offer.size)));
        }
        let n = offer.size.div_ceil(offer.chunk as u64) as usize;
        Ok(Assembly { offer, have: vec![false; n] })
    }

    pub fn chunks(&self) -> u32 {
        self.have.len() as u32
    }

    /// The first chunk that is not here: where the sender goes on. `None`: all here.
    pub fn next_missing(&self) -> Option<u32> {
        self.have.iter().position(|h| !h).map(|i| i as u32)
    }

    /// Note chunk `index` of `len` bytes as stored (the caller wrote the bytes).
    pub fn put(&mut self, index: u32, len: u32) -> WorkResult<Put> {
        let n = self.chunks();
        if index >= n {
            return Err(WorkError::new(ErrorCode::BadRequest, format!("chunk {index} of {n}")));
        }
        let want = if index + 1 == n { self.offer.size - self.offer.chunk as u64 * (n as u64 - 1) } else { self.offer.chunk as u64 };
        if len as u64 != want {
            return Err(WorkError::new(ErrorCode::BadRequest, format!("chunk {index} has {len} bytes, it should have {want}")));
        }
        if self.have[index as usize] {
            return Ok(Put::Duplicate);
        }
        self.have[index as usize] = true;
        Ok(Put::Stored)
    }

    /// Is the bundle whole and is it the one that was promised? `computed` is the digest of the bytes the caller holds.
    pub fn finish(&self, computed: &Digest) -> WorkResult<()> {
        if self.next_missing().is_some() {
            return Err(WorkError::new(ErrorCode::WrongState, "chunks are still missing"));
        }
        if computed != &self.offer.digest {
            return Err(WorkError::new(ErrorCode::Corrupt, "the bytes are not the bundle that was promised (another digest)"));
        }
        Ok(())
    }
}
