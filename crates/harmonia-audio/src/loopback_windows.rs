//! Windows WASAPI loopback capture (system mix of the default render device).
//!
//! The capture thread initializes COM, opens the default output endpoint in
//! shared loopback mode, converts packets to mono `f32`, runs the analyser and
//! emits frames at ~30 fps. It never writes audio to disk.

use crate::{Analyzer, AnalyzerConfig, AudioError, SpectrumFrame};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use windows::core::HRESULT;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

use super::LoopbackHandle;

const POLL_INTERVAL: Duration = Duration::from_millis(6);
const FRAME_INTERVAL: Duration = Duration::from_millis(33);
const SILENCE_AFTER: Duration = Duration::from_millis(80);
/// 100 ms shared-mode loopback buffer, in 100 ns units.
const BUFFER_DURATION_100NS: i64 = 1_000_000;
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const MAX_CHANNELS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SampleFormat {
    Float32,
    Int16,
    Int24,
    Int32,
}

impl SampleFormat {
    fn bytes(self) -> usize {
        match self {
            SampleFormat::Float32 | SampleFormat::Int32 => 4,
            SampleFormat::Int16 => 2,
            SampleFormat::Int24 => 3,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct MixInfo {
    sample_rate: u32,
    channels: usize,
    block_align: usize,
    format: SampleFormat,
}

/// Owns the COM apartment initialized for the capture thread.
struct ComGuard {
    uninitialize: bool,
}

impl ComGuard {
    fn init() -> Result<Self, AudioError> {
        // SAFETY: `CoInitializeEx` has no pointer preconditions when reserved is null.
        let hr: HRESULT = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self {
                uninitialize: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            // COM is already initialized on this thread with a different model.
            // That is fine for WASAPI; we must not call CoUninitialize.
            Ok(Self {
                uninitialize: false,
            })
        } else {
            Err(AudioError::DeviceError(format!(
                "COM initialization failed ({hr:?})"
            )))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: balances the successful CoInitializeEx in `init`.
            unsafe { CoUninitialize() };
        }
    }
}

/// Frees the mix-format block allocated by `IAudioClient::GetMixFormat`.
struct MixFormatGuard(*mut WAVEFORMATEX);

impl Drop for MixFormatGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: CoTaskMemFree releases memory returned by GetMixFormat.
            unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
        }
    }
}

pub(super) fn start(
    config: AnalyzerConfig,
    mut on_frame: impl FnMut(SpectrumFrame) + Send + 'static,
) -> Result<LoopbackHandle, AudioError> {
    config.validate()?;

    let stop = Arc::new(AtomicBool::new(false));
    let running = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_running = Arc::clone(&running);
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), AudioError>>(1);
    let ready_for_error = ready_tx.clone();

    let join = thread::Builder::new()
        .name("harmonia-loopback".to_string())
        .spawn(move || {
            let mut callback = |frame: SpectrumFrame| on_frame(frame);
            match run_capture(config, &thread_stop, &thread_running, &ready_tx, &mut callback) {
                Ok(()) => {}
                Err(error) => {
                    // If initialization failed, the starter is still waiting
                    // for the readiness message; report the error there.
                    if ready_for_error.try_send(Err(error.clone())).is_ok() {
                        // Reported to start(); nothing more to log.
                    } else {
                        tracing::warn!(%error, "WASAPI loopback capture stopped");
                    }
                }
            }
            thread_running.store(false, Ordering::SeqCst);
        })
        .map_err(|error| AudioError::ThreadStart(error.to_string()))?;

    match ready_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => Ok(LoopbackHandle::new(stop, running, join)),
        Ok(Err(error)) => {
            let _ = join.join();
            Err(error)
        }
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            let _ = join.join();
            Err(AudioError::ThreadStopped)
        }
    }
}

