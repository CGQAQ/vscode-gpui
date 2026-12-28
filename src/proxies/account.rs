//! Some proxies want to know the account of the user. The system proves it
//! with a ticket or with the answer to a riddle, never with the password.
#[cfg_attr(windows, path = "account/windows.rs")]
#[cfg_attr(not(windows), path = "account/gss.rs")]
pub mod system;

use base64::prelude::*;
pub use system::Exchange;

/// How the directory of a company calls a proxy.
pub fn service(host: &str, own: &str) -> String {
    match own {
        "" => format!("HTTP/{host}"),
        own => own.to_owned(),
    }
}

pub fn encode(token: &[u8]) -> String {
    BASE64_STANDARD.encode(token)
}

pub fn decode(token: &str) -> Option<Vec<u8>> {
    BASE64_STANDARD.decode(token).ok()
}

/// A proof that needs no answer. Extensions have a new connection for each
/// try, so that a proxy can't ask a riddle.
pub fn ticket(host: &str, own: &str) -> Option<String> {
    let mut exchange = Exchange::new("Negotiate", &service(host, own)).ok()?;
    let token = exchange.step(None).ok()?;
    let riddle = token.windows(7).any(|part| part == b"NTLMSSP");
    (!riddle).then(|| format!("Negotiate {}", encode(&token)))
}
