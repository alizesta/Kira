//! Windows Credential Manager adapter for the application-owned vault port.
//!
//! The real-vault round-trip test below needs an interactive Windows logon session with
//! Credential Manager access. It may fail in restricted/headless Windows service contexts
//! where `CredWriteW` is denied or unavailable; the in-memory vault tests cover the portable
//! contract on every platform.

use kira_app::credentials::{
    CredentialTarget, CredentialVault, CredentialVaultError, SecretBufferError, SecretBytes,
    SecretLease, MAX_CREDENTIAL_BYTES,
};
use zeroize::Zeroize;

/// Windows generic credentials have a documented 2,560-byte credential-blob limit.
pub const MAX_CREDENTIAL_BLOB_BYTES: usize = MAX_CREDENTIAL_BYTES;

fn wipe_credential_blob(bytes: &mut [u8]) {
    bytes.zeroize();
}

fn map_secret_buffer_error(error: SecretBufferError) -> CredentialVaultError {
    match error {
        SecretBufferError::Empty => CredentialVaultError::EmptySecret,
        SecretBufferError::TooLarge => CredentialVaultError::TooLarge,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCredentialVault;

impl CredentialVault for WindowsCredentialVault {
    fn store(
        &self,
        target: &CredentialTarget,
        secret: SecretBytes,
    ) -> Result<(), CredentialVaultError> {
        if secret.is_empty() {
            return Err(CredentialVaultError::EmptySecret);
        }
        if secret.as_bytes().len() > MAX_CREDENTIAL_BLOB_BYTES {
            return Err(CredentialVaultError::TooLarge);
        }
        #[cfg(windows)]
        {
            use std::ptr::null_mut;
            use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED};
            use windows_sys::Win32::Security::Credentials::{
                CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
            };

            let target_name: Vec<u16> = target.as_str().encode_utf16().chain(Some(0)).collect();
            let credential = CREDENTIALW {
                Flags: 0,
                Type: CRED_TYPE_GENERIC,
                TargetName: target_name.as_ptr() as *mut u16,
                Comment: null_mut(),
                LastWritten: unsafe { std::mem::zeroed() },
                CredentialBlobSize: secret.as_bytes().len() as u32,
                CredentialBlob: secret.as_bytes().as_ptr() as *mut u8,
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount: 0,
                Attributes: null_mut(),
                TargetAlias: null_mut(),
                UserName: null_mut(),
            };
            // CredWriteW replaces an existing target/type in one OS operation. Never delete
            // the old entry first: failure must not create a credential-loss window.
            let written = unsafe { CredWriteW(&credential, 0) };
            if written == 0 {
                return Err(if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                    CredentialVaultError::AccessDenied
                } else {
                    CredentialVaultError::Unavailable
                });
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = target;
            Err(CredentialVaultError::Unavailable)
        }
    }

    fn read(
        &self,
        target: &CredentialTarget,
    ) -> Result<SecretLease, CredentialVaultError> {
        #[cfg(windows)]
        {
            use std::ffi::c_void;
            use std::ptr::{null_mut, NonNull};
            use std::slice;
            use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_NOT_FOUND};
            use windows_sys::Win32::Security::Credentials::{
                CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
            };

            let target_name: Vec<u16> = target.as_str().encode_utf16().chain(Some(0)).collect();
            let mut credential: *mut CREDENTIALW = null_mut();
            let read = unsafe {
                CredReadW(target_name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential)
            };
            if read == 0 {
                let error = unsafe { GetLastError() };
                return Err(match error {
                    ERROR_NOT_FOUND => CredentialVaultError::NotFound,
                    ERROR_ACCESS_DENIED => CredentialVaultError::AccessDenied,
                    _ => CredentialVaultError::Unavailable,
                });
            }
            let Some(pointer) = NonNull::new(credential) else {
                return Err(CredentialVaultError::Unreadable);
            };
            let result = unsafe {
                let item = pointer.as_ref();
                let length = item.CredentialBlobSize as usize;
                if item.Type != CRED_TYPE_GENERIC || item.CredentialBlob.is_null() || length == 0 {
                    Err(CredentialVaultError::Unreadable)
                } else if length > MAX_CREDENTIAL_BLOB_BYTES {
                    Err(CredentialVaultError::TooLarge)
                } else {
                    let bytes = slice::from_raw_parts(item.CredentialBlob, length).to_vec();
                    SecretLease::new(bytes).map_err(map_secret_buffer_error)
                }
            };
            // CredReadW returns one OS-owned allocation. Wipe its plaintext blob before
            // releasing the block with CredFree, on both success and validation failure.
            unsafe {
                let item = pointer.as_ref();
                if !item.CredentialBlob.is_null() && item.CredentialBlobSize > 0 {
                    // Wipe the full OS-reported allocation, including oversized blobs rejected above.
                    let blob = slice::from_raw_parts_mut(
                        item.CredentialBlob,
                        item.CredentialBlobSize as usize,
                    );
                    wipe_credential_blob(blob);
                }
                CredFree(pointer.as_ptr() as *const c_void);
            }
            result
        }
        #[cfg(not(windows))]
        {
            let _ = target;
            Err(CredentialVaultError::Unavailable)
        }
    }

    fn remove(&self, target: &CredentialTarget) -> Result<(), CredentialVaultError> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_NOT_FOUND};
            use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};

            let target_name: Vec<u16> = target.as_str().encode_utf16().chain(Some(0)).collect();
            let deleted = unsafe { CredDeleteW(target_name.as_ptr(), CRED_TYPE_GENERIC, 0) };
            if deleted != 0 {
                Ok(())
            } else {
                match unsafe { GetLastError() } {
                    ERROR_NOT_FOUND => Ok(()),
                    ERROR_ACCESS_DENIED => Err(CredentialVaultError::AccessDenied),
                    _ => Err(CredentialVaultError::Unavailable),
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = target;
            Err(CredentialVaultError::Unavailable)
        }
    }
}

