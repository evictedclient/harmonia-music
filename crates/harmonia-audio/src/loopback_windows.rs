//! Windows WASAPI process loopback capture.
//!
//! The capture thread initializes COM, activates a process-loopback client for
//! one process and its child processes (for Harmonia, Soloist), converts
//! packets to mono `f32`, runs the analyser and emits frames at ~30 fps. Audio
//! from other apps on the default output device is not captured. It never
//! writes audio to disk.

use crate::{Analyzer, AnalyzerConfig, AudioError, SpectrumFrame};
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{implement, HRESULT, IUnknown, Interface};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Media::Audio::{
    ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, IAgileObject, IAgileObject_Impl, COINIT_MULTITHREADED,
};
use windows::Win32::System::Variant::VT_BLOB;

use super::LoopbackHandle;

const POLL_INTERVAL: Duration = Duration::from_millis(6);
const FRAME_INTERVAL: Duration = Duration::from_millis(33);
const SILENCE_AFTER: Duration = Duration::from_millis(80);
const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(5);
const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const BYTES_PER_SAMPLE: usize = 2;

#[derive(Debug, Clone, Copy)]
struct MixInfo {
    sample_rate: u32,
    channels: usize,
    block_align: usize,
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

/// The activated client is only used on the capture thread after activation.
/// This wrapper lets the completion callback pass it through a channel.
struct SendAudioClient(IAudioClient);

// SAFETY: the client is consumed on the same thread that called
// `ActivateAudioInterfaceAsync`; the wrapper only crosses the callback channel.
unsafe impl Send for SendAudioClient {}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct ActivationHandler {
    tx: Mutex<Option<SyncSender<Result<SendAudioClient, AudioError>>>>,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationHandler_Impl {
    fn ActivateCompleted(
        &self,
        activate_operation: Option<&IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let result = activation_result(activate_operation);
        if let Ok(mut tx) = self.tx.lock() {
            if let Some(tx) = tx.take() {
                let _ = tx.send(result);
            }
        }
        Ok(())
    }
}

impl IAgileObject_Impl for ActivationHandler_Impl {}

fn activation_result(
    activate_operation: Option<&IActivateAudioInterfaceAsyncOperation>,
) -> Result<SendAudioClient, AudioError> {
    let Some(operation) = activate_operation else {
        return Err(AudioError::DeviceError(
            "process loopback activation returned no operation".into(),
        ));
    };
    let mut activation_result = HRESULT(0);
    let mut activated: Option<IUnknown> = None;
    // SAFETY: `operation` is the activation operation passed by WASAPI.
    unsafe { operation.GetActivateResult(&mut activation_result, &mut activated) }.map_err(
        |error| {
            AudioError::DeviceError(format!(
                "process loopback activation result failed: {error}"
            ))
        },
    )?;
    activation_result
        .ok()
        .map_err(|error| AudioError::DeviceError(format!("process loopback activation failed: {error}")))?;
    let activated = activated.ok_or_else(|| {
        AudioError::DeviceError("process loopback activation returned no audio client".into())
    })?;
    let client: IAudioClient = activated.cast().map_err(|error| {
        AudioError::DeviceError(format!(
            "activated interface is not an audio client: {error}"
        ))
    })?;
    Ok(SendAudioClient(client))
}

/// Minimal `PROPVARIANT` with `vt = VT_BLOB` pointing at the activation
/// params. `windows::core::PROPVARIANT` is opaque and its `Drop` would try to
/// free this stack blob, so the API receives this borrowed layout instead.
#[repr(C)]
struct PropVariantBlob {
    vt: u16,
    reserved1: u16,
    reserved2: u16,
    reserved3: u16,
    blob: Blob,
}

#[repr(C)]
struct Blob {
    cb_size: u32,
    p_blob_data: *mut u8,
}

impl PropVariantBlob {
    fn new(params: &mut AUDIOCLIENT_ACTIVATION_PARAMS) -> Self {
        Self {
            vt: VT_BLOB.0,
            reserved1: 0,
            reserved2: 0,
            reserved3: 0,
            blob: Blob {
                cb_size: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                p_blob_data: (params as *mut AUDIOCLIENT_ACTIVATION_PARAMS).cast::<u8>(),
            },
        }
    }
}

/// Fixed capture format: 48 kHz stereo 16-bit PCM. WASAPI converts the target
/// process's audio to this format, so it works with any output device format.
fn capture_format() -> WAVEFORMATEX {
    let block_align = (CHANNELS * BYTES_PER_SAMPLE) as u16;
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: CHANNELS as u16,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * block_align as u32,
        nBlockAlign: block_align,
        wBitsPerSample: (BYTES_PER_SAMPLE * 8) as u16,
        cbSize: 0,
    }
}

fn capture_info() -> MixInfo {
    MixInfo {
        sample_rate: SAMPLE_RATE,
        channels: CHANNELS,
        block_align: CHANNELS * BYTES_PER_SAMPLE,
    }
}

/// Activate a process-loopback `IAudioClient` that captures render audio from
/// `process_id` and all of its child processes.
fn activate_process_loopback(process_id: u32) -> Result<IAudioClient, AudioError> {
    // Boxed so a timed-out activation that completes later never holds a
    // pointer into an expired stack frame.
    let mut params = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process_id,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    });
    let variant = Box::new(PropVariantBlob::new(&mut params));

    let (tx, rx) = mpsc::sync_channel::<Result<SendAudioClient, AudioError>>(1);
    let handler: IActivateAudioInterfaceCompletionHandler = ActivationHandler {
        tx: Mutex::new(Some(tx)),
    }
    .into();

    // SAFETY: COM is initialized on this thread. `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`
    // and the VT_BLOB PROPVARIANT layout follow the documented process
    // loopback contract; both remain alive until activation completes.
    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some((&*variant as *const PropVariantBlob).cast()),
            &handler,
        )
    }
    .map_err(|error| {
        AudioError::DeviceError(format!(
            "cannot activate audio capture for process {process_id}: {error}"
        ))
    })?;

    let activated = match rx.recv_timeout(ACTIVATION_TIMEOUT) {
        Ok(result) => result,
        Err(_) => {
            // Activation may still complete on another thread; keep the
            // borrowed activation parameters alive for the pending call.
            std::mem::forget(params);
            std::mem::forget(variant);
            return Err(AudioError::DeviceError(
                "process loopback activation timed out".into(),
            ));
        }
    };
    drop(operation);
    Ok(activated?.0)
}

