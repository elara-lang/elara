#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElaraStatus {
    Ok = 0,
    Yield,
    ErrSyntax,
    ErrRuntime,
    ErrOom,
    ErrGas,
    ErrVerify,
    ErrModule,
    ErrType,
}
