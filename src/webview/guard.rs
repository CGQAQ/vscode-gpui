//! What no page may do on macOS. The system asks once for the whole app about
//! the camera and the microphone, and wry would then let every page use them.
use anyhow::{Context as _, Result};
use block2::DynBlock;
use objc2::{
    runtime::{AnyObject, Imp, Sel},
    sel,
};
use objc2_web_kit::{WKPermissionDecision, WKWebView};

type Object = *const AnyObject;
type Answer = DynBlock<dyn Fn(WKPermissionDecision)>;
type Ask = extern "C-unwind" fn(Object, Sel, Object, Object, Object, isize, &Answer);

extern "C-unwind" fn deny(
    _: Object,
    _: Sel,
    _view: Object,
    _origin: Object,
    _frame: Object,
    _kind: isize,
    answer: &Answer,
) {
    answer.call((WKPermissionDecision::Deny,));
}

/// This comes before a view loads its first page.
pub fn guard(view: &WKWebView) -> Result<()> {
    // SAFETY: The view is live on the UI thread. The copy of its configuration
    // has the same preferences.
    let delegate = unsafe {
        let preferences = view.configuration().preferences();
        // A window needs a click, as in other browsers.
        preferences.setJavaScriptCanOpenWindowsAutomatically(false);
        view.UIDelegate()
    };
    let delegate = delegate.context("The page has no delegate")?;
    let delegate: &AnyObject = (*delegate).as_ref();
    // Browser tabs ask the user, and their class answers for no other page.
    match super::browser::asks(delegate) {
        true => Ok(()),
        false => keep_devices(delegate),
    }
}

/// Answer in place of wry, in every page of the app from now on.
fn keep_devices(delegate: &AnyObject) -> Result<()> {
    let asks =
        sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:);
    let method = delegate.class().instance_method(asks);
    let method = method.context("The camera can't be kept from pages")?;
    // SAFETY: `deny` takes what WebKit passes to this method, and returns
    // nothing as well.
    unsafe { method.set_implementation(std::mem::transmute::<Ask, Imp>(deny)) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{ClassType, define_class, msg_send, rc::Retained, runtime::NSObject};
    use std::{cell::Cell, ptr, rc::Rc};

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "CodeGpuiGrantsAll"]
        struct GrantsAll;

        impl GrantsAll {
            #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
            fn ask(&self, _: Object, _: Object, _: Object, _: isize, answer: &Answer) {
                answer.call((WKPermissionDecision::Grant,));
            }
        }
    );

    fn asked(delegate: &GrantsAll, kind: isize) -> WKPermissionDecision {
        let told = Rc::new(Cell::new(WKPermissionDecision::Prompt));
        let hears = told.clone();
        let answer = block2::RcBlock::new(move |decision| hears.set(decision));
        let (answer, none): (&Answer, Object) = (&answer, ptr::null());
        // SAFETY: The method above has these arguments, and ignores all but
        // the last one, as `deny` does.
        unsafe {
            let _: () = msg_send![
                delegate,
                webView: none,
                requestMediaCapturePermissionForOrigin: none,
                initiatedByFrame: none,
                type: kind,
                decisionHandler: answer
            ];
        }
        told.get()
    }

    #[test]
    fn a_delegate_that_grants_everything_grants_nothing_after_this() {
        // SAFETY: `new` of NSObject takes nothing and returns a new object.
        let delegate: Retained<GrantsAll> = unsafe { msg_send![GrantsAll::class(), new] };
        assert_eq!(asked(&delegate, 0), WKPermissionDecision::Grant);
        keep_devices((*delegate).as_ref()).unwrap();
        // Camera, microphone, and both.
        for kind in 0..3 {
            assert_eq!(asked(&delegate, kind), WKPermissionDecision::Deny);
        }
        // Without that method there is nothing to replace, and no page opens.
        let other: Retained<NSObject> = unsafe { msg_send![NSObject::class(), new] };
        assert!(keep_devices((*other).as_ref()).is_err());
    }
}
