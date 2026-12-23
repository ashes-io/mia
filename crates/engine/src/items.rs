//! Work that is tracked, and what the user has to decide about it.

use mia_domain::{ItemCommand, Refused};

use crate::core::Core;

impl Core {
    pub fn item_command(&mut self, command: ItemCommand) -> Result<(), Refused> {
        match command {
            ItemCommand::Answer { .. } => Err(Refused::Gone),
        }
    }
}
