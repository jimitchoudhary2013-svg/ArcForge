//! Sign-ins, kept by Windows Credential Manager. They are never written to
//! Galideck's own files, and never sent to the window.

/// One sign-in's place in Credential Manager.
#[derive(Clone, Copy)]
pub struct Drawer(&'static str);

impl Drawer {
    // The name from before Galideck was called that. Changing it would lose the
    // sign-in people already saved.
    pub const SUNSHINE: Drawer = Drawer("GameDeck/Sunshine");
    /// The person's own Galideck account: who it is, and the token that signs
    /// them in again. The name is from when Galideck was called ARCFORGE.
    pub const ACCOUNT: Drawer = Drawer("ARCFORGE/Account");

    /// Tests never touch the real ones.
    #[cfg(test)]
    pub fn for_a_test(name: &'static str) -> Drawer {
        Drawer(name)
    }
}

#[derive(Clone)]
pub struct SignIn {
    pub username: String,
    pub password: String,
}

#[cfg(windows)]
mod platform {
    use super::{Drawer, SignIn};
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    impl Drawer {
        pub fn save(self, sign_in: &SignIn) -> std::io::Result<()> {
            let mut name = wide(self.0);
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

        pub fn load(self) -> Option<SignIn> {
            let name = wide(self.0);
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
                    String::from_utf16_lossy(std::slice::from_raw_parts(
                        credential.UserName,
                        length,
                    ))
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

        pub fn forget(self) {
            let name = wide(self.0);
            // SAFETY: the name is null-terminated. Nothing saved is fine.
            unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_sign_in_comes_back_as_it_was_saved() {
            let drawer = Drawer("Galideck/Test of saving");
            let sign_in = SignIn {
                username: "J\u{fc}rgen".into(),
                password: "p\u{e4}ss \u{1f600} \"word\"".into(),
            };
            drawer.save(&sign_in).unwrap();
            let back = drawer.load().unwrap();
            assert_eq!(
                (back.username, back.password),
                (sign_in.username, sign_in.password)
            );
            drawer.forget();
            assert!(drawer.load().is_none());
        }
    }
}

/// Non-Windows build: remembered until the program closes. While developing,
/// `GALIDECK_SECRETS` can name a folder instead, to try out restarting.
#[cfg(not(windows))]
mod platform {
    use super::{Drawer, SignIn};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard};

    static SAVED: Mutex<Option<HashMap<&str, SignIn>>> = Mutex::new(None);

    fn saved() -> MutexGuard<'static, Option<HashMap<&'static str, SignIn>>> {
        SAVED.lock().unwrap_or_else(|err| err.into_inner())
    }

    impl Drawer {
        fn file(self) -> Option<PathBuf> {
            let folder = std::env::var_os("GALIDECK_SECRETS").filter(|_| cfg!(debug_assertions))?;
            Some(PathBuf::from(folder).join(self.0.replace('/', "-")))
        }

        pub fn save(self, sign_in: &SignIn) -> std::io::Result<()> {
            if let Some(file) = self.file() {
                return std::fs::write(file, format!("{}\n{}", sign_in.username, sign_in.password));
            }
            saved()
                .get_or_insert_default()
                .insert(self.0, sign_in.clone());
            Ok(())
        }

        pub fn load(self) -> Option<SignIn> {
            if let Some(file) = self.file() {
                let text = std::fs::read_to_string(file).ok()?;
                let (username, password) = text.split_once('\n')?;
                return Some(SignIn {
                    username: username.to_string(),
                    password: password.to_string(),
                });
            }
            saved().as_ref()?.get(self.0).cloned()
        }

        pub fn forget(self) {
            if let Some(file) = self.file() {
                let _ = std::fs::remove_file(file);
            } else if let Some(all) = saved().as_mut() {
                all.remove(self.0);
            }
        }
    }
}
