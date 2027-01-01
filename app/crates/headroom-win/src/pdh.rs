//! Windows' performance counters, asked by their English names so any Windows language works.

use crate::system::wide;
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};

const PDH_MORE_DATA: u32 = 0x8000_07D2;
/// Windows' PDH_FMT_NOCAP100, which windows-sys does not have.
const NOT_CUT: u32 = 0x8000;
/// Without the second flag a program that uses four cores would be cut to one.
const FORMAT: u32 = PDH_FMT_DOUBLE | NOT_CUT;

pub type Counter = PDH_HCOUNTER;

pub struct Query(PDH_HQUERY);

impl Query {
    pub fn open() -> Option<Self> {
        let mut query = std::ptr::null_mut();
        // SAFETY: writes one handle; no data source and no user data.
        (unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } == 0).then_some(Query(query))
    }

    /// None if this Windows has no such counter.
    pub fn add(&self, path: &str) -> Option<Counter> {
        let path = wide(path);
        let mut counter = std::ptr::null_mut();
        // SAFETY: open query, null terminated path, one handle written.
        (unsafe { PdhAddEnglishCounterW(self.0, path.as_ptr(), 0, &mut counter) } == 0)
            .then_some(counter)
    }

    pub fn collect(&self) {
        // SAFETY: open query. A failure shows up as missing values below.
        unsafe { PdhCollectQueryData(self.0) };
    }

    pub fn one(&self, counter: Option<Counter>) -> Option<f64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: a counter of the open query; the type pointer may be null.
        let result = unsafe {
            PdhGetFormattedCounterValue(counter?, FORMAT, std::ptr::null_mut(), &mut value)
        };
        // SAFETY: PDH_FMT_DOUBLE fills the double member.
        (result == 0 && value.CStatus <= 1).then_some(unsafe { value.Anonymous.doubleValue })
    }

    pub fn many(&self, counter: Option<Counter>) -> Vec<(String, f64)> {
        let Some(counter) = counter else {
            return Vec::new();
        };
        let (mut size, mut count) = (0u32, 0u32);
        // SAFETY: a null buffer with size 0 only asks for the needed size.
        let asked = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                FORMAT,
                &mut size,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if asked != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // u64 elements give the 8 byte alignment that the items need.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: the buffer has at least `size` bytes and is aligned.
        if unsafe { PdhGetFormattedCounterArrayW(counter, FORMAT, &mut size, &mut count, items) }
            != 0
        {
            return Vec::new();
        }
        (0..count as usize)
            .filter_map(|i| {
                // SAFETY: Windows wrote `count` items; names point into the same buffer, null terminated.
                unsafe {
                    let item = &*items.add(i);
                    if item.FmtValue.CStatus > 1 {
                        return None;
                    }
                    let length = (0..512).take_while(|n| *item.szName.add(*n) != 0).count();
                    let name = std::slice::from_raw_parts(item.szName, length);
                    Some((
                        String::from_utf16_lossy(name),
                        item.FmtValue.Anonymous.doubleValue,
                    ))
                }
            })
            .collect()
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: closes the query opened in `open`, once.
        unsafe { PdhCloseQuery(self.0) };
    }
}
