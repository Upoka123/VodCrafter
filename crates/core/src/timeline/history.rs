use super::model::Timeline;
use crate::error::Result;

pub fn pack(t: &Timeline) -> Result<Vec<u8>> {
    Ok(zstd::encode_all(&serde_json::to_vec(t)?[..], 3)?)
}
pub fn unpack(b: &[u8]) -> Result<Timeline> {
    Ok(serde_json::from_slice(&zstd::decode_all(b)?)?)
}
