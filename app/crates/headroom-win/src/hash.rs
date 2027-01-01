//! The check number of a file, worked out by Windows. Two files with the same number are the same file.

use std::{fs, io, path::Path};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

/// SHA-256 as 64 letters and digits, as other programs write it too. Reads the whole file, so not on the thread of the
/// window.
pub fn sha256(file: &Path) -> io::Result<String> {
    let sum = sha256_of(&fs::read(file)?)?;
    Ok(sum.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn sha256_of(bytes: &[u8]) -> io::Result<[u8; 32]> {
    let size = u32::try_from(bytes.len()).map_err(io::Error::other)?;
    let mut sum = [0u8; 32];
    // SAFETY: both places are ours and their sizes stand beside them. This way of working needs no opening and no closing.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            size,
            sum.as_mut_ptr(),
            sum.len() as u32,
        )
    };
    if status != 0 {
        return Err(io::Error::other(format!("Windows said {status:#x}")));
    }
    Ok(sum)
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_is_the_number_that_everybody_gets() {
        let file = std::env::temp_dir().join(format!("headroom-hash-{}", std::process::id()));
        std::fs::write(&file, "abc").expect("written");
        let sum = super::sha256(&file).expect("read");
        std::fs::remove_file(&file).expect("removed");
        // The example in the standard itself.
        assert_eq!(
            sum,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