/// In-memory vault for tests and headless runs injected through `HostConfig`; never persisted.
#[derive(Default)]
pub struct MemoryCredentialVault(std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>);

impl MemoryCredentialVault {
    pub fn new() -> Self {
        Self::default()
    }
}

impl kira_app::credentials::CredentialVault for MemoryCredentialVault {
    fn store(
        &self,
        target: &kira_app::credentials::CredentialTarget,
        secret: kira_core::credentials::SecretBytes,
    ) -> Result<(), kira_app::credentials::CredentialVaultError> {
        let mut map = self.0.lock().map_err(|_| kira_app::credentials::CredentialVaultError::Unavailable)?;
        map.insert(target.as_str().to_owned(), secret.as_bytes().to_vec());
        Ok(())
    }

    fn read(
        &self,
        target: &kira_app::credentials::CredentialTarget,
    ) -> Result<kira_core::credentials::SecretLease, kira_app::credentials::CredentialVaultError> {
        use kira_app::credentials::CredentialVaultError as E;
        let map = self.0.lock().map_err(|_| E::Unavailable)?;
        let bytes = map.get(target.as_str()).cloned().ok_or(E::NotFound)?;
        kira_core::credentials::SecretLease::new(bytes).map_err(|_| E::Unreadable)
    }

    fn remove(
        &self,
        target: &kira_app::credentials::CredentialTarget,
    ) -> Result<(), kira_app::credentials::CredentialVaultError> {
        let mut map = self.0.lock().map_err(|_| kira_app::credentials::CredentialVaultError::Unavailable)?;
        map.remove(target.as_str());
        Ok(())
    }
}

