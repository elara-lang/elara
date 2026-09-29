pub mod ast;
pub mod compiler;
pub mod gc;
pub mod lexer;
pub mod parser;
pub mod status;
pub mod stdlib;
pub mod types;
pub mod value;
pub mod vm;

pub const VERSION: &str = "1.0.0";

#[unsafe(no_mangle)]
pub extern "C" fn elara_abi_version() -> u32 {
    1
}