fn run_capture(
    config: AnalyzerConfig,
    stop: &AtomicBool,
    running: &AtomicBool,
    ready: &SyncSender<Result<(), AudioError>>,
    on_frame: &mut dyn FnMut(SpectrumFrame),
) -> Result<(), AudioError> {
    let _com = ComGuard::init()?;

    // SAFETY: COM is initialized for this thread. All calls below use valid
    // interfaces obtained from the audio endpoint; buffers are copied before
    // `ReleaseBuffer` returns them to WASAPI.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|error| {
                AudioError::DeviceError(format!("cannot create audio device enumerator: {error}"))
            })?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|error| {
                // HRESULT_FROM_WIN32(ERROR_NOT_FOUND) = 0x80070490: no active
                // render endpoint exists (no speakers, all disabled, ...).
                if error.code() == HRESULT::from_win32(0x490) {
                    AudioError::NoOutputDevice
                } else {
                    AudioError::DeviceError(format!("cannot open default output device: {error}"))
                }
            })?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|error| {
            AudioError::DeviceError(format!("cannot activate audio client: {error}"))
        })?;

        let raw_format = client.GetMixFormat().map_err(|error| {
            AudioError::DeviceError(format!("cannot read output mix format: {error}"))
        })?;
        let format_guard = MixFormatGuard(raw_format);
        let info = parse_mix_format(format_guard.0)?;

        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                BUFFER_DURATION_100NS,
                0,
                format_guard.0,
                None,
            )
            .map_err(|error| {
                AudioError::DeviceError(format!("cannot initialize loopback capture: {error}"))
            })?;
        let capture: IAudioCaptureClient = client.GetService().map_err(|error| {
            AudioError::DeviceError(format!("cannot obtain capture service: {error}"))
        })?;

        let mut analyzer = Analyzer::new(config)
            .map_err(|error| AudioError::DeviceError(format!("analyzer setup failed: {error}")))?;

        client.Start().map_err(|error| {
            AudioError::DeviceError(format!("cannot start loopback capture: {error}"))
        })?;

        running.store(true, Ordering::SeqCst);
        if ready.send(Ok(())).is_err() {
            let _ = client.Stop();
            return Ok(());
        }
        tracing::debug!(
            sample_rate = info.sample_rate,
            channels = info.channels,
            format = ?info.format,
            "WASAPI loopback capture started"
        );

        let mut mono: Vec<f32> = Vec::with_capacity(8192);
        let silence_len = ((info.sample_rate as usize * 34) / 1000).max(256);
        let silence = vec![0.0f32; silence_len];
        let mut last_packet_at = Instant::now();
        let mut last_emit = Instant::now() - FRAME_INTERVAL;
        let mut last_frame: Option<SpectrumFrame> = None;
        let mut failure: Option<AudioError> = None;

        while !stop.load(Ordering::Relaxed) {
            let mut produced_audio = false;

            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let packet_frames = match capture.GetNextPacketSize() {
                    Ok(frames) => frames,
                    Err(error) => {
                        failure = Some(AudioError::DeviceError(format!(
                            "loopback queue query failed: {error}"
                        )));
                        break;
                    }
                };
                if packet_frames == 0 {
                    break;
                }

                let mut data: *mut u8 = ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                if let Err(error) =
                    capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                {
                    failure = Some(AudioError::DeviceError(format!(
                        "loopback buffer read failed: {error}"
                    )));
                    break;
                }

                let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                if frames > 0 {
                    if silent || data.is_null() {
                        mono.clear();
                        mono.resize(frames as usize, 0.0);
                    } else {
                        decode_packet(data, frames as usize, &info, &mut mono);
                    }
                } else {
                    mono.clear();
                }

                if let Err(error) = capture.ReleaseBuffer(frames) {
                    failure = Some(AudioError::DeviceError(format!(
                        "loopback buffer release failed: {error}"
                    )));
                    break;
                }

                if !mono.is_empty() {
                    last_frame = Some(analyzer.process(&mono, info.sample_rate));
                    last_packet_at = Instant::now();
                    produced_audio = true;
                    // Bound the work done per wake-up while still draining
                    // quickly enough that the 100 ms buffer never overflows.
                    if last_emit.elapsed() >= FRAME_INTERVAL {
                        break;
                    }
                }
            }

            if failure.is_some() {
                break;
            }

            if last_emit.elapsed() >= FRAME_INTERVAL {
                if !produced_audio && last_packet_at.elapsed() >= SILENCE_AFTER {
                    // WASAPI loopback often stops delivering packets when
                    // nothing is rendering. Feed zeros so the visualiser decays
                    // in real time instead of freezing on the last frame.
                    last_frame = Some(analyzer.process(&silence, info.sample_rate));
                }
                if let Some(frame) = &last_frame {
                    on_frame(frame.clone());
                    last_emit = Instant::now();
                }
            }

            thread::sleep(POLL_INTERVAL);
        }

        let _ = client.Stop();
        tracing::debug!("WASAPI loopback capture stopped");

        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

