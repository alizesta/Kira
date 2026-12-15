//! Windows Credential Manager adapter for the application-owned vault port.

use kira_app::credentials::{
    CredentialTarget, CredentialVault, CredentialVaultError, SecretBytes, SecretLease,
};

/// Windows generic credentials have a documented 2,560-byte credential-blob limit.
pub const MAX_CREDENTIAL_BLOB_BYTES: usize = 2_560;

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
            let written = unsafe { CredWriteW(&credential, 0) };
            if written == 0 {
                return Err(CredentialVaultError::Unavailable);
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
            use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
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
                return Err(if error == ERROR_NOT_FOUND {
                    CredentialVaultError::NotFound
                } else {
                    CredentialVaultError::Unavailable
                });
            }
            let Some(pointer) = NonNull::new(credential) else {
                return Err(CredentialVaultError::Unreadable);
            };
            let result = unsafe {
                let item = pointer.as_ref();
                let length = item.CredentialBlobSize as usize;
                if item.CredentialBlob.is_null() || length == 0 {
                    Err(CredentialVaultError::Unreadable)
                } else if length > MAX_CREDENTIAL_BLOB_BYTES {
                    Err(CredentialVaultError::TooLarge)
                } else {
                    let bytes = slice::from_raw_parts(item.CredentialBlob, length).to_vec();
                    Ok(SecretLease::new(bytes))
                }
            };
            unsafe { CredFree(pointer.as_ptr() as *const c_void) };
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
            use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
            use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};

            let target_name: Vec<u16> = target.as_str().encode_utf16().chain(Some(0)).collect();
            let deleted = unsafe { CredDeleteW(target_name.as_ptr(), CRED_TYPE_GENERIC, 0) };
            if deleted != 0 || unsafe { GetLastError() } == ERROR_NOT_FOUND {
                Ok(())
            } else {
                Err(CredentialVaultError::Unavailable)
            }
        }
        #[cfg(not(windows))]
        {
            let _ = target;
            Err(CredentialVaultError::Unavailable)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_app::credentials::{BuiltinCredentialKind, CredentialTarget};
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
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
            Ok(SecretLease::new(value.as_slice().to_vec()))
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
        vault.store(target, SecretBytes::new(b"first-secret".to_vec())).expect("store");
        let first = vault.read(target).expect("read");
        assert_eq!(first.as_bytes(), b"first-secret");
        assert!(!format!("{first:?}").contains("first-secret"));

        vault.store(target, SecretBytes::new(b"rotated-secret".to_vec())).expect("replace");
        let rotated = vault.read(target).expect("read rotated secret");
        assert_eq!(rotated.as_bytes(), b"rotated-secret");

        vault.remove(target).expect("remove");
        vault.remove(target).expect("remove remains idempotent");
        assert_eq!(vault.read(target).unwrap_err(), CredentialVaultError::NotFound);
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
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Google);
        let oversized = SecretBytes::new(vec![b'x'; MAX_CREDENTIAL_BLOB_BYTES + 1]);
        assert_eq!(vault.store(&target, oversized), Err(CredentialVaultError::TooLarge));
        assert_eq!(vault.read(&target).unwrap_err(), CredentialVaultError::NotFound);
    }

    #[cfg(windows)]
    #[test]
    fn windows_vault_round_trips_and_removes_a_per_provider_credential() {
        let vault = WindowsCredentialVault;
        let target = CredentialTarget::provider(&format!("test-{}", std::process::id())).unwrap();
        let _ = vault.remove(&target);
        vault.store(&target, SecretBytes::new(b"windows-vault-test".to_vec())).unwrap();
        let lease = vault.read(&target).unwrap();
        assert_eq!(lease.as_bytes(), b"windows-vault-test");
        vault.remove(&target).unwrap();
        assert_eq!(vault.read(&target).unwrap_err(), CredentialVaultError::NotFound);
    }
}
