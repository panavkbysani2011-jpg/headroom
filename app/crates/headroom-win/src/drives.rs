use serde::Deserialize;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    os::windows::fs::OpenOptionsExt,
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_NO_BUFFERING;
use wmi::WMIConnection;

#[derive(Debug)]
pub struct Drive {
    pub name: String,
    pub kind: &'static str,
    pub health: &'static str,
    pub bytes: u64,
}

#[derive(Deserialize)]
#[serde(rename = "MSFT_PhysicalDisk", rename_all = "PascalCase")]
struct Disk {
    friendly_name: String,
    media_type: u16,
    health_status: u16,
    size: u64,
}

/// Asks Windows for each drive's type and its own health verdict. Needs no admin.
/// WMI needs its own COM setup, so call this away from the screen thread.
pub fn drives() -> Result<Vec<Drive>, wmi::WMIError> {
    let connection = WMIConnection::with_namespace_path(r"ROOT\Microsoft\Windows\Storage")?;
    let disks: Vec<Disk> = connection.query()?;
    Ok(disks
        .into_iter()
        .map(|disk| Drive {
            name: disk.friendly_name,
            kind: match disk.media_type {
                3 => "hard disk",
                4 => "SSD",
                _ => "unknown type",
            },
            health: match disk.health_status {
                0 => "healthy",
                1 => "warning",
                2 => "unhealthy",
                _ => "unknown",
            },
            bytes: disk.size,
        })
        .collect())
}

/// Milliseconds one small read from the Windows drive takes, on average. It reads parts of our own program file,
/// past what Windows keeps in memory. Reading wears nothing.
pub fn drive_time(time: Duration) -> Option<f64> {
    const PIECE: usize = 4096;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(std::env::current_exe().ok()?)
        .ok()?;
    let pieces = file.metadata().ok()?.len() / PIECE as u64;
    // Such reads need memory and places in steps of 4096 bytes.
    let mut space = vec![0u8; 2 * PIECE];
    let start = space.as_ptr().align_offset(PIECE);
    let (begin, mut count, mut place) = (Instant::now(), 0u32, 7u64);
    while begin.elapsed() < time && count < 400 {
        place = place
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let at = (place >> 33) % pieces.checked_sub(1)?.max(1) * PIECE as u64;
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut space[start..start + PIECE]).ok()?;
        count += 1;
    }
    Some(begin.elapsed().as_secs_f64() * 1000.0 / f64::from(count.max(1)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::drive_time;
    #[test]
    fn at_least_one_drive_is_reported() -> Result<(), wmi::WMIError> {
        let drives = super::drives()?;
        for d in &drives {
            println!(
                "{} | {} | {} | {} GB",
                d.name,
                d.kind,
                d.health,
                d.bytes >> 30
            );
        }
        assert!(!drives.is_empty());
        Ok(())
    }

    #[test]
    fn a_small_read_is_timed() {
        let time = drive_time(Duration::from_millis(300)).expect("read");
        println!("one small read: {time:.2} ms");
        assert!(time > 0.0 && time < 2_000.0);
    }
}
