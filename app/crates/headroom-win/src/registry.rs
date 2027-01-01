//! Reading and writing single values of the Windows registry. Never a whole key, except Headroom's own.

use crate::system::wide;
use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS},
    System::Registry::{
        HKEY, KEY_READ, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SZ, RRF_NOEXPAND, RRF_RT_ANY,
        RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_QWORD, RRF_RT_REG_SZ,
        RegCloseKey, RegDeleteKeyValueW, RegDeleteKeyW, RegEnumKeyExW, RegEnumValueW, RegGetValueW,
        RegOpenKeyExW, RegSetKeyValueW,
    },
};

fn check(result: u32) -> io::Result<()> {
    match result {
        ERROR_SUCCESS => Ok(()),
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}

/// The raw bytes of a value, or None if it is not there.
fn get(hive: HKEY, key: &str, value: &str, kinds: u32) -> io::Result<Option<Vec<u8>>> {
    Ok(ask(hive, key, value, kinds)?.map(|(_, data)| data))
}

/// The kind of a value and its raw bytes.
fn ask(hive: HKEY, key: &str, value: &str, kinds: u32) -> io::Result<Option<(u32, Vec<u8>)>> {
    let (key, value) = (wide(key), wide(value));
    let mut data = vec![0u8; 1024];
    loop {
        let (mut size, mut kind) = (data.len() as u32, 0);
        // SAFETY: both texts are null terminated; data and size describe the same buffer.
        let result = unsafe {
            RegGetValueW(
                hive,
                key.as_ptr(),
                value.as_ptr(),
                kinds,
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match result {
            ERROR_SUCCESS => {
                data.truncate(size as usize);
                return Ok(Some((kind, data)));
            }
            ERROR_FILE_NOT_FOUND => return Ok(None),
            ERROR_MORE_DATA if data.len() < 1 << 20 => data.resize(data.len() * 4, 0),
            error => return check(error).map(|()| None),
        }
    }
}

pub fn bytes(hive: HKEY, key: &str, value: &str) -> io::Result<Option<Vec<u8>>> {
    get(hive, key, value, RRF_RT_REG_BINARY)
}

pub fn long(hive: HKEY, key: &str, value: &str) -> Option<u64> {
    let bytes = get(hive, key, value, RRF_RT_REG_QWORD).ok()??;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

/// A text, with names like %AppData% filled in.
pub fn text(hive: HKEY, key: &str, value: &str) -> Option<String> {
    let bytes = get(hive, key, value, RRF_RT_REG_SZ).ok()??;
    let letters: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|c| *c != 0)
        .collect();
    Some(String::from_utf16_lossy(&letters))
}

/// Every line of a list.
pub fn texts(hive: HKEY, key: &str, value: &str) -> Vec<String> {
    let bytes = get(hive, key, value, RRF_RT_REG_MULTI_SZ).ok().flatten();
    let bytes = bytes.unwrap_or_default();
    let letters: Vec<u16> = { bytes.as_chunks::<2>().0.iter() }
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    { letters.split(|c| *c == 0) }
        .filter(|line| !line.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// A text exactly as it is written, with its kind in front, so that it can be put back without any difference.
pub fn exact_text(hive: HKEY, key: &str, value: &str) -> io::Result<Option<Vec<u8>>> {
    let found = ask(hive, key, value, RRF_RT_ANY | RRF_NOEXPAND)?;
    Ok(found.and_then(|(kind, data)| {
        let kind = [REG_SZ, REG_EXPAND_SZ].iter().position(|k| *k == kind)? as u8;
        Some(std::iter::once(kind).chain(data).collect())
    }))
}

/// Writes what `exact_text` has read.
pub fn set_exact_text(hive: HKEY, key: &str, value: &str, exact: &[u8]) -> io::Result<()> {
    let (kind, data) =
        { exact.split_first() }.ok_or_else(|| io::Error::other("nothing to write"))?;
    let kind = [REG_SZ, REG_EXPAND_SZ].get(usize::from(*kind));
    let kind = kind.ok_or_else(|| io::Error::other("an unknown kind"))?;
    set(hive, key, value, *kind, data)
}

pub fn number(hive: HKEY, key: &str, value: &str) -> Option<u32> {
    let bytes = get(hive, key, value, RRF_RT_REG_DWORD).ok()??;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn set(hive: HKEY, key: &str, value: &str, kind: u32, data: &[u8]) -> io::Result<()> {
    let (key, value) = (wide(key), wide(value));
    // SAFETY: both texts are null terminated and the length is that of the data.
    check(unsafe {
        RegSetKeyValueW(
            hive,
            key.as_ptr(),
            value.as_ptr(),
            kind,
            data.as_ptr().cast(),
            data.len() as u32,
        )
    })
}

pub fn set_bytes(hive: HKEY, key: &str, value: &str, data: &[u8]) -> io::Result<()> {
    set(hive, key, value, REG_BINARY, data)
}

pub fn set_text(hive: HKEY, key: &str, value: &str, data: &str) -> io::Result<()> {
    let data: Vec<u8> = wide(data).into_iter().flat_map(u16::to_le_bytes).collect();
    set(hive, key, value, REG_SZ, &data)
}

pub fn set_number(hive: HKEY, key: &str, value: &str, data: u32) -> io::Result<()> {
    set(hive, key, value, REG_DWORD, &data.to_le_bytes())
}

/// Fine if it is not there.
pub fn delete_value(hive: HKEY, key: &str, value: &str) -> io::Result<()> {
    let (key, value) = (wide(key), wide(value));
    // SAFETY: both texts are null terminated.
    match unsafe { RegDeleteKeyValueW(hive, key.as_ptr(), value.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => check(result),
    }
}

/// Deletes a key that has no keys inside. Fine if it is not there.
pub fn delete_key(hive: HKEY, key: &str) -> io::Result<()> {
    let key = wide(key);
    // SAFETY: the text is null terminated.
    match unsafe { RegDeleteKeyW(hive, key.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => check(result),
    }
}

/// The names of the values in a key, or of the keys in it. Empty if it cannot be read.
fn names(hive: HKEY, key: &str, keys: bool) -> Vec<String> {
    let key = wide(key);
    let mut open: HKEY = std::ptr::null_mut();
    // SAFETY: the text is null terminated and the handle is closed below.
    if unsafe { RegOpenKeyExW(hive, key.as_ptr(), 0, KEY_READ, &mut open) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut list = Vec::new();
    // Windows allows names of up to 16383 letters.
    let mut name = vec![0u16; 16_384];
    for index in 0.. {
        let mut len = name.len() as u32;
        let at = name.as_mut_ptr();
        // SAFETY: open key; name and len describe the same buffer; the rest may be null.
        let result = unsafe {
            if keys {
                RegEnumKeyExW(
                    open,
                    index,
                    at,
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            } else {
                RegEnumValueW(
                    open,
                    index,
                    at,
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            }
        };
        if result != ERROR_SUCCESS {
            break;
        }
        list.push(String::from_utf16_lossy(&name[..len as usize]));
    }
    // SAFETY: opened above and not used again.
    unsafe { RegCloseKey(open) };
    list
}

pub fn value_names(hive: HKEY, key: &str) -> Vec<String> {
    names(hive, key, false)
}

/// Every value of a key that holds plain bytes.
pub fn binaries(hive: HKEY, key: &str) -> Vec<(String, Vec<u8>)> {
    let names = value_names(hive, key).into_iter();
    names
        .filter_map(|name| {
            let data = bytes(hive, key, &name).ok()??;
            Some((name, data))
        })
        .collect()
}

pub fn key_names(hive: HKEY, key: &str) -> Vec<String> {
    names(hive, key, true)
}
