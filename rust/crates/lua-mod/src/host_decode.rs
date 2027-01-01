//! Validation and decoding helpers for Lua mod action fields.

use crate::ModScriptError;

pub(super) fn require_range(
    val: f64,
    lo: f64,
    hi: f64,
    label: &str,
) -> Result<f64, ModScriptError> {
    if !(lo..=hi).contains(&val) {
        return Err(ModScriptError::InvalidAction(format!(
            "{label} ({val}) must be within [{lo}, {hi}]"
        )));
    }
    Ok(val)
}

pub(super) fn is_memory_error(error: &mlua::Error) -> bool {
    match error {
        mlua::Error::MemoryError(_) => true,
        mlua::Error::CallbackError {
            cause,
            traceback: _,
        }
        | mlua::Error::WithContext { cause, context: _ }
        | mlua::Error::BadArgument {
            cause,
            to: _,
            pos: _,
            name: _,
        } => is_memory_error(cause),
        _ => false,
    }
}

pub(super) fn map_mlua_error(error: mlua::Error) -> ModScriptError {
    if is_memory_error(&error) {
        return ModScriptError::MemoryLimitExceeded;
    }
    match error {
        mlua::Error::SyntaxError {
            message,
            incomplete_input: _,
        } => ModScriptError::Syntax(message),
        other => ModScriptError::Runtime(other.to_string()),
    }
}
