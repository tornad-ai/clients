//! Proof that a node holds a file: one 16 KiB block of it with the BLAKE3 tree nodes that
//! link the block to the file hash. Checking it needs only the hash and the size, so an
//! indexer can verify seeders without storing any weights.
use crate::{Error, Node, network};
use bao_tree::{BaoTree, ChunkNum, ChunkRanges, io::sync::DecodeResponseIter};
use iroh_blobs::{Hash, store::IROH_BLOCK_SIZE};
use tornad_core::ContentId;

/// Bytes in one proof block, the iroh block size.
pub const PROOF_BLOCK: u64 = 16 * 1024;
/// 1 KiB chunks per proof block.
const CHUNKS: u64 = PROOF_BLOCK / 1024;

/// Number of blocks a proof can ask for in a file of `size` bytes.
pub fn proof_blocks(size: u64) -> u64 {
    size.div_ceil(PROOF_BLOCK).max(1)
}

fn ranges(block: u64) -> ChunkRanges {
    ChunkRanges::from(ChunkNum(block * CHUNKS)..ChunkNum((block + 1) * CHUNKS))
}

impl Node {
    /// Encode block `block` of a complete blob with its proof.
    pub async fn prove(&self, id: ContentId, block: u64) -> Result<Vec<u8>, Error> {
        if self
            .sharing
            .as_ref()
            .is_some_and(|policy| !policy.permits(id))
        {
            return Err(Error::Invalid(
                "proof requested for an unshared file".into(),
            ));
        }
        self.store
            .blobs()
            .export_bao(Hash::from_bytes(id.bytes()), ranges(block))
            .bao_to_vec()
            .await
            .map_err(network)
    }
}

/// Whether `encoded` proves that block `block` belongs to the file `root` of `size` bytes.
pub fn verify_proof(root: ContentId, size: u64, block: u64, encoded: &[u8]) -> bool {
    if block >= proof_blocks(size) || encoded.len() < 8 {
        return false;
    }
    let (declared, rest) = encoded.split_at(8);
    if u64::from_le_bytes(declared.try_into().unwrap_or_default()) != size {
        return false;
    }
    let ranges = ranges(block);
    let tree = BaoTree::new(size, IROH_BLOCK_SIZE);
    let mut reader = rest;
    let mut leaves = 0;
    for item in DecodeResponseIter::new(
        Hash::from_bytes(root.bytes()).into(),
        tree,
        &mut reader,
        &ranges,
    ) {
        match item {
            Ok(bao_tree::io::BaoContentItem::Leaf(_)) => leaves += 1,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    leaves > 0 && reader.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn stored(bytes: &[u8]) -> (tempfile::TempDir, Node, ContentId) {
        let home = tempfile::tempdir().unwrap();
        let node = Node::open(home.path(), true).await.unwrap();
        let id = node.import_bytes(bytes).await.unwrap();
        (home, node, id)
    }

    #[tokio::test]
    async fn a_proved_block_verifies_and_anything_else_fails() {
        let bytes: Vec<u8> = (0..100_000u32).map(|n| (n % 251) as u8).collect();
        let size = bytes.len() as u64;
        let (_home, node, id) = stored(&bytes).await;
        assert_eq!(proof_blocks(size), 7);
        for block in [0, 3, 6] {
            let proof = node.prove(id, block).await.unwrap();
            assert!(verify_proof(id, size, block, &proof), "block {block}");
        }
        let proof = node.prove(id, 2).await.unwrap();
        assert!(!verify_proof(id, size, 3, &proof), "another block");
        assert!(!verify_proof(id, size + 1, 2, &proof), "another size");
        assert!(
            !verify_proof(ContentId::of(b"other"), size, 2, &proof),
            "another file"
        );
        assert!(!verify_proof(id, size, 7, &proof), "past the end");
        let mut flipped = proof.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        assert!(!verify_proof(id, size, 2, &flipped), "a changed byte");
        let mut longer = proof;
        longer.push(0);
        assert!(!verify_proof(id, size, 2, &longer), "trailing bytes");
        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn a_file_smaller_than_a_block_proves_its_only_block() {
        let (_home, node, id) = stored(b"a small readme").await;
        let proof = node.prove(id, 0).await.unwrap();
        assert!(verify_proof(id, 14, 0, &proof));
        node.shutdown().await.unwrap();
    }
}
