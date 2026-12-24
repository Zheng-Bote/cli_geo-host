/// In-memory fingerprint of one photo; never written to JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    pub sha256: [u8; 32],
    pub dhash: Option<u64>,
    pub width: u32,
    pub height: u32,
}
