//! What agents can do through the tools mia gives them.

use mia_bridge::{Call, ToolResult};
use mia_domain::SessionId;

use crate::core::Core;

impl Core {
    pub fn call(&mut self, _: SessionId, _: Call) -> ToolResult {
        ToolResult::error("mia cannot do this yet")
    }
}
