//! Makes it harder for another program to get its code into Headroom. Called before anything else.

use windows_sys::Win32::System::{
    LibraryLoader::{
        LOAD_LIBRARY_SEARCH_SYSTEM32, LOAD_LIBRARY_SEARCH_USER_DIRS, SetDefaultDllDirectories,
    },
    SystemServices::PROCESS_MITIGATION_IMAGE_LOAD_POLICY,
    Threading::{
        PROCESS_MITIGATION_POLICY, ProcessChildProcessPolicy, ProcessDynamicCodePolicy,
        ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, ProcessSignaturePolicy,
        SetProcessMitigationPolicy,
    },
};

/// What Windows reads in a program file before the first line of it runs.
// The linker refuses it unless it begins at a multiple of 8.
#[repr(C, align(16))]
pub struct Beginning {
    size: u32,
    unused: [u8; 74],
    libraries: u16,
    rest: [u8; 240],
}

/// Without this, Windows looks for its own libraries next to the program first. Somebody who can write into the folder of
/// Headroom, or into Downloads, could put a wrong "version.dll" there, and Headroom would run it. With this it looks only
/// in the folder of Windows. The linker finds it by its name.
#[used]
#[unsafe(no_mangle)]
pub static _load_config_used: Beginning = Beginning {
    size: 320,
    unused: [0; 74],
    libraries: LOAD_LIBRARY_SEARCH_SYSTEM32 as u16,
    rest: [0; 240],
};
const _: () = assert!(size_of::<Beginning>() == 320);

/// No code from other computers, no code that was written by a program with fewer rights, and the folder of Windows is
/// looked at first.
const POLICY: u32 = 0b111;

/// True if Windows took both. An old Windows may refuse, and then everything works as before.
pub fn harden() -> bool {
    // A file next to Headroom with the name of a Windows library must never be taken for it.
    // SAFETY: only a number is given.
    let folders = unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS)
    } != 0;
    let mut policy = PROCESS_MITIGATION_IMAGE_LOAD_POLICY::default();
    policy.Anonymous.Flags = POLICY;
    // SAFETY: the structure belongs to this policy and its own size is given.
    let code = unsafe {
        SetProcessMitigationPolicy(
            ProcessImageLoadPolicy,
            (&raw const policy).cast(),
            size_of::<PROCESS_MITIGATION_IMAGE_LOAD_POLICY>(),
        )
    } != 0;
    folders && code
}

/// For the copy with administrator rights. It does one small thing and ends, so everything it does not need is locked:
/// starting programs, making code, libraries that are not from Microsoft, and the ways in for other programs.
pub fn lock_down() -> bool {
    let set = |which: PROCESS_MITIGATION_POLICY, flags: u32| {
        // SAFETY: each of these four is one number of flags, and its own size is given.
        unsafe {
            SetProcessMitigationPolicy(which, (&raw const flags).cast(), size_of::<u32>()) != 0
        }
    };
    [
        ProcessDynamicCodePolicy,
        ProcessExtensionPointDisablePolicy,
        ProcessSignaturePolicy,
        ProcessChildProcessPolicy,
    ]
    .map(|which| set(which, 1))
    .iter()
    .all(|taken| *taken)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    /// Cannot be taken back, so it happens in a program of its own.
    #[test]
    fn locked_down_it_can_still_read_and_ask_but_start_nothing() {
        const SIGN: &str = "HEADROOM_TEST_LOCK";
        if std::env::var_os(SIGN).is_some() {
            assert!(super::lock_down());
            assert!(crate::processes().is_ok_and(|p| p.len() > 10));
            assert!(!crate::trim_apps(&[]).iter().any(String::is_empty));
            assert!(Command::new("cmd.exe").arg("/c").output().is_err());
            return;
        }
        let me = std::env::current_exe().expect("this test");
        let done = Command::new(me)
            .args([
                "--exact",
                "harden::tests::locked_down_it_can_still_read_and_ask_but_start_nothing",
            ])
            .env(SIGN, "1")
            .output()
            .expect("started");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stdout)
        );
    }

    #[test]
    fn windows_takes_it_and_everything_still_works() {
        assert!(super::harden());
        assert!(crate::battery().is_some() || crate::memory().is_some());
    }
}
