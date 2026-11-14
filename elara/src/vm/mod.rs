mod array_methods;
pub mod debug;
pub mod error;
mod execute;
pub mod fiber;
mod ic;
pub mod intrinsics;
mod loops;
pub mod module;
mod ops;
pub mod prelude;
mod runtime;
mod type_ops;
pub mod upvalue;
pub mod verify;

pub use debug::{
    DebugEvent, DebugState, ELARA_HOOK_CALL, ELARA_HOOK_COUNT, ELARA_HOOK_LINE, ELARA_HOOK_RET,
    FnCounter, FrameInfo, HookFn, format_dap_stack_trace,
};
pub use error::{
    CapturedTraceFrame, ELARA_MAX_TRACE_FRAMES, ErrorFrame, ErrorState, RaisedError, TraceEntry,
    is_catchable_status, skips_defer_hooks,
};
pub use fiber::{
    CallFrame, ELARA_INITIAL_FRAME_CAPACITY, ELARA_MAX_CALL_DEPTH, ELARA_MAX_STACK_SLOTS,
    ELARA_MIN_STACK_SLOTS, FRAME_FLAG_C_BOUNDARY, FRAME_FLAG_METHOD, FRAME_FLAG_PCALL,
    FiberContext, FiberError, FiberInvoker, FiberResume, FiberRuntime, FiberStatus, FiberStep,
    FiberStepInvoker, ObjFiber,
};
pub use intrinsics::ErrorIntrinsics;
pub use module::{
    ELARA_CAP_ALL, ELARA_CAP_BIT, ELARA_CAP_CLI_DEFAULT, ELARA_CAP_EMBEDDED_DEFAULT,
    ELARA_CAP_MATH, ELARA_CAP_NATIVE, ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_SANDBOX, ELARA_CAP_STDIO,
    ELARA_CAP_STRING, ELARA_CAP_SYS_ENV, ELARA_CAP_TABLE, MODULE_LOADING_SENTINEL,
    MODULE_LOADING_SENTINEL_VALUE, ModuleCache, ModuleError, RuntimeModuleLoader, table_is_frozen,
};
pub use prelude::{
    PRELUDE_ENTRIES, PRELUDE_NAMES, PreludeBinding, PreludeContext, PreludeEntry, PreludeEntryKind,
    PreludeInvoker, PreludeRegistry, PreludeRuntime,
};
pub use runtime::{NativeCall, ObjClosure, ObjNativeFn, SuspendedExecution, Vm};
pub use upvalue::ObjUpvalue;
pub use verify::{
    LoadError, VerifiedBytecode, VerifyError, load_bytecode, verify_and_decode, verify_module,
};
