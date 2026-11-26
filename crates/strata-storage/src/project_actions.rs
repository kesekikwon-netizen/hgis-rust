//! `project_actions` 는 프로젝트 파일·워크플로·레이어 정책의 재수출 창구다.
//!
//! 원래 한 파일(446줄)을 300줄 규칙에 맞춰 주제별로 나눴다.
//! 기존 호출부의 `strata_storage::project_actions::<이름>` 경로는 그대로 동작한다.

pub use crate::layer_policy::*;
pub use crate::project_recent::*;
pub use crate::workflow_guide::*;

#[cfg(test)]
#[path = "project_recent_tests.rs"]
mod project_recent_tests;
