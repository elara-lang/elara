pub mod lexer;

pub const VERSION: &str = "1.0.0";

#[unsafe(no_mangle)]
pub extern "C" fn elara_abi_version() -> u32 {
    1
}
