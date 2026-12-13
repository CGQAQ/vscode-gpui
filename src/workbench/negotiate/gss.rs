//! macOS GSS.framework. No account enumeration, credential acquisition API,
//! password prompt, mechanism negotiation, delegation, or fallback to NTLM.
use super::Ticket;
use anyhow::{Result, ensure};
use base64::prelude::*;
use std::{ffi::c_void, ptr, slice};
use zeroize::Zeroizing;

type Handle = *mut c_void;
type Oid = *const c_void;

#[repr(C)]
struct Buffer {
    length: usize,
    value: Handle,
}

// OIDs are opaque static objects owned by GSS. Only their addresses are used.
#[link(name = "GSS", kind = "framework")]
unsafe extern "C" {
    static __gss_krb5_mechanism_oid_desc: c_void;
    static __gss_krb5_nt_principal_name_oid_desc: c_void;
    fn gss_import_name(minor: *mut u32, input: *const Buffer, kind: Oid, name: *mut Handle) -> u32;
    fn gss_init_sec_context(
        minor: *mut u32,
        credential: Handle,
        context: *mut Handle,
        target: Handle,
        mechanism: Oid,
        flags: u32,
        lifetime: u32,
        bindings: Handle,
        input: *const Buffer,
        actual: *mut Oid,
        output: *mut Buffer,
        returned_flags: *mut u32,
        remaining: *mut u32,
    ) -> u32;
    fn gss_oid_equal(left: Oid, right: Oid) -> libc::c_int;
    fn gss_release_buffer(minor: *mut u32, buffer: *mut Buffer) -> u32;
    fn gss_delete_sec_context(minor: *mut u32, context: *mut Handle, output: *mut Buffer) -> u32;
    fn gss_release_name(minor: *mut u32, name: *mut Handle) -> u32;
}

struct Exchange {
    name: Handle,
    context: Handle,
    output: Buffer,
}

impl Drop for Exchange {
    fn drop(&mut self) {
        let mut minor = 0;
        // SAFETY: Null-initialized handles are written only by GSS, owned
        // solely by this instance, and released exactly once, even on error.
        unsafe {
            if !self.output.value.is_null() {
                gss_release_buffer(&mut minor, &mut self.output);
            }
            if !self.context.is_null() {
                gss_delete_sec_context(&mut minor, &mut self.context, ptr::null_mut());
            }
            if !self.name.is_null() {
                gss_release_name(&mut minor, &mut self.name);
            }
        }
    }
}

pub(super) fn once(approved: &Ticket) -> Result<Zeroizing<String>> {
    ensure!(!cfg!(any(test, feature = "smoke")) && approved.allowed());
    // A fixed Kerberos principal avoids host-based DNS canonicalization and
    // does not let a proxy challenge or extension choose a different SPN.
    let service = format!("HTTP/{}", approved.route.host);
    let input = Buffer {
        length: service.len(),
        value: service.as_ptr().cast_mut().cast(),
    };
    let mut exchange = Exchange {
        name: ptr::null_mut(),
        context: ptr::null_mut(),
        output: Buffer {
            length: 0,
            value: ptr::null_mut(),
        },
    };
    let mechanism = &raw const __gss_krb5_mechanism_oid_desc;
    let name_type = &raw const __gss_krb5_nt_principal_name_oid_desc;
    let mut minor = 0;
    let mut actual = ptr::null();
    let mut flags = 0;
    // SAFETY: The non-NUL-terminated service bytes outlive import. Framework
    // constants are borrowed. Context and output are initially empty. GSS
    // owns the returned buffer until Exchange drops after encoding.
    unsafe {
        ensure!(gss_import_name(&mut minor, &input, name_type, &mut exchange.name) == 0);
        ensure!(!exchange.name.is_null() && approved.active());
        let status = gss_init_sec_context(
            &mut minor,
            ptr::null_mut(), // current system identity, only after explicit native approval
            &mut exchange.context,
            exchange.name,
            mechanism,
            0,
            0,
            ptr::null_mut(),
            ptr::null(),
            &mut actual,
            &mut exchange.output,
            &mut flags,
            ptr::null_mut(),
        );
        const DELEGATED: u32 = 1;
        ensure!(status == 0 && flags & DELEGATED == 0);
        ensure!(!actual.is_null() && gss_oid_equal(actual, mechanism) != 0);
        ensure!(!exchange.output.value.is_null() && (1..=65536).contains(&exchange.output.length));
        let proof =
            slice::from_raw_parts(exchange.output.value.cast::<u8>(), exchange.output.length);
        Ok(Zeroizing::new(BASE64_STANDARD.encode(proof)))
    }
}
