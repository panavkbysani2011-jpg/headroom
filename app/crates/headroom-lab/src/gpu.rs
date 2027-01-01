//! Work for the graphics part of the laptop: a load, and a small piece to time.

use std::{
    os::windows::io::AsRawHandle,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows::{
    Win32::Graphics::{
        Direct3D::{D3D_DRIVER_TYPE_HARDWARE, Fxc::D3DCompile, ID3DBlob},
        Direct3D11::*,
        Dxgi::Common::DXGI_FORMAT_UNKNOWN,
    },
    core::{Interface, Result, s},
};
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_SCHEDULINGPRIORITYCLASS_BELOW_NORMAL, D3DKMT_SCHEDULINGPRIORITYCLASS_IDLE,
    D3DKMTSetProcessSchedulingPriorityClass,
};

const PROGRAM: &str = "RWStructuredBuffer<float> o : register(u0);
[numthreads(64,1,1)] void main(uint3 id : SV_DispatchThreadID) {
  float x = o[id.x]; [loop] for (uint i = 0; i < 4000; i++) x = sin(x * 1.1f + i); o[id.x] = x; }";

pub struct Gpu {
    context: ID3D11DeviceContext,
    done: ID3D11Query,
}

impl Gpu {
    pub fn start() -> Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: Windows writes the objects it makes; the texts and sizes are right and live long enough.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let none = windows::core::Error::empty;
            let (device, context) = (device.ok_or_else(none)?, context.ok_or_else(none)?);
            let mut code: Option<ID3DBlob> = None;
            D3DCompile(
                PROGRAM.as_ptr().cast(),
                PROGRAM.len(),
                None,
                None,
                None,
                s!("main"),
                s!("cs_5_0"),
                0,
                0,
                &mut code,
                None,
            )?;
            let code = code.ok_or_else(none)?;
            let bytes = std::slice::from_raw_parts(
                code.GetBufferPointer().cast::<u8>(),
                code.GetBufferSize(),
            );
            let mut shader = None;
            device.CreateComputeShader(bytes, None, Some(&mut shader))?;
            let (count, size) = (65_536u32, 4u32);
            let mut buffer = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: count * size,
                    BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
                    MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
                    StructureByteStride: size,
                    ..Default::default()
                },
                None,
                Some(&mut buffer),
            )?;
            let mut view = None;
            device.CreateUnorderedAccessView(
                &buffer.ok_or_else(none)?.cast::<ID3D11Resource>()?,
                Some(&D3D11_UNORDERED_ACCESS_VIEW_DESC {
                    Format: DXGI_FORMAT_UNKNOWN,
                    ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Buffer: D3D11_BUFFER_UAV {
                            NumElements: count,
                            ..Default::default()
                        },
                    },
                }),
                Some(&mut view),
            )?;
            context.CSSetShader(&shader.ok_or_else(none)?, None);
            context.CSSetUnorderedAccessViews(0, 1, Some(&view), None);
            let mut done = None;
            let ask = D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            };
            device.CreateQuery(&ask, Some(&mut done))?;
            Ok(Gpu {
                context,
                done: done.ok_or_else(none)?,
            })
        }
    }

    /// Gives the graphics part some work and waits until it is done.
    pub fn work(&self, groups: u32, pieces: u32) -> Duration {
        let begun = Instant::now();
        // SAFETY: objects of our own, used on one thread only.
        unsafe {
            for _ in 0..pieces {
                self.context.Dispatch(groups, 1, 1);
            }
            self.context.End(&self.done);
            self.context.Flush();
            while begun.elapsed() < Duration::from_secs(5)
                && self.context.GetData(&self.done, None, 0, 0).is_err()
            {
                std::thread::yield_now();
            }
            // S_FALSE is no error for this crate, so the answer itself has to be asked for.
            let mut ready = 0i32;
            while ready == 0 && begun.elapsed() < Duration::from_secs(5) {
                let _ = self
                    .context
                    .GetData(&self.done, Some((&raw mut ready).cast()), 4, 0);
                std::thread::yield_now();
            }
        }
        begun.elapsed()
    }
}

/// `groups` says how large one piece is, `pause` how long it rests between them, in milliseconds.
pub fn hog(groups: u32, pause: u64) {
    let Ok(gpu) = Gpu::start() else { return };
    loop {
        gpu.work(groups.max(1), 4);
        if pause > 0 {
            std::thread::sleep(Duration::from_millis(pause));
        }
    }
}

fn typical(gpu: &Gpu) -> (f64, f64) {
    let mut times: Vec<f64> = (0..60)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(10));
            gpu.work(8, 1).as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    (times[30], times[57])
}

/// Is drawing slower while another program fills the graphics part, and does a lower turn for it help?
pub fn test() {
    let gpu = match Gpu::start() {
        Ok(gpu) => gpu,
        Err(error) => return println!("no graphics: {error}"),
    };
    println!("idle              {:?} ms", typical(&gpu));
    let Ok(own) = std::env::current_exe() else {
        return;
    };
    for size in ["64", "1500", "3000"] {
        let Ok(mut hog) = Command::new(&own)
            .args(["gpuhog", size])
            .stdin(Stdio::null())
            .spawn()
        else {
            return;
        };
        std::thread::sleep(Duration::from_millis(1500));
        println!("load {size:<4}         {:?} ms", typical(&gpu));
        for (name, class) in [
            ("below normal", D3DKMT_SCHEDULINGPRIORITYCLASS_BELOW_NORMAL),
            ("idle turn", D3DKMT_SCHEDULINGPRIORITYCLASS_IDLE),
        ] {
            // SAFETY: a program this one started itself, whose handle is open.
            let answer =
                unsafe { D3DKMTSetProcessSchedulingPriorityClass(hog.as_raw_handle(), class) };
            std::thread::sleep(Duration::from_millis(300));
            println!(
                "  {name:<14}  {:?} ms  (Windows said {answer:#x})",
                typical(&gpu)
            );
        }
        let _ = hog.kill();
        let _ = hog.wait();
        std::thread::sleep(Duration::from_millis(500));
    }
}
