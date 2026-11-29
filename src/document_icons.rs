use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;

type IconResult = (String, Option<ColorImage>);

#[derive(Default)]
pub(crate) struct DocumentIcons {
    icons: HashMap<String, Option<TextureHandle>>,
    worker: Option<(mpsc::Sender<String>, mpsc::Receiver<IconResult>)>,
}

impl DocumentIcons {
    pub fn refresh(&mut self, ctx: &Context) {
        if let Some((_, results)) = &self.worker {
            for (extension, image) in results.try_iter() {
                let texture = image.map(|image| {
                    ctx.load_texture(
                        format!("document-icon-{extension}"),
                        image,
                        TextureOptions::LINEAR,
                    )
                });
                self.icons.insert(extension, texture);
            }
        }
    }

    pub fn get(&mut self, path: &Path, ctx: &Context) -> Option<&TextureHandle> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(
            extension.as_str(),
            "txt"
                | "rtf"
                | "md"
                | "pdf"
                | "epub"
                | "xps"
                | "doc"
                | "docx"
                | "docm"
                | "dot"
                | "dotx"
                | "odt"
                | "xls"
                | "xlsx"
                | "xlsm"
                | "ods"
                | "csv"
                | "tsv"
                | "ppt"
                | "pptx"
                | "pptm"
                | "odp"
                | "one"
                | "vsd"
                | "vsdx"
        ) {
            return None;
        }
        if !self.icons.contains_key(&extension) {
            let (requests, _) = self.worker.get_or_insert_with(|| start_worker(ctx.clone()));
            let _ = requests.send(extension.clone());
            self.icons.insert(extension.clone(), None);
        }
        self.icons.get(&extension)?.as_ref()
    }
}

fn start_worker(ctx: Context) -> (mpsc::Sender<String>, mpsc::Receiver<IconResult>) {
    let (requests, input) = mpsc::channel::<String>();
    let (output, results) = mpsc::channel();
    std::thread::spawn(move || {
        #[cfg(windows)]
        let Some(_apartment) = native::Apartment::init() else {
            return;
        };
        for extension in input {
            let icon = native::load(&extension);
            if output.send((extension, icon)).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (requests, results)
}

#[cfg(not(windows))]
mod native {
    pub fn load(_: &str) -> Option<super::ColorImage> {
        None
    }
}

#[cfg(windows)]
mod native {
    use super::ColorImage;
    use std::{mem, ptr};
    use windows_sys::Win32::{
        Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject,
            BITMAPINFO, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
        },
        Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::{
            Shell::{
                SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES,
            },
            WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON},
        },
    };

    const EDGE: i32 = 16;
    const BYTES: usize = (EDGE * EDGE * 4) as usize;

    pub struct Apartment;

    impl Apartment {
        pub fn init() -> Option<Self> {
            // SAFETY: this dedicated worker owns its COM apartment until it exits.
            (unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) } >= 0)
                .then_some(Self)
        }
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    pub fn load(extension: &str) -> Option<ColorImage> {
        let path: Vec<u16> = format!(".{extension}\0").encode_utf16().collect();
        // SAFETY: SHGetFileInfoW receives a terminated extension and a writable output record.
        let icon = unsafe {
            let mut info: SHFILEINFOW = mem::zeroed();
            SHGetFileInfoW(
                path.as_ptr(),
                FILE_ATTRIBUTE_NORMAL,
                &mut info,
                mem::size_of_val(&info) as u32,
                SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
            );
            info.hIcon
        };
        if icon.is_null() {
            return None;
        }
        let result = Bitmap::new().and_then(|mut bitmap| bitmap.render(icon));
        // SAFETY: the shell transfers ownership of this icon to the caller.
        unsafe { DestroyIcon(icon) };
        result
    }

    struct Bitmap {
        dc: HDC,
        handle: HBITMAP,
        old: HGDIOBJ,
        pixels: *mut u8,
    }

    impl Bitmap {
        fn new() -> Option<Self> {
            // SAFETY: the local DIB has 32-bit pixels and owns its buffer via the HBITMAP.
            unsafe {
                let mut info: BITMAPINFO = mem::zeroed();
                info.bmiHeader.biSize = mem::size_of_val(&info.bmiHeader) as u32;
                info.bmiHeader.biWidth = EDGE;
                info.bmiHeader.biHeight = -EDGE;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                info.bmiHeader.biCompression = BI_RGB;
                let dc = CreateCompatibleDC(ptr::null_mut());
                if dc.is_null() {
                    return None;
                }
                let mut pixels = ptr::null_mut();
                let handle =
                    CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, ptr::null_mut(), 0);
                if handle.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let old = SelectObject(dc, handle);
                if old.is_null() || pixels.is_null() {
                    DeleteDC(dc);
                    DeleteObject(handle);
                    return None;
                }
                Some(Self {
                    dc,
                    handle,
                    old,
                    pixels: pixels.cast(),
                })
            }
        }

        fn draw_on(&mut self, icon: HICON, background: u8) -> Option<&[u8]> {
            // SAFETY: the selected DIB owns BYTES bytes. Flush before reading GDI output.
            unsafe {
                self.pixels.write_bytes(background, BYTES);
                let drawn = DrawIconEx(
                    self.dc,
                    0,
                    0,
                    icon,
                    EDGE,
                    EDGE,
                    0,
                    ptr::null_mut(),
                    DI_NORMAL,
                );
                GdiFlush();
                (drawn != 0).then(|| std::slice::from_raw_parts(self.pixels, BYTES))
            }
        }

        fn render(&mut self, icon: HICON) -> Option<ColorImage> {
            // The two backgrounds reconstruct transparency for both alpha and mask-based icons.
            let black = self.draw_on(icon, 0)?.to_vec();
            let white = self.draw_on(icon, 255)?;
            let mut rgba = Vec::with_capacity(BYTES);
            for (a, b) in black.chunks_exact(4).zip(white.chunks_exact(4)) {
                let delta = (0..3).map(|i| b[i].saturating_sub(a[i])).max().unwrap_or(0);
                let alpha = 255 - delta;
                rgba.extend_from_slice(&[a[2].min(alpha), a[1].min(alpha), a[0].min(alpha), alpha]);
            }
            Some(ColorImage::from_rgba_premultiplied(
                [EDGE as usize; 2],
                &rgba,
            ))
        }
    }

    impl Drop for Bitmap {
        fn drop(&mut self) {
            // SAFETY: restore the original bitmap before destroying the selected object.
            unsafe {
                SelectObject(self.dc, self.old);
                DeleteObject(self.handle);
                DeleteDC(self.dc);
            }
        }
    }
}
