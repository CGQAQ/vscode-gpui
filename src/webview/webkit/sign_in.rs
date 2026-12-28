//! Sites that ask for a name and a password before they send a page.
use super::{panels::Reply, *};
use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSSecureTextField, NSTextField, NSView,
};
use objc2_foundation::{
    NSPoint, NSRect, NSSize, NSURLAuthenticationChallenge, NSURLAuthenticationMethodHTTPBasic,
    NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodNTLM, NSURLCredential,
    NSURLCredentialPersistence,
};
use objc2_web_kit::WKWebView;

pub type Credential = Reply<Option<Retained<NSURLCredential>>>;

/// Whether this is a question for a name and a password.
pub fn is_wanted(challenge: &NSURLAuthenticationChallenge) -> bool {
    let method = challenge.protectionSpace().authenticationMethod();
    // SAFETY: Constants of the system.
    let methods = unsafe {
        [
            NSURLAuthenticationMethodHTTPBasic,
            NSURLAuthenticationMethodHTTPDigest,
            NSURLAuthenticationMethodNTLM,
        ]
    };
    methods.iter().any(|known| method.isEqualToString(known))
}

fn place(top: f64, tall: f64) -> NSRect {
    NSRect::new(NSPoint::new(0., top), NSSize::new(260., tall))
}

/// The window waits until somebody answers. Without an answer the site sends
/// what it has for others.
pub fn ask(view: &WKWebView, challenge: &NSURLAuthenticationChallenge, answer: Credential) {
    let (Some(window), Some(main)) = (view.window(), MainThreadMarker::new()) else {
        return;
    };
    let space = challenge.protectionSpace();
    let from = match space.isProxy() {
        true => format!("The proxy {}:{}", space.host(), space.port()),
        false => format!("{}:{}", space.host(), space.port()),
    };
    let mut lines = vec![];
    if challenge.previousFailureCount() > 0 {
        lines.push("The name or the password was wrong.");
    }
    if !space.receivesCredentialSecurely() {
        lines
            .push("Others in the network can read the password, as this connection is not secure.");
    }
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(&format!(
        "{from} asks for a name and a password"
    )));
    alert.setInformativeText(&NSString::from_str(&lines.join("\n")));
    alert.addButtonWithTitle(&NSString::from_str("Sign In"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    let name = NSTextField::initWithFrame(NSTextField::alloc(main), place(32., 24.));
    let word = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(main), place(0., 24.));
    name.setPlaceholderString(Some(&NSString::from_str("Name")));
    word.setPlaceholderString(Some(&NSString::from_str("Password")));
    if let Some(before) = challenge
        .proposedCredential()
        .and_then(|before| before.user())
    {
        name.setStringValue(&before);
    }
    let fields = NSView::initWithFrame(NSView::alloc(main), place(0., 56.));
    fields.addSubview(&name);
    fields.addSubview(&word);
    // SAFETY: Both fields stay in the same view.
    unsafe {
        name.setNextKeyView(Some(&word));
    }
    alert.setAccessoryView(Some(&fields));
    alert.window().setInitialFirstResponder(Some(&name));
    let done = RcBlock::new(move |response: NSModalResponse| {
        let signs = response == NSAlertFirstButtonReturn;
        answer.give(signs.then(|| {
            NSURLCredential::credentialWithUser_password_persistence(
                &name.stringValue(),
                &word.stringValue(),
                NSURLCredentialPersistence::ForSession,
            )
        }));
    });
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&done));
}
