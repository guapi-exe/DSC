//! Run WASAPI in its own COM apartment. Always capture the default *render*
//! endpoint; never fall back to a microphone. Let the Windows mixer do SRC.
use super::{Duration, Feed, Instant};
use windows::{
    core::Result,
    Win32::{Media::Audio::*, System::Com::*},
};

fn endpoint_id(device: &IMMDevice) -> Result<String> {
    unsafe {
        let ptr = device.GetId()?;
        let value = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        Ok(value.unwrap_or_default())
    }
}

fn run(feed: &mut Feed) -> Result<()> {
    // Only a running user session can supply the default output device. If
    // a headset disappears, returning here reopens the new output from scratch.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = endpoint_id(&device)?;
        let stream: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 192000,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        stream.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            800000,
            0,
            &format,
            None,
        )?;
        let input: IAudioCaptureClient = stream.GetService()?;
        stream.Start()?;
        let mut probe = Instant::now();
        feed.ready();
        while feed.running() {
            while input.GetNextPacketSize()? > 0 && feed.running() {
                let (mut ptr, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                input.GetBuffer(&mut ptr, &mut frames, &mut flags, None, None)?;
                if frames == 0 {
                    break;
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || ptr.is_null() {
                    feed.silence(frames as usize);
                } else {
                    // The driver owns the current packet until ReleaseBuffer.
                    feed.push(std::slice::from_raw_parts(
                        ptr.cast::<i16>(),
                        frames as usize * 2,
                    ));
                }
                input.ReleaseBuffer(frames)?;
            }
            feed.idle();
            if probe.elapsed() >= Duration::from_secs(2) {
                probe = Instant::now();
                if endpoint_id(&devices.GetDefaultAudioEndpoint(eRender, eConsole)?)? != id {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        stream.Stop()
    }
}
pub(super) fn capture(feed: &mut Feed) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
            let _ = run(feed);
            CoUninitialize();
        }
    }
}
