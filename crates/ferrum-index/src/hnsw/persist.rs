use super::graph::{HnswIndex, HnswNode, HnswParams};
use ferrum_types::{ChunkId, EmbeddingSpec, FerrumError};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

const MAGIC: &[u8; 8] = b"FRMHNSW1";

impl HnswIndex {
    /// Atomically writes a checksummed binary snapshot of the HNSW graph.
    pub fn save_snapshot(&self, path: &Path) -> Result<(), FerrumError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut payload = Vec::new();
        payload.extend_from_slice(MAGIC);
        payload.extend_from_slice(&self.corpus_revision.to_le_bytes());
        write_str(&mut payload, &self.spec.provider);
        write_str(&mut payload, &self.spec.model);
        payload.extend_from_slice(&(self.spec.dims as u32).to_le_bytes());
        payload.extend_from_slice(&self.spec.preprocessing_version.to_le_bytes());
        payload.extend_from_slice(&(self.params.m as u32).to_le_bytes());
        payload.extend_from_slice(&(self.params.m0 as u32).to_le_bytes());
        payload.extend_from_slice(&(self.params.ef_construction as u32).to_le_bytes());
        payload.extend_from_slice(&(self.params.ef_search as u32).to_le_bytes());
        payload.extend_from_slice(&self.params.seed.to_le_bytes());
        payload.extend_from_slice(&(self.max_level as u32).to_le_bytes());

        let ep = self.entry_point.map(|v| v as u64).unwrap_or(u64::MAX);
        payload.extend_from_slice(&ep.to_le_bytes());
        payload.extend_from_slice(&(self.nodes.len() as u64).to_le_bytes());

        for node in &self.nodes {
            write_str(&mut payload, node.chunk_id.as_str());
            payload.push(u8::from(node.deleted));
            payload.extend_from_slice(&(node.max_level as u32).to_le_bytes());
            payload.extend_from_slice(&(node.neighbors.len() as u32).to_le_bytes());
            for layer in &node.neighbors {
                payload.extend_from_slice(&(layer.len() as u32).to_le_bytes());
                for &nb in layer {
                    payload.extend_from_slice(&(nb as u32).to_le_bytes());
                }
            }
        }

        let digest = Sha256::digest(&payload);
        payload.extend_from_slice(&digest);

        let tmp = path.with_extension("hnsw.tmp");
        fs::write(&tmp, &payload)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn load_snapshot(
        path: &Path,
        expected_spec: &EmbeddingSpec,
        expected_revision: u64,
    ) -> Result<Self, FerrumError> {
        let bytes = fs::read(path)?;
        if bytes.len() < 8 + 32 {
            return Err(FerrumError::IndexCorrupt("HNSW snapshot too short".into()));
        }
        let (body, checksum) = bytes.split_at(bytes.len() - 32);
        let actual_digest = Sha256::digest(body);
        if actual_digest.as_slice() != checksum {
            return Err(FerrumError::IndexCorrupt(
                "HNSW snapshot checksum mismatch".into(),
            ));
        }

        let mut cur = Cursor::new(body);
        let magic = cur.read_bytes(8)?;
        if magic != MAGIC {
            return Err(FerrumError::IndexCorrupt("invalid HNSW magic".into()));
        }
        let corpus_revision = cur.read_u64()?;
        if corpus_revision != expected_revision {
            return Err(FerrumError::IndexStale(format!(
                "snapshot revision {corpus_revision} != expected {expected_revision}"
            )));
        }
        let provider = cur.read_str()?;
        let model = cur.read_str()?;
        let dims = cur.read_u32()? as usize;
        let preprocessing_version = cur.read_u32()?;
        if provider != expected_spec.provider
            || model != expected_spec.model
            || dims != expected_spec.dims
            || preprocessing_version != expected_spec.preprocessing_version
        {
            return Err(FerrumError::EmbeddingSpecMismatch(
                "HNSW snapshot embedding spec mismatch".into(),
            ));
        }

        let params = HnswParams {
            m: cur.read_u32()? as usize,
            m0: cur.read_u32()? as usize,
            ef_construction: cur.read_u32()? as usize,
            ef_search: cur.read_u32()? as usize,
            seed: cur.read_u64()?,
        };
        if params.m < 2 || params.m0 < params.m {
            return Err(FerrumError::IndexCorrupt("invalid HNSW degree bounds".into()));
        }
        let max_level = cur.read_u32()? as usize;
        let ep_raw = cur.read_u64()?;
        let node_count = cur.read_u64()? as usize;
        if node_count > 5_000_000 {
            return Err(FerrumError::IndexCorrupt("unbounded HNSW node count".into()));
        }

        let entry_point = if ep_raw == u64::MAX {
            None
        } else {
            let ep = ep_raw as usize;
            if ep >= node_count {
                return Err(FerrumError::IndexCorrupt("entry point out of range".into()));
            }
            Some(ep)
        };

        let mut nodes = Vec::with_capacity(node_count);
        for _ in 0..node_count {
            let cid = ChunkId::from_string(cur.read_str()?);
            let deleted = cur.read_u8()? != 0;
            let node_max_level = cur.read_u32()? as usize;
            let layer_count = cur.read_u32()? as usize;
            if layer_count > 32 || node_max_level > 32 {
                return Err(FerrumError::IndexCorrupt("HNSW level bound exceeded".into()));
            }
            let mut neighbors = Vec::with_capacity(layer_count);
            for lc in 0..layer_count {
                let deg = cur.read_u32()? as usize;
                let max_allowed = if lc == 0 { params.m0 } else { params.m } * 2 + 4;
                if deg > max_allowed {
                    return Err(FerrumError::IndexCorrupt("HNSW degree bound exceeded".into()));
                }
                let mut list = Vec::with_capacity(deg);
                for _ in 0..deg {
                    let nb = cur.read_u32()? as usize;
                    if nb >= node_count {
                        return Err(FerrumError::IndexCorrupt("neighbor ID out of range".into()));
                    }
                    list.push(nb);
                }
                neighbors.push(list);
            }
            nodes.push(HnswNode {
                chunk_id: cid,
                max_level: node_max_level,
                neighbors,
                deleted,
            });
        }

        Ok(Self {
            spec: expected_spec.clone(),
            params,
            corpus_revision,
            nodes,
            entry_point,
            max_level,
            rng_state: params.seed.max(1),
        })
    }
}

