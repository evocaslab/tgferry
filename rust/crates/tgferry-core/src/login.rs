//! The login flow of one account: phone, code, optional 2FA password. The owner types every step themselves.

use crate::traits::CallResult;

/// What the account needs next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStep {
    /// Not started: ask for the phone number.
    NeedPhone,
    /// A code was sent to the account's Telegram app or phone.
    NeedCode,
    /// The account has two-step verification: ask for the password.
    NeedPassword,
    /// Logged in.
    Done,
}

/// Login of one account. Implementations keep the session file in the data folder (never in git).
pub trait Login {
    /// Ask Telegram to send the login code to `phone` (international format).
    fn request_code(&mut self, phone: &str) -> CallResult<LoginStep>;
    /// Send the code; the answer says whether a 2FA password is needed.
    fn submit_code(&mut self, code: &str) -> CallResult<LoginStep>;
    /// Send the 2FA password.
    fn submit_password(&mut self, password: &str) -> CallResult<LoginStep>;
    /// Where the login stands.
    fn step(&self) -> LoginStep;
    /// End the session on Telegram's side and delete the local session file.
    fn sign_out(&mut self) -> CallResult<()>;
}
