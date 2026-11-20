pub mod c_api;
pub mod compile;
pub mod execution;
mod native_so;
pub mod state;

pub use c_api::*;
pub use state::{
    ELARA_HOOK_CALL, ELARA_HOOK_COUNT, ELARA_HOOK_LINE, ELARA_HOOK_RET, ElaraCallContext,
    ElaraConfig, ElaraDebugEvent, ElaraFinalizer, ElaraFrameInfo, ElaraHookFn, ElaraModuleLoaderFn,
    ElaraNativeFn, ElaraNativeModuleOpenFn, ElaraState, ElaraTraceEntry, ElaraTraceFn,
    ElaraUserdataDesc,
};
