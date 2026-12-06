//! Native Windows 10/11 WinRT OCR (`Windows.Media.Ocr`) wrapper for reading
//! on-screen text (with normalized bounding boxes) from decoded video frames
//! without external dependencies.

use std::io;
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    core::HSTRING,
};

/// A single recognized line of text with its bounding center normalized to
/// `0.0..=1.0` in frame coordinates.
#[derive(Clone, Debug)]
pub struct OcrTextLine {
    pub text: String,
    pub norm_cx: f32,
    pub norm_cy: f32,
    pub norm_h: f32,
}

/// Thread-local Windows WinRT OCR session. Create one per worker thread.
pub struct OcrSession {
    engine: OcrEngine,
}

impl OcrSession {
    /// Initialize Windows OCR using the user's profile languages, falling back
    /// to `en-US` when needed. Returns `None` if no Windows OCR language pack
    /// is available on this machine.
    pub fn new() -> Option<Self> {
        // Best-effort WinRT initialization on the current thread. Ignore
        // RPC_E_CHANGED_MODE if the thread already initialized COM/STA.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };

        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .ok()
            .or_else(|| {
                let en = Language::CreateLanguage(&HSTRING::from("en-US")).ok()?;
                OcrEngine::TryCreateFromLanguage(&en).ok()
            })?;

        Some(Self { engine })
    }

    /// Recognize text lines and their normalized frame positions in an 8-bit
    /// grayscale (`Gray8`) frame of size `width * height`.
    pub fn recognize_gray8_lines(
        &self,
        gray: &[u8],
        width: u32,
        height: u32,
    ) -> io::Result<Vec<OcrTextLine>> {
        let expected = (width as usize).saturating_mul(height as usize);
        if width == 0 || height == 0 || gray.len() < expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid Gray8 OCR frame dimensions",
            ));
        }

        let writer = DataWriter::new().map_err(win_err)?;
        writer.WriteBytes(&gray[..expected]).map_err(win_err)?;
        let buffer = writer.DetachBuffer().map_err(win_err)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Gray8,
            width as i32,
            height as i32,
        )
        .map_err(win_err)?;

        let result = self
            .engine
            .RecognizeAsync(&bitmap)
            .map_err(win_err)?
            .get()
            .map_err(win_err)?;
        let lines = result.Lines().map_err(win_err)?;
        let count = lines.Size().map_err(win_err)?;
        let inv_w = 1.0 / (width as f32);
        let inv_h = 1.0 / (height as f32);

        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let line = lines.GetAt(i).map_err(win_err)?;
            let text = line.Text().map_err(win_err)?.to_string();
            if text.trim().is_empty() {
                continue;
            }
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            if let Ok(words) = line.Words()
                && let Ok(wcount) = words.Size()
            {
                for wi in 0..wcount {
                    if let Ok(word) = words.GetAt(wi)
                        && let Ok(rect) = word.BoundingRect()
                    {
                        min_x = min_x.min(rect.X);
                        min_y = min_y.min(rect.Y);
                        max_x = max_x.max(rect.X + rect.Width);
                        max_y = max_y.max(rect.Y + rect.Height);
                    }
                }
            }
            let (norm_cx, norm_cy, norm_h) = if min_x.is_finite() && max_x > min_x {
                (
                    ((min_x + max_x) * 0.5 * inv_w).clamp(0.0, 1.0),
                    ((min_y + max_y) * 0.5 * inv_h).clamp(0.0, 1.0),
                    ((max_y - min_y) * inv_h).clamp(0.0, 1.0),
                )
            } else {
                (0.5, 0.5, 0.0)
            };
            out.push(OcrTextLine {
                text,
                norm_cx,
                norm_cy,
                norm_h,
            });
        }
        Ok(out)
    }
}

fn win_err(err: windows::core::Error) -> io::Error {
    io::Error::other(format!("Windows OCR error: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_session_initializes_and_handles_blank_gray_frame() {
        let Some(session) = OcrSession::new() else {
            // Skip gracefully on minimal Windows images without an OCR pack.
            return;
        };
        let blank = vec![24_u8; 320 * 180];
        let lines = session.recognize_gray8_lines(&blank, 320, 180).unwrap();
        assert!(
            lines.is_empty(),
            "Expected empty OCR output on uniform dark frame, got: {lines:?}"
        );
    }
}
