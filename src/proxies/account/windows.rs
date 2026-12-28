//! Windows knows the user, and speaks for them.
use anyhow::{Result, bail, ensure};
use std::ptr;
use windows::{
    Win32::{
        Foundation::{
            SEC_E_OK, SEC_I_COMPLETE_AND_CONTINUE, SEC_I_COMPLETE_NEEDED, SEC_I_CONTINUE_NEEDED,
        },
        Security::{
            Authentication::Identity::{
                AcquireCredentialsHandleW, CompleteAuthToken, DeleteSecurityContext,
                FreeContextBuffer, FreeCredentialsHandle, ISC_REQ_ALLOCATE_MEMORY,
                ISC_REQ_CONNECTION, InitializeSecurityContextW, SECBUFFER_TOKEN, SECBUFFER_VERSION,
                SECPKG_CRED_OUTBOUND, SECURITY_NATIVE_DREP, SecBuffer, SecBufferDesc,
            },
            Credentials::SecHandle,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// Read what Windows wrote, and give the memory back.
///
/// # Safety
/// Windows made this buffer, and nobody has given it back.
unsafe fn taken(part: &SecBuffer) -> Vec<u8> {
    if part.pvBuffer.is_null() {
        return vec![];
    }
    let token = part.pvBuffer.cast::<u8>().cast_const();
    // SAFETY: Windows says how long it is.
    unsafe {
        let token = std::slice::from_raw_parts(token, part.cbBuffer as usize).to_vec();
        let _ = FreeContextBuffer(part.pvBuffer);
        token
    }
}

/// A talk with one proxy about the user.
pub struct Exchange {
    user: SecHandle,
    talk: Option<SecHandle>,
    service: HSTRING,
}

impl Exchange {
    /// `scheme` is `Negotiate` or `NTLM`, which Windows calls the same.
    pub fn new(scheme: &str, service: &str) -> Result<Self> {
        let mut user = SecHandle::default();
        // SAFETY: the scheme is a text, and Windows fills in the handle.
        unsafe {
            AcquireCredentialsHandleW(
                PCWSTR::null(),
                &HSTRING::from(scheme),
                SECPKG_CRED_OUTBOUND,
                None,
                None,
                None,
                None,
                &mut user,
                None,
            )?
        };
        Ok(Self {
            user,
            talk: None,
            service: HSTRING::from(service),
        })
    }

    /// What to tell the proxy next, after what it said.
    pub fn step(&mut self, said: Option<&[u8]>) -> Result<Vec<u8>> {
        ensure!(said.is_some() == self.talk.is_some(), "nothing to answer");
        let mut said_part = SecBuffer {
            BufferType: SECBUFFER_TOKEN,
            cbBuffer: said.map_or(0, <[u8]>::len).try_into()?,
            pvBuffer: said.map_or(ptr::null_mut(), |said| said.as_ptr().cast_mut().cast()),
        };
        let said = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 1,
            pBuffers: &mut said_part,
        };
        let mut part = SecBuffer {
            BufferType: SECBUFFER_TOKEN,
            ..Default::default()
        };
        let mut answer = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 1,
            pBuffers: &mut part,
        };
        let mut talk = self.talk.unwrap_or_default();
        let old = self.talk;
        // SAFETY: all buffers live until the calls end. Windows makes the
        // answer, which is given back below.
        let (state, token) = unsafe {
            let mut state = InitializeSecurityContextW(
                Some(&self.user),
                old.as_ref().map(ptr::from_ref),
                Some(self.service.as_ptr()),
                ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_CONNECTION,
                0,
                SECURITY_NATIVE_DREP,
                old.is_some().then_some(&raw const said),
                0,
                Some(&mut talk),
                Some(&mut answer),
                &mut 0,
                None,
            );
            if state.is_ok() {
                self.talk = Some(talk);
            }
            if [SEC_I_COMPLETE_NEEDED, SEC_I_COMPLETE_AND_CONTINUE].contains(&state) {
                CompleteAuthToken(&talk, &answer)?;
                state = SEC_E_OK;
            }
            (state, taken(&part))
        };
        if ![SEC_E_OK, SEC_I_CONTINUE_NEEDED].contains(&state) {
            bail!("Windows can't answer: {state}");
        }
        ensure!(!token.is_empty(), "nothing more to say");
        Ok(token)
    }
}

impl Drop for Exchange {
    fn drop(&mut self) {
        // SAFETY: both handles are open, and this is their end.
        unsafe {
            if let Some(talk) = self.talk {
                let _ = DeleteSecurityContext(&talk);
            }
            let _ = FreeCredentialsHandle(&self.user);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use windows::Win32::Security::Authentication::Identity::{
        ASC_REQ_ALLOCATE_MEMORY, AcceptSecurityContext, SECPKG_CRED_INBOUND,
    };

    /// The other side of the talk, on this computer. It is what a proxy does.
    pub struct Guard {
        own: SecHandle,
        talk: Option<SecHandle>,
    }

    // SAFETY: a handle can be used on any thread, one at a time.
    unsafe impl Send for Guard {}

    impl Guard {
        pub fn new(scheme: &str) -> Self {
            let mut own = SecHandle::default();
            // SAFETY: as for the user.
            unsafe {
                AcquireCredentialsHandleW(
                    PCWSTR::null(),
                    &HSTRING::from(scheme),
                    SECPKG_CRED_INBOUND,
                    None,
                    None,
                    None,
                    None,
                    &mut own,
                    None,
                )
                .unwrap()
            };
            Self { own, talk: None }
        }

        /// The next riddle, or nothing once the user is known.
        pub fn hear(&mut self, said: &[u8]) -> Result<Option<Vec<u8>>> {
            let mut said_part = SecBuffer {
                BufferType: SECBUFFER_TOKEN,
                cbBuffer: said.len().try_into()?,
                pvBuffer: said.as_ptr().cast_mut().cast(),
            };
            let said = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 1,
                pBuffers: &mut said_part,
            };
            let mut part = SecBuffer {
                BufferType: SECBUFFER_TOKEN,
                ..Default::default()
            };
            let mut answer = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 1,
                pBuffers: &mut part,
            };
            let old = self.talk;
            let mut talk = old.unwrap_or_default();
            // SAFETY: as for the user.
            unsafe {
                let state = AcceptSecurityContext(
                    Some(&self.own),
                    old.as_ref().map(ptr::from_ref),
                    Some(&said),
                    ASC_REQ_ALLOCATE_MEMORY,
                    SECURITY_NATIVE_DREP,
                    Some(&mut talk),
                    Some(&mut answer),
                    &mut 0,
                    None,
                );
                state.ok()?;
                self.talk = Some(talk);
                let token = taken(&part);
                Ok((state == SEC_I_CONTINUE_NEEDED).then_some(token))
            }
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: as for the user.
            unsafe {
                if let Some(talk) = self.talk {
                    let _ = DeleteSecurityContext(&talk);
                }
                let _ = FreeCredentialsHandle(&self.own);
            }
        }
    }

    #[test]
    fn windows_proves_who_the_user_is() {
        for scheme in ["Negotiate", "NTLM"] {
            let mut user = Exchange::new(scheme, "HTTP/127.0.0.1").unwrap();
            let mut guard = Guard::new(scheme);
            assert!(user.step(Some(b"too early")).is_err());
            let first = user.step(None).unwrap();
            let riddle = guard.hear(&first).unwrap().expect("a riddle");
            let answer = user.step(Some(&riddle)).unwrap();
            assert_eq!(guard.hear(&answer).unwrap(), None, "{scheme}");
        }
        let mut user = Exchange::new("NTLM", "HTTP/127.0.0.1").unwrap();
        user.step(None).unwrap();
        assert!(user.step(Some(b"no riddle")).is_err());
        assert!(Exchange::new("Unknown", "HTTP/127.0.0.1").is_err());
    }
}
