//! The Sunshine sign-in, kept by Windows Credential Manager. It is never
//! written to ARCFORGE's own files, and never sent to the window.

#[derive(Clone)]
pub struct SignIn {
    pub username: String,
    pub password: String,
}

pub use platform::{forget, load, save};

#[cfg(windows)]
mod platform {
    use super::SignIn;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    // The name from before ARCFORGE was called that. Changing it would lose the
    // sign-in people already saved.
    const NAME: &str = "GameDeck/Sunshine";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub fn save(sign_in: &SignIn) -> std::io::Result<()> {
        let mut name = wide(NAME);
        let mut username = wide(&sign_in.username);
        let mut secret = sign_in.password.as_bytes().to_vec();
        let credential = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            CredentialBlobSize: secret.len() as u32,
            CredentialBlob: secret.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: username.as_mut_ptr(),
        };
        // SAFETY: every pointer outlives the call.
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn load() -> Option<SignIn> {
        let name = wide(NAME);
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the name is null-terminated and `found` is writable.
        if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 {
            return None;
        }
        // SAFETY: Windows filled this in; it stays valid until CredFree.
        let sign_in = unsafe {
            let credential = &*found;
            let secret = if credential.CredentialBlob.is_null() {
                &[]
            } else {
                std::slice::from_raw_parts(
                    credential.CredentialBlob,
                    credential.CredentialBlobSize as usize,
                )
            };
            let mut length = 0;
            while !credential.UserName.is_null() && *credential.UserName.add(length) != 0 {
                length += 1;
            }
            let username = if length == 0 {
                String::new()
            } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(credential.UserName, length))
            };
            let sign_in = SignIn {
                username,
                password: String::from_utf8_lossy(secret).into_owned(),
            };
            CredFree(found.cast());
            sign_in
        };
        Some(sign_in)
    }

    pub fn forget() {
        let name = wide(NAME);
        // SAFETY: the name is null-terminated. Nothing saved is fine.
        unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_sign_in_comes_back_as_it_was_saved() {
            let before = load();
            let sign_in = SignIn {
                username: "J\u{fc}rgen".into(),
                password: "p\u{e4}ss \u{1f600} \"word\"".into(),
            };
            save(&sign_in).unwrap();
            let back = load().unwrap();
            assert_eq!(
                (back.username, back.password),
                (sign_in.username, sign_in.password)
            );
            forget();
            assert!(load().is_none());
            if let Some(before) = before {
                save(&before).unwrap();
            }
        }
    }
}

/// Non-Windows build: remembered until the program closes.
#[cfg(not(windows))]
mod platform {
    use super::SignIn;
    use std::sync::Mutex;

    static SAVED: Mutex<Option<SignIn>> = Mutex::new(None);

    pub fn save(sign_in: &SignIn) -> std::io::Result<()> {
        *SAVED.lock().unwrap_or_else(|err| err.into_inner()) = Some(sign_in.clone());
        Ok(())
    }

    pub fn load() -> Option<SignIn> {
        SAVED.lock().unwrap_or_else(|err| err.into_inner()).clone()
    }

    pub fn forget() {
        *SAVED.lock().unwrap_or_else(|err| err.into_inner()) = None;
    }
}