pub(super) fn start(
    process_id: u32,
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
        .name("harmonia-process-loopback".to_string())
        .spawn(move || {
            let mut callback = |frame: SpectrumFrame| on_frame(frame);
            match run_capture(
                process_id,
                config,
                &thread_stop,
                &thread_running,
                &ready_tx,
                &mut callback,
            ) {
                Ok(()) => {}
                Err(error) => {
                    // If initialization failed, the starter is still waiting
                    // for the readiness message; report the error there.
                    if ready_for_error.try_send(Err(error.clone())).is_ok() {
                        // Reported to start(); nothing more to log.
                    } else {
                        tracing::warn!(%error, process_id, "WASAPI process loopback capture stopped");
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
    process_id: u32,
    config: AnalyzerConfig,
    stop: &AtomicBool,
    running: &AtomicBool,
    ready: &SyncSender<Result<(), AudioError>>,
    on_frame: &mut dyn FnMut(SpectrumFrame),
) -> Result<(), AudioError> {
    let _com = ComGuard::init()?;

    // SAFETY: COM is initialized for this thread. All calls below use valid
    // interfaces obtained from the audio activation; buffers are copied before
    // `ReleaseBuffer` returns them to WASAPI.
    unsafe {
        let client = activate_process_loopback(process_id)?;
        let format = capture_format();
        let info = capture_info();

        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &format, None)
            .map_err(|error| {
                AudioError::DeviceError(format!("cannot initialize process loopback capture: {error}"))
            })?;
        let capture: IAudioCaptureClient = client.GetService().map_err(|error| {
            AudioError::DeviceError(format!("cannot obtain capture service: {error}"))
        })?;

        let mut analyzer = Analyzer::new(config)
            .map_err(|error| AudioError::DeviceError(format!("analyzer setup failed: {error}")))?;

        client.Start().map_err(|error| {
            AudioError::DeviceError(format!("cannot start process loopback capture: {error}"))
        })?;

        running.store(true, Ordering::SeqCst);
        if ready.send(Ok(())).is_err() {
            let _ = client.Stop();
            return Ok(());
        }
        tracing::debug!(
            process_id,
            sample_rate = info.sample_rate,
            channels = info.channels,
            "WASAPI process loopback capture started"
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
                    // quickly enough that the capture buffer never overflows.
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
                    // Process loopback stops delivering packets when the target
                    // process is silent or paused. Feed zeros so the visualiser
                    // decays in real time instead of freezing on the last frame.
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
        tracing::debug!(process_id, "WASAPI process loopback capture stopped");

        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

/// Convert interleaved 16-bit PCM capture audio to mono `f32` samples.
fn decode_packet(data: *const u8, frames: usize, info: &MixInfo, mono: &mut Vec<f32>) {
    mono.clear();
    if frames == 0 {
        return;
    }
    mono.reserve(frames);
    let inv_channels = 1.0f32 / info.channels as f32;

    // SAFETY: WASAPI guarantees `frames * block_align` readable bytes at
    // `data` until ReleaseBuffer, and `block_align` is `channels * 2` for the
    // fixed capture format.
    unsafe {
        for frame in 0..frames {
            let frame_ptr = data.add(frame * info.block_align);
            let mut sum = 0.0f32;
            for channel in 0..info.channels {
                let sample_ptr = frame_ptr.add(channel * BYTES_PER_SAMPLE);
                sum += ptr::read_unaligned(sample_ptr as *const i16) as f32 / 32_768.0;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_format_is_stereo_pcm16_48k() {
        // WAVEFORMATEX is a packed struct; copy fields before referencing them.
        let format = capture_format();
        let tag = format.wFormatTag;
        let channels = format.nChannels;
        let rate = format.nSamplesPerSec;
        let bits = format.wBitsPerSample;
        let block_align = format.nBlockAlign;
        let bytes_per_sec = format.nAvgBytesPerSec;
        assert_eq!(tag, WAVE_FORMAT_PCM as u16);
        assert_eq!(channels, 2);
        assert_eq!(rate, 48_000);
        assert_eq!(bits, 16);
        assert_eq!(block_align, 4);
        assert_eq!(bytes_per_sec, 192_000);
        let info = capture_info();
        assert_eq!(info.sample_rate, 48_000);
        assert_eq!(info.channels, 2);
        assert_eq!(info.block_align, 4);
    }

    #[test]
    fn propvariant_blob_matches_native_layout() {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: 1234,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        let variant = PropVariantBlob::new(&mut params);
        assert_eq!(variant.vt, 65);
        assert_eq!(
            variant.blob.cb_size as usize,
            size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>()
        );
        assert_eq!(
            variant.blob.p_blob_data,
            (&mut params as *mut AUDIOCLIENT_ACTIVATION_PARAMS).cast::<u8>()
        );
        assert_eq!(
            size_of::<PropVariantBlob>(),
            size_of::<windows::core::PROPVARIANT>()
        );
        assert_eq!(
            std::mem::align_of::<PropVariantBlob>(),
            std::mem::align_of::<windows::core::PROPVARIANT>()
        );
    }

    #[test]
    fn decodes_pcm16_stereo_to_mono() {
        let pcm16: [i16; 4] = [16_384, 16_384, -16_384, -16_384];
        let info = capture_info();
        let mut mono = Vec::new();
        decode_packet(pcm16.as_ptr() as *const u8, 2, &info, &mut mono);
        assert!((mono[0] - 0.5).abs() < 1e-4);
        assert!((mono[1] + 0.5).abs() < 1e-4);
    }

    #[test]
    fn decodes_only_whole_frames() {
        let pcm16: [i16; 2] = [32_767, -32_768];
        let info = capture_info();
        let mut mono = Vec::new();
        decode_packet(pcm16.as_ptr() as *const u8, 1, &info, &mut mono);
        assert_eq!(mono.len(), 1);
        assert!(mono[0].abs() < 1e-4);
    }
}
