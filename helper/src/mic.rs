//! The microphone: `pw-record` on Linux, the system's sound API elsewhere.

use crate::{Blocks, fail};

#[cfg(target_os = "linux")]
pub struct Microphone(std::sync::Mutex<Option<std::process::Child>>);

#[cfg(target_os = "linux")]
impl Microphone {
    pub const fn new() -> Microphone {
        Microphone(std::sync::Mutex::new(None))
    }

    pub fn start(&self, blocks: Blocks) {
        use std::process::{Command, Stdio};
        let mut child = Command::new("pw-record")
            .args(["--rate", "16000", "--channels", "1", "--format", "f32", "--latency", "50ms", "--media-role", "Communication", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|e| fail(format!("The microphone could not be opened: {e}")));
        let out = child.stdout.take().unwrap();
        *self.0.lock().unwrap() = Some(child);
        std::thread::spawn(move || blocks.read(out));
    }

    pub fn stop(&self) {
        if let Some(mut child) = self.0.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The stream lives on its own thread until the process ends, which follows right after `stop`.
#[cfg(not(target_os = "linux"))]
pub struct Microphone;

#[cfg(not(target_os = "linux"))]
impl Microphone {
    pub const fn new() -> Microphone {
        Microphone
    }

    pub fn start(&self, blocks: Blocks) {
        std::thread::spawn(move || record(blocks).unwrap_or_else(|e| fail(format!("The microphone could not be opened: {e}"))));
    }

    pub fn stop(&self) {}
}

#[cfg(not(target_os = "linux"))]
fn record(mut blocks: Blocks) -> Result<(), String> {
    use cpal::SampleFormat;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let device = cpal::default_host().default_input_device().ok_or("no microphone was found")?;
    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let mut resampler = crate::resample::Resampler::new(config.sample_rate(), tinyasr::SAMPLE_RATE);
    let (tx, rx) = std::sync::mpsc::channel();
    let format = config.sample_format();
    let config = config.config();
    let stream = match format {
        SampleFormat::F32 => open::<f32>(&device, config, tx),
        SampleFormat::I16 => open::<i16>(&device, config, tx),
        SampleFormat::U16 => open::<u16>(&device, config, tx),
        SampleFormat::I32 => open::<i32>(&device, config, tx),
        other => return Err(format!("its format, {other}, is not supported")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    // ends when the stream fails and drops its sender
    for x in rx {
        blocks.push(&resampler.push(&x));
    }
    drop(stream);
    blocks.end();
    Ok(())
}

/// Sends mono audio at the device's own rate.
#[cfg(not(target_os = "linux"))]
fn open<T>(device: &cpal::Device, config: cpal::StreamConfig, tx: std::sync::mpsc::Sender<Vec<f32>>) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::Sample;
    use cpal::traits::DeviceTrait;

    let channels = config.channels as usize;
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mono = data.chunks_exact(channels).map(|f| f.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32).collect();
                let _ = tx.send(mono);
            },
            |e| {
                if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated) {
                    fail(format!("The microphone stopped: {e}"));
                }
            },
            None,
        )
        .map_err(|e| e.to_string())
}
