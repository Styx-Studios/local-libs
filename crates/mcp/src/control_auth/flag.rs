//! The `--control-token VALUE` argument.

use super::Token;

/// The flag that carries a token chosen by the user.
pub const TOKEN_FLAG: &str = "--control-token";

/// Take `--control-token VALUE` (or `--control-token=VALUE`) out of `args`, returning the token
/// and the other arguments in order. A missing value, a value that starts with `--` (the next
/// flag), a value that is not a [`Token`], or the flag given twice is an error: never a random
/// token in silence. Arguments after a bare `--` are passed through untouched.
pub fn take_token_flag(args: Vec<String>) -> Result<(Option<Token>, Vec<String>), String> {
    let _ = args;
    unimplemented!("red")
}
