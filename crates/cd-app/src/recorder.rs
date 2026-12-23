//! Records the default microphone to a mono 16-bit WAV file, written as the visit goes on.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, SampleFormat, SizedSample};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Enough for speech, at a third of the usual size.
const SPEECH_RATE: u32 = 16_000;

struct Shared {
    writer: Option<hound::WavWriter<BufWriter<File>>>,
    rate: u32,
    /// Input samples averaged into one.
    group: u32,
    sum: f32,
    count: u32,
    samples: u32,
    peak: f32,
    error: Option<String>,
}

pub struct Recorder {
    stream: cpal::Stream,
    shared: Arc<Mutex<Shared>>,
    pub path: PathBuf,
}

impl Recorder {
    pub fn start(folder: &Path, user_num: i64, pat_num: i64) -> Result<Recorder, String> {
        let device = cpal::default_host().default_input_device().ok_or("No microphone was found.")?;
        let config = device.default_input_config().map_err(|e| format!("The microphone could not be used: {e}"))?;
        let (path, file) = cd_core::recordings::create(folder, user_num, pat_num).map_err(|e| format!("The recording could not be created: {e}"))?;
        let result = Self::open(&device, config, file, path.clone());
        if result.is_err() {
            let _ = std::fs::remove_file(&path);
        }
        result
    }

    fn open(device: &cpal::Device, config: cpal::SupportedStreamConfig, file: File, path: PathBuf) -> Result<Recorder, String> {
        let input_rate = config.sample_rate();
        let step = if input_rate % SPEECH_RATE == 0 { input_rate / SPEECH_RATE } else { 1 };
        let rate = input_rate / step;
        let spec = hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let writer = hound::WavWriter::new(BufWriter::new(file), spec).map_err(|e| e.to_string())?;
        let shared = Arc::new(Mutex::new(Shared {
            writer: Some(writer),
            rate,
            group: step * config.channels() as u32,
            sum: 0.0,
            count: 0,
            samples: 0,
            peak: 0.0,
            error: None,
        }));
        let stream = match config.sample_format() {
            SampleFormat::F32 => build::<f32>(device, config, &shared),
            SampleFormat::I16 => build::<i16>(device, config, &shared),
            SampleFormat::I32 => build::<i32>(device, config, &shared),
            SampleFormat::U8 => build::<u8>(device, config, &shared),
            other => return Err(format!("The microphone's sound format ({other}) is not supported.")),
        };
        let stream = stream.map_err(|e| format!("The microphone could not be used: {e}"))?;
        stream.play().map_err(|e| format!("The microphone could not be started: {e}"))?;
        Ok(Recorder { stream, shared, path })
    }

    pub fn elapsed(&self) -> Duration {
        let s = self.shared.lock().unwrap();
        Duration::from_secs_f64(s.samples as f64 / s.rate as f64)
    }
    /// Loudest sample since the last call, 0 to 1.
    pub fn take_level(&self) -> f32 {
        std::mem::take(&mut self.shared.lock().unwrap().peak)
    }
    /// Set when the recording ended by itself (microphone unplugged, disk full). What was recorded is kept.
    pub fn error(&self) -> Option<String> {
        self.shared.lock().unwrap().error.clone()
    }
    /// Completes the file.
    pub fn stop(self) -> Result<PathBuf, String> {
        drop(self.stream);
        let writer = self.shared.lock().unwrap().writer.take();
        writer.map_or(Ok(()), |w| w.finalize()).map_err(|e| format!("The recording could not be completed: {e}"))?;
        Ok(self.path)
    }
}

fn build<T: SizedSample>(device: &cpal::Device, config: cpal::SupportedStreamConfig, shared: &Arc<Mutex<Shared>>) -> Result<cpal::Stream, cpal::Error>
where
    f32: cpal::FromSample<T>,
{
    let (data, errors) = (shared.clone(), shared.clone());
    device.build_input_stream(
        config.into(),
        move |input: &[T], _: &_| data.lock().unwrap().add(input.iter().map(|x| x.to_sample::<f32>())),
        move |e: cpal::Error| {
            if !matches!(e.kind(), ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                errors.lock().unwrap().error = Some(format!("The microphone stopped: {e}"));
            }
        },
        None,
    )
}

impl Shared {
    fn add(&mut self, input: impl Iterator<Item = f32>) {
        let Some(writer) = &mut self.writer else { return };
        for x in input {
            self.sum += x;
            self.count += 1;
            if self.count < self.group {
                continue;
            }
            let value = (self.sum / self.group as f32).clamp(-1.0, 1.0);
            (self.sum, self.count) = (0.0, 0);
            self.peak = self.peak.max(value.abs());
            self.samples += 1;
            let mut result = writer.write_sample((value * i16::MAX as f32) as i16);
            // Also completes the header, so that the file can be played after a crash.
            if self.samples % self.rate == 0 {
                result = result.and_then(|_| writer.flush());
            }
            if let Err(e) = result {
                self.error = Some(format!("The recording could not be written: {e}"));
                return;
            }
        }
    }
}
