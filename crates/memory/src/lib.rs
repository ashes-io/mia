//! Dedicated independent multi-layer memory storage and offline bilingual hybrid retrieval.
//!
//! Owns `<data>/memory/memory.db` (SQLite WAL + pre-tokenized FTS5 + dense vector blobs +
//! in-memory read cache), decoupled from `mia.db` and bot working folders.

pub mod embed;
pub mod hygiene;
pub mod markdown;
pub mod search;
pub mod store;

pub use embed::{DEFAULT_EMBED_DIM, DEFAULT_MODEL_ID, Embedder, LocalBilingualEmbedder};
pub use hygiene::sanitize_and_validate;
pub use store::{
    AssembledMemory, AutoRecall, BucketReplaceRequest, MaintenanceReport, MemoryStore,
    MemoryStoreError, MemoryTarget, PromoteRequest, StartupMemoryContext,
};
