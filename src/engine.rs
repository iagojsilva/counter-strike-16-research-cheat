use std::sync::OnceLock;
use libc::{c_char, c_int, c_void};

use crate::{goldsrc_entity_types::*};



pub struct EngineApi {
}

impl EngineApi {
    pub fn new() -> Self {
        EngineApi {}
    }
    pub fn init(&self) {
        
    }
}
