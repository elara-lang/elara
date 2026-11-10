pub mod ast;
pub mod compiler;
pub mod ffi;
pub mod gc;
pub mod lexer;
pub mod parser;
pub mod status;
pub mod stdlib;
pub mod types;
pub mod value;
pub mod vm;

pub use ffi::c_api::{
    elara_abi_version, elara_close, elara_default_config, elara_open, elara_open_with_config,
    elara_version,
};

pub const VERSION: &str = "1.0.0";
