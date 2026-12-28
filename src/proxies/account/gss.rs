//! Kerberos, as macOS and many kinds of Linux have it. The library is only
//! there where somebody has set it up.
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::{CStr, c_void},
    mem::transmute,
    ptr, slice,
};

type Handle = *mut c_void;
type Kind = *const c_void;

#[repr(C)]
struct Buffer {
    length: usize,
    value: Handle,
}

type ImportName = unsafe extern "C" fn(*mut u32, *const Buffer, Kind, *mut Handle) -> u32;
type Begin = unsafe extern "C" fn(
    *mut u32,
    Handle,
    *mut Handle,
    Handle,
    Kind,
    u32,
    u32,
    Handle,
    *const Buffer,
    *mut Kind,
    *mut Buffer,
    *mut u32,
    *mut u32,
) -> u32;
type FreeBuffer = unsafe extern "C" fn(*mut u32, *mut Buffer) -> u32;
type FreeTalk = unsafe extern "C" fn(*mut u32, *mut Handle, *mut Buffer) -> u32;
type FreeName = unsafe extern "C" fn(*mut u32, *mut Handle) -> u32;

#[cfg(target_os = "macos")]
const LIBRARY: &CStr = c"/System/Library/Frameworks/GSS.framework/GSS";
#[cfg(not(target_os = "macos"))]
const LIBRARY: &CStr = c"libgssapi_krb5.so.2";

struct Library {
    import_name: ImportName,
    begin: Begin,
    free_buffer: FreeBuffer,
    free_talk: FreeTalk,
    free_name: FreeName,
    kerberos: Kind,
    principal: Kind,
}

impl Library {
    fn open() -> Result<Self> {
        // SAFETY: the system has these functions under these names, with these
        // types. The library stays open for ever.
        unsafe {
            let library = libc::dlopen(LIBRARY.as_ptr(), libc::RTLD_LAZY);
            ensure!(!library.is_null(), "this system has no Kerberos");
            let find = |name: &CStr| {
                let found = libc::dlsym(library, name.as_ptr());
                ensure!(!found.is_null(), "this Kerberos is unknown");
                Ok(found)
            };
            // macOS has the kinds themselves, others have pointers to them.
            #[cfg(target_os = "macos")]
            let (kerberos, principal) = (
                find(c"__gss_krb5_mechanism_oid_desc")?.cast_const(),
                find(c"__gss_krb5_nt_principal_name_oid_desc")?.cast_const(),
            );
            #[cfg(not(target_os = "macos"))]
            let (kerberos, principal) = (
                *find(c"gss_mech_krb5")?.cast::<Kind>(),
                *find(c"GSS_KRB5_NT_PRINCIPAL_NAME")?.cast::<Kind>(),
            );
            Ok(Self {
                import_name: transmute::<Handle, ImportName>(find(c"gss_import_name")?),
                begin: transmute::<Handle, Begin>(find(c"gss_init_sec_context")?),
                free_buffer: transmute::<Handle, FreeBuffer>(find(c"gss_release_buffer")?),
                free_talk: transmute::<Handle, FreeTalk>(find(c"gss_delete_sec_context")?),
                free_name: transmute::<Handle, FreeName>(find(c"gss_release_name")?),
                kerberos,
                principal,
            })
        }
    }
}

/// A talk with one proxy about the user.
pub struct Exchange {
    library: Library,
    name: Handle,
    talk: Handle,
}

impl Exchange {
    pub fn new(scheme: &str, service: &str) -> Result<Self> {
        if scheme != "Negotiate" {
            bail!("only Windows knows {scheme}");
        }
        let mut exchange = Self {
            library: Library::open()?,
            name: ptr::null_mut(),
            talk: ptr::null_mut(),
        };
        let text = Buffer {
            length: service.len(),
            value: service.as_ptr().cast_mut().cast(),
        };
        let library = &exchange.library;
        // SAFETY: the text lives until the call ends.
        let state =
            unsafe { (library.import_name)(&mut 0, &text, library.principal, &mut exchange.name) };
        ensure!(
            state == 0 && !exchange.name.is_null(),
            "no name for {service}"
        );
        Ok(exchange)
    }

    /// What to tell the proxy next, after what it said.
    pub fn step(&mut self, said: Option<&[u8]>) -> Result<Vec<u8>> {
        ensure!(said.is_some() != self.talk.is_null(), "nothing to answer");
        let said = said.map(|said| Buffer {
            length: said.len(),
            value: said.as_ptr().cast_mut().cast(),
        });
        let mut answer = Buffer {
            length: 0,
            value: ptr::null_mut(),
        };
        // SAFETY: all buffers live until the call ends. The library makes the
        // answer, which is given back. Null means the account of the user.
        let (state, token) = unsafe {
            let state = (self.library.begin)(
                &mut 0,
                ptr::null_mut(),
                &mut self.talk,
                self.name,
                self.library.kerberos,
                0,
                0,
                ptr::null_mut(),
                said.as_ref().map_or(ptr::null(), ptr::from_ref),
                ptr::null_mut(),
                &mut answer,
                ptr::null_mut(),
                ptr::null_mut(),
            );
            let token = match answer.value.is_null() {
                true => vec![],
                false => {
                    let token = answer.value.cast::<u8>().cast_const();
                    slice::from_raw_parts(token, answer.length).to_vec()
                }
            };
            (self.library.free_buffer)(&mut 0, &mut answer);
            (state, token)
        };
        // The upper half has the errors. One bit of the lower half says that
        // the talk goes on.
        ensure!(state >> 16 == 0, "Kerberos has no ticket for this proxy");
        Some(token)
            .filter(|token| !token.is_empty())
            .context("nothing more to say")
    }
}

impl Drop for Exchange {
    fn drop(&mut self) {
        // SAFETY: only the library writes these handles, and this is their end.
        unsafe {
            if !self.talk.is_null() {
                (self.library.free_talk)(&mut 0, &mut self.talk, ptr::null_mut());
            }
            if !self.name.is_null() {
                (self.library.free_name)(&mut 0, &mut self.name);
            }
        }
    }
}