fn write_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], FerrumError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| FerrumError::IndexCorrupt("snapshot overflow".into()))?;
        if end > self.data.len() {
            return Err(FerrumError::IndexCorrupt("unexpected EOF in snapshot".into()));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    fn read_u8(&mut self) -> Result<u8, FerrumError> {
        Ok(self.read_bytes(1)?[0])
    }
    fn read_u32(&mut self) -> Result<u32, FerrumError> {
        let b: [u8; 4] = self.read_bytes(4)?.try_into().unwrap();
        Ok(u32::from_le_bytes(b))
    }
    fn read_u64(&mut self) -> Result<u64, FerrumError> {
        let b: [u8; 8] = self.read_bytes(8)?.try_into().unwrap();
        Ok(u64::from_le_bytes(b))
    }
    fn read_str(&mut self) -> Result<String, FerrumError> {
        let len = self.read_u32()? as usize;
        if len > 4096 {
            return Err(FerrumError::IndexCorrupt("string too long in snapshot".into()));
        }
        let b = self.read_bytes(len)?;
        std::str::from_utf8(b)
            .map(|s| s.to_string())
            .map_err(|_| FerrumError::IndexCorrupt("invalid UTF-8 in snapshot".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dense::DenseFlatIndex;

    #[test]
    fn snapshot_roundtrip_and_corruption_rejection() {
        let spec = EmbeddingSpec::openai_default("test", 4);
        let mut flat = DenseFlatIndex::new(spec.clone());
        flat.push(ChunkId::from_string("a"), &[1.0, 0.0, 0.0, 0.0]).unwrap();
        flat.push(ChunkId::from_string("b"), &[0.0, 1.0, 0.0, 0.0]).unwrap();

        let hnsw = HnswIndex::build_from_flat(&flat, HnswParams::default(), 7).unwrap();
        let dir = std::env::temp_dir().join("ferrum_hnsw_test");
        let path = dir.join("test.hnsw");
        hnsw.save_snapshot(&path).unwrap();

        let loaded = HnswIndex::load_snapshot(&path, &spec, 7).unwrap();
        assert_eq!(loaded.len(), 2);

        let mut raw = fs::read(&path).unwrap();
        raw[10] ^= 0xFF;
        fs::write(&path, raw).unwrap();
        assert!(matches!(
            HnswIndex::load_snapshot(&path, &spec, 7),
            Err(FerrumError::IndexCorrupt(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}
