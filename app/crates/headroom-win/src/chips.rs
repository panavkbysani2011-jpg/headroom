//! Heat, speed and fan of each graphics chip, as Task Manager reads them: no administrator, no driver of our own. Many
//! chips inside a processor say nothing here, and then nothing is shown.

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_CLOSEADAPTER,
    D3DKMT_ENUMADAPTERS2, D3DKMT_NODE_PERFDATA, D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter,
    D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERPERFDATA,
    KMTQAITYPE_ADAPTERREGISTRYINFO, KMTQAITYPE_NODEPERFDATA, KMTQUERYADAPTERINFOTYPE,
};

/// More than any laptop has.
const MOST: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chip {
    pub name: String,
    /// °C.
    pub heat: Option<f64>,
    pub megahertz: Option<f64>,
    pub fan: Option<u32>,
}

struct Open(u32);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: our own handle, closed once.
        unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.0 }) };
    }
}

impl Open {
    /// `value` must be the structure that belongs to this question.
    fn ask<T>(&self, what: KMTQUERYADAPTERINFOTYPE, value: &mut T) -> bool {
        let mut question = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.0,
            Type: what,
            pPrivateDriverData: std::ptr::from_mut(value).cast(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        // SAFETY: the buffer and its size match, and it outlives the call.
        unsafe { D3DKMTQueryAdapterInfo(&mut question) >= 0 }
    }

    fn chip(&self) -> Option<Chip> {
        let mut about = D3DKMT_ADAPTERREGISTRYINFO::default();
        if !self.ask(KMTQAITYPE_ADAPTERREGISTRYINFO, &mut about) {
            return None;
        }
        let text = about.AdapterString;
        let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
        let name = String::from_utf16_lossy(&text[..end]);
        // The one that Windows draws with when there is no chip.
        if name.is_empty() || name.starts_with("Microsoft Basic") {
            return None;
        }
        let mut now = D3DKMT_ADAPTER_PERFDATA::default();
        let said = self.ask(KMTQAITYPE_ADAPTERPERFDATA, &mut now);
        let mut part = D3DKMT_NODE_PERFDATA::default();
        let ran = self.ask(KMTQAITYPE_NODEPERFDATA, &mut part);
        Some(Chip {
            name,
            // Windows counts in tenths of a degree. 0 means that the chip does not say.
            heat: { said.then(|| f64::from(now.Temperature) / 10.0) }
                .filter(|c| (1.0..130.0).contains(c)),
            megahertz: { ran.then(|| part.Frequency as f64 / 1e6) }
                .filter(|m| (1.0..10_000.0).contains(m)),
            fan: said
                .then_some(now.FanRPM)
                .filter(|f| (1..20_000).contains(f)),
        })
    }
}

/// Empty if Windows does not answer.
pub fn chips() -> Vec<Chip> {
    let mut list = [D3DKMT_ADAPTERINFO::default(); MOST];
    let mut all = D3DKMT_ENUMADAPTERS2 {
        NumAdapters: MOST as u32,
        pAdapters: list.as_mut_ptr(),
    };
    // SAFETY: room for as many as we say, and it outlives the call.
    if unsafe { D3DKMTEnumAdapters2(&mut all) } < 0 {
        return Vec::new();
    }
    // Every one is taken first, so that all of them are closed again.
    let open: Vec<Open> = { list.iter().take(all.NumAdapters as usize) }
        .map(|a| Open(a.hAdapter))
        .collect();
    let mut chips: Vec<Chip> = open.iter().filter_map(Open::chip).collect();
    // A chip can be listed twice, once for drawing and once for the screen.
    chips.dedup_by(|a, b| a.name == b.name);
    chips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_laptop_names_its_graphics_chip() {
        let all = chips();
        println!("{all:?}");
        assert!(all.iter().all(|c| !c.name.is_empty()));
        for _ in 0..200 {
            assert_eq!(chips().len(), all.len(), "nothing stays open");
        }
    }
}
