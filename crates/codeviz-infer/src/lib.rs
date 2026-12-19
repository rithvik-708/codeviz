//! codeviz-infer: detect the tech stack from manifests and infra files,
//! producing a `StackProfile` and the facts it cites.

pub mod catalog;
pub mod detectors;
pub mod lines;
pub mod profile;

use codeviz_core::error::StageError;
use codeviz_core::facts::Facts;
use codeviz_core::pipeline::StackInferrer;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::StackProfile;

pub use detectors::{Detector, default_detectors};
pub use profile::build_profile;

/// Runs every detector and merges their signals.
pub struct Inferrer {
    detectors: Vec<Box<dyn Detector>>,
}

impl Default for Inferrer {
    fn default() -> Self {
        Inferrer {
            detectors: default_detectors(),
        }
    }
}

impl Inferrer {
    pub fn with_detectors(detectors: Vec<Box<dyn Detector>>) -> Self {
        Inferrer { detectors }
    }

    pub fn detector_names(&self) -> Vec<&'static str> {
        self.detectors.iter().map(|d| d.name()).collect()
    }
}

impl StackInferrer for Inferrer {
    fn infer(&self, index: &RepoIndex) -> Result<(StackProfile, Facts), StageError> {
        let signals = self
            .detectors
            .iter()
            .flat_map(|d| d.detect(index))
            .collect();
        Ok(build_profile(signals))
    }
}
