pub mod ast;
pub mod compiler;
pub mod ffi;
pub mod gc;
pub mod lexer;
pub mod library;
pub mod parser;
pub mod repl;
pub mod status;
pub mod stdlib;
pub mod types;
pub mod value;
pub mod vm;

pub use ffi::c_api::*;
pub use ffi::state::{
    ELARA_HOOK_CALL, ELARA_HOOK_COUNT, ELARA_HOOK_LINE, ELARA_HOOK_RET, ElaraCallContext,
    ElaraConfig, ElaraDebugEvent, ElaraFinalizer, ElaraFrameInfo, ElaraHookFn, ElaraModuleLoaderFn,
    ElaraNativeFn, ElaraNativeModuleOpenFn, ElaraState, ElaraTraceEntry, ElaraTraceFn,
    ElaraUserdataDesc,
};

pub const VERSION: &str = "1.0.0";
