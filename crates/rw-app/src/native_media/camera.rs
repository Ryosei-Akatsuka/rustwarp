//! Camera capture via nokhwa's AVFoundation, Media Foundation and V4L2 backends.

use std::sync::{Arc, Mutex, mpsc};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nokhwa::{Camera, nokhwa_check, nokhwa_initialize, query};
use nokhwa::pixel_format::RgbAFormat;
use nokhwa::utils::{ApiBackend, RequestedFormat, RequestedFormatType, Resolution};
use rw_native_extensions::video_sensing::{ANALYSIS_HEIGHT, ANALYSIS_WIDTH, VideoFrame, VideoFrameProvider};

type FrameSource = Box<dyn FnMut() -> Result<VideoFrame, String>>;
type OpenCamera = fn(&AtomicBool) -> Result<FrameSource, String>;
type LatestFrame = Arc<Mutex<Option<Result<VideoFrame, String>>>>;

struct Stream {
    stop: Arc<AtomicBool>,
    latest: LatestFrame,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(super) struct DesktopCamera {
    open: OpenCamera,
    stream: Option<Stream>,
    error: Option<String>,
}

impl Default for DesktopCamera {
    fn default() -> Self {
        Self { open: open_camera, stream: None, error: None }
    }
}

impl VideoFrameProvider for DesktopCamera {
    fn enable_video(&mut self) -> bool {
        if self.stream.is_some() {
            return true;
        }

        self.error = None;
        let stream = Stream { stop: Arc::default(), latest: Arc::default() };
        let stop = stream.stop.clone();
        let latest = stream.latest.clone();
        let open = self.open;
        match std::thread::Builder::new().name("scratch-camera".into()).spawn(move || {
            let result = open(&stop).and_then(|mut next_frame| {
                while !stop.load(Ordering::Relaxed) {
                    let frame = next_frame()?;
                    *latest.lock().unwrap() = Some(Ok(frame));
                }
                Ok(())
            });
            if let Err(error) = result {
                *latest.lock().unwrap() = Some(Err(error));
            }
        }) {
            Ok(_) => {
                self.stream = Some(stream);
                true
            }
            Err(error) => {
                self.error = Some(format!("Camera is unavailable: {error}"));
                false
            }
        }
    }

    fn disable_video(&mut self) {
        self.stream = None;
        self.error = None;
    }

    fn set_mirror(&mut self, _mirror: bool) {}
    fn set_transparency(&mut self, _transparency: f64) {}

    fn get_frame(&mut self, _width: u32, _height: u32, _mirror: bool) -> Option<VideoFrame> {
        let frame = self.stream.as_ref()?.latest.lock().unwrap().take()?;
        match frame {
            Ok(frame) => Some(frame),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    fn failure(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

fn open_camera(stop: &AtomicBool) -> Result<FrameSource, String> {
    // AVFoundation must receive an explicit authorization result before opening a device.
    if !nokhwa_check() {
        let (tx, rx) = mpsc::channel();
        nokhwa_initialize(move |granted| { let _ = tx.send(granted); });
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err("Camera request was cancelled.".into());
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(true) => break,
                Ok(false) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("Camera access was denied.".into());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
    if stop.load(Ordering::Relaxed) {
        return Err("Camera request was cancelled.".into());
    }

    let devices = query(ApiBackend::Auto).map_err(|err| format!("Camera is unavailable: {err}"))?;
    let device = devices.first().ok_or("No camera is available.")?;
    // scratch-gui src/lib/video/video-provider.js::_setupVideo prefers 640×480.
    let mut camera = [Resolution::new(640, 480), Resolution::new(480, 360)].into_iter()
        .find_map(|size| Camera::new(device.index().clone(),
            RequestedFormat::new::<RgbAFormat>(RequestedFormatType::HighestResolution(size))).ok())
        .map_or_else(|| {
            Camera::new(device.index().clone(),
                RequestedFormat::new::<RgbAFormat>(RequestedFormatType::None))
                .map_err(|err| format!("Camera is unavailable: {err}"))
        }, Ok)?;
    camera.open_stream().map_err(|err| format!("Could not start the camera: {err}"))?;

    Ok(Box::new(move || {
        let frame = camera.frame().map_err(|err| format!("Camera stopped: {err}"))?;
        let rgba = frame.decode_image::<RgbAFormat>().map_err(|err| format!("Invalid camera frame: {err}"))?;
        // Scratch draws the full camera image into a 480×360 canvas, including when
        // the camera has a different aspect ratio. Apply orientation in the VM.
        let rgba = image::imageops::resize(&rgba, ANALYSIS_WIDTH, ANALYSIS_HEIGHT,
            image::imageops::FilterType::Triangle);
        VideoFrame::new(ANALYSIS_WIDTH, ANALYSIS_HEIGHT, rgba.into_raw())
            .ok_or_else(|| "Camera returned an invalid image.".to_owned())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn denied_camera_returns_no_frames_and_can_be_disabled() {
        let mut camera = DesktopCamera {
            open: |_| Err("Camera access was denied.".into()),
            ..Default::default()
        };
        assert!(camera.enable_video());
        let deadline = Instant::now() + Duration::from_secs(2);
        while camera.failure().is_none() && Instant::now() < deadline {
            assert!(camera.get_frame(480, 360, true).is_none());
            std::thread::yield_now();
        }
        assert_eq!(camera.failure(), Some("Camera access was denied."));
        camera.disable_video();
        assert_eq!(camera.failure(), None);
        assert!(camera.get_frame(480, 360, false).is_none());
    }
}