/// Read the format tag and layout from a `WAVEFORMATEX`/`WAVEFORMATEXTENSIBLE`.
///
/// # Safety
/// `format` must point to a valid mix-format block returned by WASAPI.
unsafe fn parse_mix_format(format: *const WAVEFORMATEX) -> Result<MixInfo, AudioError> {
    if format.is_null() {
        return Err(AudioError::DeviceError(
            "output mix format was null".to_string(),
        ));
    }
    let raw = &*format;
    let mut format_code = raw.wFormatTag as u32;

    if raw.wFormatTag == WAVE_FORMAT_EXTENSIBLE {
        // WAVEFORMATEXTENSIBLE: WAVEFORMATEX (18 bytes) + wValidBitsPerSample
        // (2) + dwChannelMask (4) + SubFormat GUID (16). The first four bytes
        // of the GUID hold the format tag on little-endian Windows.
        if raw.cbSize < 22 {
            return Err(AudioError::DeviceError(
                "extensible mix format is truncated".to_string(),
            ));
        }
        let base = format as *const u8;
        format_code = ptr::read_unaligned(base.add(24) as *const u32);
    }

    let bits = raw.wBitsPerSample;
    let sample_format = match (format_code, bits) {
        (code, 32) if code == WAVE_FORMAT_IEEE_FLOAT as u32 => SampleFormat::Float32,
        (code, 16) if code == WAVE_FORMAT_PCM as u32 => SampleFormat::Int16,
        (code, 24) if code == WAVE_FORMAT_PCM as u32 => SampleFormat::Int24,
        (code, 32) if code == WAVE_FORMAT_PCM as u32 => SampleFormat::Int32,
        _ => {
            return Err(AudioError::DeviceError(format!(
                "unsupported output mix format (tag {format_code:#x}, {bits} bits)"
            )));
        }
    };

    let channels = raw.nChannels as usize;
    if channels == 0 || channels > MAX_CHANNELS {
        return Err(AudioError::DeviceError(format!(
            "unsupported output channel count: {channels}"
        )));
    }
    let bytes = sample_format.bytes();
    let block_align = raw.nBlockAlign as usize;
    if block_align < channels * bytes {
        return Err(AudioError::DeviceError(format!(
            "invalid mix block alignment: {block_align} bytes for {channels} channels"
        )));
    }
    let sample_rate = raw.nSamplesPerSec;
    if !(8_000..=192_000).contains(&sample_rate) {
        return Err(AudioError::DeviceError(format!(
            "unsupported output sample rate: {sample_rate} Hz"
        )));
    }

    Ok(MixInfo {
        sample_rate,
        channels,
        block_align,
        format: sample_format,
    })
}

/// Convert interleaved device audio to mono `f32` samples.
fn decode_packet(data: *const u8, frames: usize, info: &MixInfo, mono: &mut Vec<f32>) {
    mono.clear();
    if frames == 0 {
        return;
    }
    mono.reserve(frames);
    let inv_channels = 1.0f32 / info.channels as f32;

    // SAFETY: WASAPI guarantees `frames * block_align` readable bytes at
    // `data` until ReleaseBuffer. `block_align >= channels * bytes` was
    // validated in parse_mix_format.
    unsafe {
        for frame in 0..frames {
            let frame_ptr = data.add(frame * info.block_align);
            let mut sum = 0.0f32;
            for channel in 0..info.channels {
                let sample_ptr = frame_ptr.add(channel * info.format.bytes());
                sum += read_sample(sample_ptr, info.format);
            }
            let value = sum * inv_channels;
            mono.push(if value.is_finite() {
                value.clamp(-4.0, 4.0)
            } else {
                0.0
            });
        }
    }
}

