use crate::SpecId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingSpec {
    pub id: SpecId,
    pub provider: String,
    pub model: String,
    pub dims: usize,
    pub preprocessing_version: u32,
    pub norm_policy: String,
}

impl EmbeddingSpec {
    pub fn openai_default(model: impl Into<String>, dims: usize) -> Self {
        Self {
            id: SpecId::new(),
            provider: "openai".to_string(),
            model: model.into(),
            dims,
            preprocessing_version: 1,
            norm_policy: "l2_unit".to_string(),
        }
    }

    pub fn matches_space(&self, other: &Self) -> bool {
        self.provider == other.provider
            && self.model == other.model
            && self.dims == other.dims
            && self.preprocessing_version == other.preprocessing_version
            && self.norm_policy == other.norm_policy
    }
}
