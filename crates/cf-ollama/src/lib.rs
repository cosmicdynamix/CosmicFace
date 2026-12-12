//! Ollama-compatible OCI registry endpoints.
//!
//! Ollama's HF integration (`ollama run hf.co/{user}/{repo}:{quant}`) uses an OCI
//! registry. CosmicFace mimics the same structure:
//!
//! - `GET /v2/` → 200 (registry ping)
//! - `GET /v2/{name}/manifests/{tag}` → manifest (model layer = GGUF blob)
//! - `GET /v2/{name}/blobs/{digest}` → blob stream (sha256)
//!
//! Tag = quant name (e.g. `Q4_K_M`), mapped to a GGUF file. Since GGUFs are stored
//! on the NAS keyed by sha256, the same blob is used as with the HF API (single copy).
//!
//! Note: the chat template is read from GGUF metadata (to be detailed in Phase 3).

pub mod registry;

pub use registry::router;