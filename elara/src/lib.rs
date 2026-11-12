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

pub use ffi::c_api::*;
pub use ffi::state::{
    ElaraCallContext, ElaraConfig, ElaraFinalizer, ElaraModuleLoaderFn, ElaraNativeFn,
    ElaraNativeModuleOpenFn, ElaraState, ElaraTraceFn, ElaraUserdataDesc,
};

pub const VERSION: &str = "1.0.0";