/// # Safety
/// `ptr` must point to a readable sample in the given format.
unsafe fn read_sample(ptr: *const u8, format: SampleFormat) -> f32 {
    match format {
        SampleFormat::Float32 => {
            let value = ptr::read_unaligned(ptr as *const f32);
            if value.is_finite() {
                value.clamp(-2.0, 2.0)
            } else {
                0.0
            }
        }
        SampleFormat::Int16 => ptr::read_unaligned(ptr as *const i16) as f32 / 32_768.0,
        SampleFormat::Int24 => {
            let b0 = *ptr as i32;
            let b1 = *ptr.add(1) as i32;
            let b2 = *ptr.add(2) as i32;
            let raw = b0 | (b1 << 8) | (b2 << 16);
            let signed = (raw << 8) >> 8; // sign-extend 24 bits
            signed as f32 / 8_388_608.0
        }
        SampleFormat::Int32 => ptr::read_unaligned(ptr as *const i32) as f32 / 2_147_483_648.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_format(tag: u16, bits: u16, channels: u16, rate: u32) -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: tag,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * (bits as u32 / 8) * channels as u32,
            nBlockAlign: (bits / 8) * channels,
            wBitsPerSample: bits,
            cbSize: 0,
        }
    }

    #[test]
    fn parses_float_and_pcm_mix_formats() {
        let float_fmt = base_format(WAVE_FORMAT_IEEE_FLOAT, 32, 2, 48_000);
        let info = unsafe { parse_mix_format(&float_fmt) }.unwrap();
        assert_eq!(info.format, SampleFormat::Float32);
        assert_eq!(info.channels, 2);
        assert_eq!(info.block_align, 8);
        assert_eq!(info.sample_rate, 48_000);

        let pcm16 = base_format(WAVE_FORMAT_PCM, 16, 2, 44_100);
        let info = unsafe { parse_mix_format(&pcm16) }.unwrap();
        assert_eq!(info.format, SampleFormat::Int16);
        assert_eq!(info.block_align, 4);

        let pcm24 = base_format(WAVE_FORMAT_PCM, 24, 1, 96_000);
        assert_eq!(unsafe { parse_mix_format(&pcm24) }.unwrap().format, SampleFormat::Int24);

        let pcm32 = base_format(WAVE_FORMAT_PCM, 32, 2, 48_000);
        assert_eq!(unsafe { parse_mix_format(&pcm32) }.unwrap().format, SampleFormat::Int32);
    }

    #[test]
    fn rejects_unknown_mix_format() {
        let unsupported = base_format(0x0055, 16, 2, 48_000); // MP3 tag, not a mix format
        assert!(unsafe { parse_mix_format(&unsupported) }.is_err());

        let mut no_channels = base_format(WAVE_FORMAT_PCM, 16, 0, 48_000);
        no_channels.nBlockAlign = 0;
        assert!(unsafe { parse_mix_format(&no_channels) }.is_err());

        let bad_rate = base_format(WAVE_FORMAT_PCM, 16, 2, 0);
        assert!(unsafe { parse_mix_format(&bad_rate) }.is_err());

        assert!(unsafe { parse_mix_format(ptr::null()) }.is_err());
    }

    #[test]
    fn decodes_float_stereo_to_mono() {
        let samples: [f32; 4] = [1.0, -1.0, 0.5, 0.5];
        let info = MixInfo {
            sample_rate: 48_000,
            channels: 2,
            block_align: 8,
            format: SampleFormat::Float32,
        };
        let mut mono = Vec::new();
        decode_packet(samples.as_ptr() as *const u8, 2, &info, &mut mono);
        assert_eq!(mono, vec![0.0, 0.5]);
    }

    #[test]
    fn decodes_pcm16_and_pcm24() {
        let pcm16: [i16; 4] = [16_384, 16_384, -16_384, -16_384];
        let info16 = MixInfo {
            sample_rate: 44_100,
            channels: 2,
            block_align: 4,
            format: SampleFormat::Int16,
        };
        let mut mono = Vec::new();
        decode_packet(pcm16.as_ptr() as *const u8, 2, &info16, &mut mono);
        assert!((mono[0] - 0.5).abs() < 1e-4);
        assert!((mono[1] + 0.5).abs() < 1e-4);

        // 24-bit stereo frames: +0.5 then -0.5 (0x400000 and 0xC00000 LE).
        let bytes: [u8; 12] = [
            0x00, 0x00, 0x40, 0x00, 0x00, 0x40, // L +0.5, R +0.5
            0x00, 0x00, 0xC0, 0x00, 0x00, 0xC0, // L -0.5, R -0.5
        ];
        let info24 = MixInfo {
            sample_rate: 48_000,
            channels: 2,
            block_align: 6,
            format: SampleFormat::Int24,
        };
        decode_packet(bytes.as_ptr(), 2, &info24, &mut mono);
        assert!((mono[0] - 0.5).abs() < 1e-4, "mono={mono:?}");
        assert!((mono[1] + 0.5).abs() < 1e-4, "mono={mono:?}");
    }

    #[test]
    fn decodes_pcm32_and_clamps_bad_floats() {
        let pcm32: [i32; 2] = [i32::MAX / 2, i32::MIN / 2];
        let info = MixInfo {
            sample_rate: 48_000,
            channels: 1,
            block_align: 4,
            format: SampleFormat::Int32,
        };
        let mut mono = Vec::new();
        decode_packet(pcm32.as_ptr() as *const u8, 2, &info, &mut mono);
        assert!((mono[0] - 0.5).abs() < 1e-4);
        assert!((mono[1] + 0.5).abs() < 1e-4);

        let weird: [f32; 2] = [f32::NAN, f32::INFINITY];
        let info_f = MixInfo {
            sample_rate: 48_000,
            channels: 1,
            block_align: 4,
            format: SampleFormat::Float32,
        };
        decode_packet(weird.as_ptr() as *const u8, 2, &info_f, &mut mono);
        // Non-finite device values are treated as silence, not passed on.
        assert_eq!(mono, vec![0.0, 0.0]);
    }
}