/// Clonable, Debug-able holder so `HostConfig` can carry an injected vault.
#[derive(Clone)]
pub struct VaultHandle(pub std::sync::Arc<dyn kira_app::credentials::CredentialVault>);
impl std::fmt::Debug for VaultHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VaultHandle")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_app::credentials::{BuiltinCredentialKind, CredentialTarget};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use zeroize::Zeroizing;

    #[derive(Default)]
    struct FakeCredentialVault {
        values: Mutex<HashMap<String, Zeroizing<Vec<u8>>>>,
    }

    impl CredentialVault for FakeCredentialVault {
        fn store(
            &self,
            target: &CredentialTarget,
            secret: SecretBytes,
        ) -> Result<(), CredentialVaultError> {
            if secret.is_empty() {
                return Err(CredentialVaultError::EmptySecret);
            }
            if secret.as_bytes().len() > MAX_CREDENTIAL_BLOB_BYTES {
                return Err(CredentialVaultError::TooLarge);
            }
            self.values
                .lock()
                .map_err(|_| CredentialVaultError::Unavailable)?
                .insert(target.as_str().to_owned(), Zeroizing::new(secret.as_bytes().to_vec()));
            Ok(())
        }

        fn read(
            &self,
            target: &CredentialTarget,
        ) -> Result<SecretLease, CredentialVaultError> {
            let values = self.values.lock().map_err(|_| CredentialVaultError::Unavailable)?;
            let value = values.get(target.as_str()).ok_or(CredentialVaultError::NotFound)?;
            SecretLease::new(value.as_slice().to_vec()).map_err(map_secret_buffer_error)
        }

        fn remove(&self, target: &CredentialTarget) -> Result<(), CredentialVaultError> {
            self.values
                .lock()
                .map_err(|_| CredentialVaultError::Unavailable)?
                .remove(target.as_str());
            Ok(())
        }
    }

    fn assert_vault_contract(vault: &dyn CredentialVault, target: &CredentialTarget) {
        // Delete is idempotent.
        vault.remove(target).expect("remove missing target");
        vault.store(target, SecretBytes::new(b"first-secret".to_vec()).expect("bounded secret")).expect("store");
        let first = vault.read(target).expect("read");
        assert_eq!(first.as_bytes(), b"first-secret");
        assert!(!format!("{first:?}").contains("first-secret"));

        vault.store(target, SecretBytes::new(b"rotated-secret".to_vec()).expect("bounded secret")).expect("replace");
        let rotated = vault.read(target).expect("read rotated secret");
        assert_eq!(rotated.as_bytes(), b"rotated-secret");

        vault.remove(target).expect("remove");
        vault.remove(target).expect("remove remains idempotent");
        assert_eq!(vault.read(target).unwrap_err(), CredentialVaultError::NotFound);
    }

    #[test]
    fn credential_blob_wiper_clears_the_entire_os_reported_length() {
        let mut blob = vec![0xA5; MAX_CREDENTIAL_BLOB_BYTES + 1024];
        wipe_credential_blob(&mut blob);
        assert!(blob.iter().all(|byte| *byte == 0));
    }

    #[test]
    fn fake_vault_passes_store_read_replace_remove_contract() {
        let vault = FakeCredentialVault::default();
        let target = CredentialTarget::provider("contract-test").unwrap();
        assert_vault_contract(&vault, &target);
    }

    #[test]
    fn fake_vault_enforces_blob_limit_without_persisting_oversized_data() {
        let vault = FakeCredentialVault::default();
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Tavily);
        assert_eq!(
            SecretBytes::new(vec![b'x'; MAX_CREDENTIAL_BLOB_BYTES + 1]).unwrap_err(),
            SecretBufferError::TooLarge
        );
        assert_eq!(vault.read(&target).unwrap_err(), CredentialVaultError::NotFound);
    }

    /// Exercises the real Windows Credential Manager; skipped on non-Windows and potentially
    /// environment-dependent under restricted/headless Windows service accounts.
    #[cfg(windows)]
    #[test]
    fn windows_vault_round_trips_and_removes_a_per_provider_credential() {
        let vault = WindowsCredentialVault;
        let target = CredentialTarget::provider(&format!("test-{}", std::process::id())).unwrap();
        let _ = vault.remove(&target);
        assert_vault_contract(&vault, &target);
    }

    /// Exercises two canonical Google slots through the real OS vault. This test runs only on
    /// an isolated GitHub-hosted Windows runner; it deliberately uses the two highest slot IDs.
    #[cfg(windows)]
    #[test]
    fn windows_vault_keeps_google_key_slots_independent() {
        let vault = WindowsCredentialVault;
        let first = CredentialTarget::google_key_slot(1023).expect("valid Google slot");
        let second = CredentialTarget::google_key_slot(1024).expect("valid Google slot");

        // GitHub-hosted runners are ephemeral. Remove leftovers from a retried job before use.
        vault.remove(&first).expect("clear first test slot");
        vault.remove(&second).expect("clear second test slot");

        vault.store(&first, SecretBytes::new(b"google-slot-one".to_vec()).expect("secret")).expect("write first slot");
        vault.store(&second, SecretBytes::new(b"google-slot-two".to_vec()).expect("secret")).expect("write second slot");
        assert_eq!(vault.read(&first).expect("read first slot").as_bytes(), b"google-slot-one");
        assert_eq!(vault.read(&second).expect("read second slot").as_bytes(), b"google-slot-two");

        vault.store(&first, SecretBytes::new(b"google-slot-one-rotated".to_vec()).expect("secret")).expect("replace first slot");
        assert_eq!(vault.read(&first).expect("read rotated first slot").as_bytes(), b"google-slot-one-rotated");
        assert_eq!(vault.read(&second).expect("second slot remains independent").as_bytes(), b"google-slot-two");

        vault.remove(&first).expect("remove first slot");
        vault.remove(&second).expect("remove second slot");
        assert_eq!(vault.read(&first).unwrap_err(), CredentialVaultError::NotFound);
        assert_eq!(vault.read(&second).unwrap_err(), CredentialVaultError::NotFound);
    }
}
