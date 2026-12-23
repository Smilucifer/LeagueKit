pub mod catalog;
pub mod live;
pub mod matches;
pub mod system;

use crate::fsm::AppRuntimeState;
use std::sync::Arc;

pub struct ManagedState(pub Arc<AppRuntimeState>);
