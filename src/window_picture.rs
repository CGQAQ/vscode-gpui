//! A picture of a window of this app, as the user sees it. What lies above the
//! window is not in it.
use anyhow::Result;
use gpui::Window;

/// Whether this system has a way to take one.
pub const HERE: bool = cfg!(any(windows, target_os = "macos"));

/// The window, for a task in the background.
#[derive(Clone, Copy)]
pub struct Subject(isize);

impl Subject {
    pub fn of(w: &Window) -> Option<Self> {
        system::number(w).map(Self)
    }

    /// Takes the picture, as PNG. The window has to answer meanwhile, so this
    /// must not run where it is drawn.
    pub fn take(self) -> Result<Vec<u8>> {
        system::take(self.0)
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use anyhow::{Context as _, ensure};
    use std::{ffi::c_void, io::Cursor};
    use windows::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, ReleaseDC,
            SelectObject,
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow},
        UI::WindowsAndMessaging::{GetClientRect, PW_RENDERFULLCONTENT},
    };

    /// Gives everything back, also after an error.
    struct Paper {
        window: HWND,
        screen: HDC,
        memory: HDC,
        bitmap: HBITMAP,
    }

    impl Drop for Paper {
        fn drop(&mut self) {
            // SAFETY: Nobody else has these handles.
            unsafe {
                let _ = DeleteDC(self.memory);
                let _ = DeleteObject(self.bitmap.into());
                ReleaseDC(Some(self.window), self.screen);
            }
        }
    }

    pub fn number(w: &Window) -> Option<isize> {
        crate::webview::handle(w).map(|window| window.0 as isize)
    }

    pub fn take(window: isize) -> Result<Vec<u8>> {
        let window = HWND(window as *mut c_void);
        let mut area = RECT::default();
        // SAFETY: A window that is gone makes these calls fail.
        unsafe { GetClientRect(window, &mut area)? };
        let (width, height) = (area.right, area.bottom);
        ensure!(width > 0 && height > 0, "The window has no size.");
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // The first line is the one at the top.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: The bitmap has four bytes for each dot. They are copied while
        // the bitmap exists, and after everything was drawn.
        let mut dots = unsafe {
            let screen = GetDC(Some(window));
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let paper = Paper {
                window,
                screen,
                memory,
                bitmap: bitmap.unwrap_or_default(),
            };
            ensure!(!bits.is_null(), "There is no memory for the picture.");
            let before = SelectObject(paper.memory, paper.bitmap.into());
            let flags = PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT);
            let done = PrintWindow(window, paper.memory, flags);
            let _ = GdiFlush();
            let dots = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize);
            let dots = dots.to_vec();
            SelectObject(paper.memory, before);
            done.ok().context("Windows did not draw the window.")?;
            dots
        };
        for dot in dots.as_chunks_mut::<4>().0 {
            dot.swap(0, 2);
            dot[3] = 255;
        }
        let picture = image::RgbaImage::from_raw(width as u32, height as u32, dots);
        let mut png = Cursor::new(vec![]);
        picture
            .context("The picture has another size.")?
            .write_to(&mut png, image::ImageFormat::Png)?;
        Ok(png.into_inner())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use anyhow::{Context as _, ensure};
    use objc2::{
        Encoding, RefEncode, msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
    };
    use std::{
        ffi::{CStr, c_char, c_void},
        ptr::NonNull,
    };
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Area([f64; 4]);

    #[repr(C)]
    struct Picture([u8; 0]);

    // SAFETY: AppKit knows a picture of Core Graphics by this name.
    unsafe impl RefEncode for Picture {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
    }

    type Take = unsafe extern "C" fn(Area, u32, u32, u32) -> *mut Picture;
    type Release = unsafe extern "C" fn(*mut Picture);

    unsafe extern "C" {
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    /// A function of Core Graphics. Apple wants to drop the one that takes the
    /// picture, so the app must start without it.
    fn find(name: &CStr) -> Option<NonNull<c_void>> {
        // SAFETY: The name ends with a zero. -2 stands for all libraries that
        // are loaded.
        NonNull::new(unsafe { dlsym(-2isize as *mut c_void, name.as_ptr()) })
    }

    pub fn number(w: &Window) -> Option<isize> {
        let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(w).ok()?.as_raw()
        else {
            return None;
        };
        let view = handle.ns_view.cast::<AnyObject>();
        // SAFETY: The view belongs to the window that is drawn now.
        let number: isize = unsafe {
            let window: Option<Retained<AnyObject>> = msg_send![view.as_ref(), window];
            msg_send![&*window?, windowNumber]
        };
        (number > 0).then_some(number)
    }

    pub fn take(window: isize) -> Result<Vec<u8>> {
        let missing = "This version of macOS has no way to take the picture.";
        let take = find(c"CGWindowListCreateImage").context(missing)?;
        let release = find(c"CGImageRelease").context(missing)?;
        let nowhere = Area([f64::INFINITY, f64::INFINITY, 0., 0.]);
        // SAFETY: Both functions have these parameters since macOS 10.5. This
        // window only, without its shadow, with all its dots.
        unsafe {
            let take: Take = std::mem::transmute(take.as_ptr());
            let release: Release = std::mem::transmute(release.as_ptr());
            let picture = take(nowhere, 1 << 3, window as u32, 1 | 1 << 3);
            ensure!(!picture.is_null(), "macOS did not draw the window.");
            let png = png(picture);
            release(picture);
            png
        }
    }

    /// # Safety
    /// This needs a picture of Core Graphics.
    unsafe fn png(picture: *mut Picture) -> Result<Vec<u8>> {
        let class = |name| AnyClass::get(name).context("AppKit is missing.");
        // SAFETY: These are the types of the methods, and 4 stands for PNG.
        unsafe {
            let empty: *mut AnyObject = msg_send![class(c"NSBitmapImageRep")?, alloc];
            let image: Option<Retained<AnyObject>> =
                Retained::from_raw(msg_send![empty, initWithCGImage: picture]);
            let image = image.context("macOS could not read the picture.")?;
            let none: Retained<AnyObject> = msg_send![class(c"NSDictionary")?, dictionary];
            let data: Option<Retained<AnyObject>> =
                msg_send![&*image, representationUsingType: 4usize, properties: &*none];
            let data = data.context("macOS could not write the picture.")?;
            let (bytes, length): (*const c_void, usize) =
                (msg_send![&*data, bytes], msg_send![&*data, length]);
            ensure!(!bytes.is_null(), "The picture is empty.");
            Ok(std::slice::from_raw_parts(bytes.cast(), length).to_vec())
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;

    pub fn number(_: &Window) -> Option<isize> {
        None
    }

    pub fn take(_: isize) -> Result<Vec<u8>> {
        anyhow::bail!("This system has no way to take the picture.")
    }
}
