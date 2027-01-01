//! Chance, and a lock for small secrets. Windows keeps the key: only this person on this laptop can open it again, so a
//! copied file is worth nothing.

use std::{io, ptr::null};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, CRYPT_INTEGER_BLOB,
        CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

/// Bytes that nobody can guess.
pub fn chance<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    // SAFETY: the place is ours and its size stands beside it.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            N as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err(io::Error::other(format!("Windows said {status:#x}")));
    }
    Ok(bytes)
}

fn turn(bytes: &[u8], lock: bool) -> io::Result<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(io::Error::other)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut to = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: Windows only reads `from`, fills `to` with a place of its own, and that is copied before it is given back.
    unsafe {
        let fine = if lock {
            CryptProtectData(
                &raw const from,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut to,
            )
        } else {
            CryptUnprotectData(
                &raw const from,
                std::ptr::null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut to,
            )
        };
        if fine == 0 || to.pbData.is_null() {
            return Err(io::Error::last_os_error());
        }
        let all = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(to.pbData.cast());
        Ok(all)
    }
}

pub fn lock(bytes: &[u8]) -> io::Result<Vec<u8>> {
    turn(bytes, true)
}

pub fn unlock(bytes: &[u8]) -> io::Result<Vec<u8>> {
    turn(bytes, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_locked_can_be_opened_and_not_read() {
        let secret = b"nobody may read this";
        let locked = lock(secret).expect("locked");
        assert!(!locked.windows(6).any(|w| w == b"nobody"));
        assert_eq!(unlock(&locked).expect("opened"), secret);
        let mut broken = locked;
        if let Some(last) = broken.last_mut() {
            *last ^= 1;
        }
        assert!(unlock(&broken).is_err());
        assert!(unlock(b"").is_err());
    }

    #[test]
    fn chance_is_never_the_same() {
        let (a, b) = (chance::<48>().expect("a"), chance::<48>().expect("b"));
        assert_ne!(a, b);
    }
}
