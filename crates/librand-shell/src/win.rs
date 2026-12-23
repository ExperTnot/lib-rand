//! Windows side: the shell's COM interfaces. The only module with unsafe code.

use std::{ffi::c_void, marker::PhantomData, path::Path};

use windows::{
    Win32::{
        Foundation::{
            DRAGDROP_S_DROP, E_FAIL, HWND, LPARAM, POINT, RPC_E_CHANGED_MODE, SIZE, WPARAM,
        },
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
            DeleteDC, GetDIBits, GetObjectW, HBITMAP, HDC, ScreenToClient,
        },
        System::{
            Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
                IDataObject,
            },
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, OleFlushClipboard,
                OleInitialize, OleSetClipboard, OleUninitialize,
            },
        },
        UI::{
            Shell::{
                BHID_DataObject, Common::ITEMIDLIST, ILFree, IShellItem, IShellItemImageFactory,
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHCreateItemFromParsingName,
                SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems, SHParseDisplayName,
                SIIGBF_THUMBNAILONLY, ShellExecuteExW,
            },
            WindowsAndMessaging::{GetCursorPos, PostMessageW, SW_SHOWNORMAL, WM_LBUTTONUP},
        },
    },
    core::{Error, HRESULT, HSTRING, Interface, Owned, PCWSTR},
};

use crate::{DragOutcome, ShellError, Thumbnail};

/// Explorer keeps no thumbnail with a side longer than this.
const MAX_SIDE: u32 = 2560;

fn failed(call: &'static str) -> impl FnOnce(Error) -> ShellError {
    move |error| ShellError::Windows {
        call,
        code: error.code().0.cast_unsigned(),
        message: error.message(),
    }
}

/// The absolute path with backslashes: the shell parses nothing else.
fn shell_path(path: &Path) -> Result<HSTRING, ShellError> {
    match std::path::absolute(path) {
        Ok(absolute) => Ok(HSTRING::from(absolute.as_path())),
        Err(source) => Err(ShellError::Path {
            path: path.to_owned(),
            source,
        }),
    }
}

/// COM on this thread for as long as this lives.
struct Com {
    owned: bool,
    /// Has to be dropped on the thread that made it.
    _not_send: PhantomData<*const ()>,
}

impl Com {
    fn init() -> Result<Self, ShellError> {
        // SAFETY: no pointers are involved; `drop` balances a successful call.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        // The thread already is in the other apartment type: COM works there too,
        // but this call did not count and must not be undone.
        let owned = hr != RPC_E_CHANGED_MODE;
        if owned {
            hr.ok().map_err(failed("CoInitializeEx"))?;
        }
        Ok(Self {
            owned,
            _not_send: PhantomData,
        })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: balances the successful CoInitializeEx on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// OLE on this thread for as long as this lives. Nests with the toolkit's own.
struct Ole {
    /// Has to be dropped on the thread that made it.
    _not_send: PhantomData<*const ()>,
}

impl Ole {
    fn init() -> Result<Self, ShellError> {
        // SAFETY: no pointers are involved; `drop` balances a successful call,
        // which includes S_FALSE (this thread already had OLE).
        unsafe { OleInitialize(None) }.map_err(failed("OleInitialize"))?;
        Ok(Self {
            _not_send: PhantomData,
        })
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: balances the successful OleInitialize on this same thread.
        unsafe { OleUninitialize() };
    }
}

/// The shell's data object for an existing file. The caller has COM initialised.
fn file_data_object(path: &Path) -> Result<IDataObject, ShellError> {
    let path = shell_path(path)?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call.
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&path, None) }
        .map_err(failed("SHCreateItemFromParsingName"))?;
    // SAFETY: the handler id is a constant GUID, the bind context is optional.
    unsafe { item.BindToHandler(None, &BHID_DataObject) }
        .map_err(failed("BindToHandler(BHID_DataObject)"))
}

// The `windows` crate folds the result into Ok(()), but dropped and cancelled are
// both successes and only the HRESULT tells them apart.
windows::core::link!("shell32.dll" "system" fn SHDoDragDrop(hwnd: HWND, data: *mut c_void, source: *mut c_void, allowed: DROPEFFECT, effect: *mut DROPEFFECT) -> HRESULT);

pub fn start_file_drag(hwnd: isize, path: &Path) -> Result<DragOutcome, ShellError> {
    let hwnd = HWND(std::ptr::with_exposed_provenance_mut(hwnd.cast_unsigned()));
    let _ole = Ole::init()?;
    let data = file_data_object(path)?;
    let mut effect = DROPEFFECT_NONE;
    tracing::info!(path = %path.display(), "SHDoDragDrop start");
    // SAFETY: `data` is a live IDataObject that is released after the call, a null
    // source asks for the shell's default one, and `effect` is a valid out pointer.
    // The window handle is only looked up, so a stale one makes the call fail.
    let hr = unsafe {
        SHDoDragDrop(
            hwnd,
            data.as_raw(),
            std::ptr::null_mut(),
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &raw mut effect,
        )
    };
    tracing::info!(hr = %format_args!("0x{:08X}", hr.0), effect = effect.0, "SHDoDragDrop end");
    if let Err(error) = release_mouse_after_drag(hwnd) {
        tracing::warn!(%error, "Could not release mouse after drag");
    }
    hr.ok().map_err(failed("SHDoDragDrop"))?;
    Ok(drag_outcome(hr, effect))
}

fn drag_outcome(hr: HRESULT, effect: DROPEFFECT) -> DragOutcome {
    if hr != DRAGDROP_S_DROP {
        return DragOutcome::Cancelled;
    }
    match effect {
        DROPEFFECT_NONE => DragOutcome::Cancelled,
        DROPEFFECT_COPY => DragOutcome::Copied,
        DROPEFFECT_LINK => DragOutcome::Linked,
        DROPEFFECT(other) => DragOutcome::Other(other),
    }
}

/// The OLE loop eats the button-up; tell the window the left button is released.
fn release_mouse_after_drag(hwnd: HWND) -> windows::core::Result<()> {
    let mut point = POINT::default();
    // SAFETY: `point` is a valid out pointer.
    unsafe { GetCursorPos(&raw mut point) }?;
    // SAFETY: `point` is valid for reads and writes. For a window that is gone the
    // call fails and leaves it alone, and then posting the message fails too.
    let _ = unsafe { ScreenToClient(hwnd, &raw mut point) };
    // SAFETY: WM_LBUTTONUP carries plain numbers, no pointers.
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_LBUTTONUP,
            WPARAM(0),
            LPARAM(pack_point(point)),
        )
    }
}

/// A position as mouse messages carry it: y in the high word, x in the low word.
fn pack_point(point: POINT) -> isize {
    let word = |value: i32| value.cast_unsigned() & 0xFFFF;
    (word(point.y) << 16 | word(point.x)) as isize
}

pub fn copy_file_to_clipboard(path: &Path) -> Result<(), ShellError> {
    let _ole = Ole::init()?;
    let data = file_data_object(path)?;
    // SAFETY: `data` is a live IDataObject; the clipboard takes its own reference.
    unsafe { OleSetClipboard(&data) }.map_err(failed("OleSetClipboard"))?;
    // SAFETY: no arguments; OLE is initialised on this thread.
    if let Err(error) = unsafe { OleFlushClipboard() } {
        // The file is on the clipboard, it just does not outlive the app.
        tracing::warn!(%error, "OleFlushClipboard failed");
    }
    tracing::info!(path = %path.display(), "File copied to the clipboard");
    Ok(())
}

/// An absolute item id list, freed on drop.
struct Pidl(*mut ITEMIDLIST);

impl Pidl {
    fn parse(path: &HSTRING) -> Result<Self, ShellError> {
        let mut pidl = std::ptr::null_mut();
        // SAFETY: `path` is NUL-terminated and outlives the call, `pidl` is a valid
        // out pointer, and no attributes are asked for.
        unsafe { SHParseDisplayName(path, None, &raw mut pidl, 0, None) }
            .map_err(failed("SHParseDisplayName"))?;
        Ok(Self(pidl))
    }
}

impl Drop for Pidl {
    fn drop(&mut self) {
        // SAFETY: allocated by SHParseDisplayName, owned by this value alone.
        unsafe { ILFree(Some(self.0)) };
    }
}

pub fn reveal(path: &Path) -> Result<(), ShellError> {
    let path = shell_path(path)?;
    let _com = Com::init()?;
    let item = Pidl::parse(&path)?;
    // SAFETY: `item` is a valid absolute id list that outlives the call. Without a
    // selection list the shell opens its parent folder and selects the item itself.
    unsafe { SHOpenFolderAndSelectItems(item.0, None, 0) }
        .map_err(failed("SHOpenFolderAndSelectItems"))
}

pub fn open(path: &Path) -> Result<(), ShellError> {
    let path = shell_path(path)?;
    let _com = Com::init()?;
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of_u32::<SHELLEXECUTEINFOW>(),
        // NOASYNC: finish before COM is shut down below. NO_UI: the caller reports.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(path.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `cbSize` matches the struct, `lpFile` points into `path`, which
    // outlives the call, and every other pointer is null, which means "not given".
    unsafe { ShellExecuteExW(&raw mut info) }.map_err(failed("ShellExecuteExW"))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "only used on small Win32 structs"
)]
const fn size_of_u32<T>() -> u32 {
    size_of::<T>() as u32
}

pub fn explorer_thumbnail(path: &Path, width: u32) -> Result<Thumbnail, ShellError> {
    let path = shell_path(path)?;
    let width = width.clamp(1, MAX_SIDE);
    let _com = Com::init()?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call.
    let factory: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(&path, None) }
        .map_err(failed("SHCreateItemFromParsingName"))?;
    let thumbnail = thumbnail_within(&factory, width)?;
    match side_for_width(&thumbnail, width) {
        Some(side) => thumbnail_within(&factory, side),
        None => Ok(thumbnail),
    }
}

/// The shell limits the longer side, whatever box it is given, so a tall picture
/// comes out too narrow. This is the side to ask for instead to get `width`.
fn side_for_width(thumbnail: &Thumbnail, width: u32) -> Option<u32> {
    if thumbnail.height <= thumbnail.width || thumbnail.height < width {
        return None;
    }
    // The real width was rounded by up to half a pixel: assume the widest, so that
    // the result never gets wider than asked for.
    let side =
        2 * u64::from(width) * u64::from(thumbnail.height) / (2 * u64::from(thumbnail.width) + 1);
    let side = u32::try_from(side).map_or(MAX_SIDE, |side| side.min(MAX_SIDE));
    (side > thumbnail.height).then_some(side)
}

/// The thumbnail with neither side longer than `side`.
fn thumbnail_within(factory: &IShellItemImageFactory, side: u32) -> Result<Thumbnail, ShellError> {
    let size = SIZE {
        cx: side.cast_signed(),
        cy: side.cast_signed(),
    };
    // SAFETY: takes plain values and returns a bitmap that is ours to delete.
    let bitmap = unsafe { factory.GetImage(size, SIIGBF_THUMBNAILONLY) }
        .map_err(failed("IShellItemImageFactory::GetImage"))?;
    // SAFETY: `bitmap` is a valid handle nobody else owns.
    let bitmap = unsafe { Owned::new(bitmap) };
    read_bitmap(&bitmap)
}

/// A memory device context, deleted on drop.
struct MemoryDc(HDC);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: made by CreateCompatibleDC and owned by this value alone.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// Copy the pixels out of a bitmap, whatever its row order and colour depth.
fn read_bitmap(bitmap: &HBITMAP) -> Result<Thumbnail, ShellError> {
    let mut info = BITMAP::default();
    // SAFETY: `info` is as large as stated, and `bitmap` is a live bitmap handle.
    let read = unsafe {
        GetObjectW(
            (*bitmap).into(),
            size_of_u32::<BITMAP>().cast_signed(),
            Some((&raw mut info).cast()),
        )
    };
    let (width, height) = (info.bmWidth.unsigned_abs(), info.bmHeight.unsigned_abs());
    if read == 0 || width == 0 || height == 0 {
        return Err(failed("GetObjectW")(E_FAIL.into()));
    }

    // SAFETY: no pointers are involved; the result is checked and deleted on drop.
    let dc = MemoryDc(unsafe { CreateCompatibleDC(None) });
    if dc.0.is_invalid() {
        return Err(failed("CreateCompatibleDC")(E_FAIL.into()));
    }
    let mut format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of_u32::<BITMAPINFOHEADER>(),
            biWidth: width.cast_signed(),
            // Negative: the top row first.
            biHeight: -height.cast_signed(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0_u32; width as usize * height as usize];
    // SAFETY: `format` asks for `height` rows of `width` 32-bit pixels, exactly what
    // `pixels` holds; at 32 bits there is no colour table or row padding. The bitmap
    // is not selected into any device context.
    let rows = unsafe {
        GetDIBits(
            dc.0,
            *bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut format,
            DIB_RGB_COLORS,
        )
    };
    if rows.unsigned_abs() != height {
        return Err(failed("GetDIBits")(E_FAIL.into()));
    }
    Ok(Thumbnail {
        width,
        height,
        rgb: on_black(&pixels),
    })
}

/// Blend 0xAARRGGBB pixels onto black. The shell does not multiply the colours
/// with their alpha, and a bitmap without alpha has it at zero throughout.
fn on_black(pixels: &[u32]) -> Vec<u8> {
    let has_alpha = pixels.iter().any(|pixel| pixel >> 24 != 0);
    pixels
        .iter()
        .flat_map(|pixel| {
            let [blue, green, red, alpha] = pixel.to_le_bytes();
            let alpha = if has_alpha { alpha } else { u8::MAX };
            [red, green, blue].map(|channel| scale(channel, alpha))
        })
        .collect()
}

/// `channel * alpha / 255`, rounded.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the result is at most `channel`"
)]
fn scale(channel: u8, alpha: u8) -> u8 {
    ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use image::{Rgb, RgbImage, Rgba, RgbaImage};
    use tempfile::TempDir;
    use windows::{
        Win32::{
            Foundation::{DRAGDROP_S_CANCEL, S_FALSE, S_OK},
            Graphics::Gdi::{CreateDIBSection, HBITMAP},
            System::{
                Com::{
                    COINIT_MULTITHREADED, DATADIR_GET, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
                },
                DataExchange::GetClipboardFormatNameW,
                Ole::{CF_HDROP, OleGetClipboard, ReleaseStgMedium},
            },
            UI::{
                Shell::{DragQueryFileW, HDROP, SHGetPathFromIDListW},
                WindowsAndMessaging::{
                    CreateWindowExW, DestroyWindow, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW,
                    WINDOW_EX_STYLE, WINDOW_STYLE,
                },
            },
        },
        core::w,
    };

    use super::*;

    const AWKWARD_NAME: &str = "a, b & (c) ü 100%.txt";

    fn text_file(name: &str) -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        // The shell answers with long names, `TEMP` may hold short ones (`RUNNER~1`).
        let long = fs::canonicalize(dir.path()).unwrap();
        let long = long.to_str().unwrap().trim_start_matches(r"\\?\");
        let path = Path::new(long).join(name);
        fs::write(&path, "hello").unwrap();
        (dir, path)
    }

    fn hdrop_format() -> FORMATETC {
        FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0.cast_unsigned(),
        }
    }

    /// The offered formats in order; a predefined one appears as `#<number>`.
    fn format_names(data: &IDataObject) -> Vec<String> {
        // SAFETY: `data` is a live data object.
        let formats = unsafe { data.EnumFormatEtc(DATADIR_GET.0.cast_unsigned()) }.unwrap();
        let mut names = Vec::new();
        loop {
            let mut next = [FORMATETC::default()];
            // SAFETY: `next` has room for the one entry asked for.
            if unsafe { formats.Next(&mut next, None) } != S_OK {
                return names;
            }
            let format = u32::from(next[0].cfFormat);
            let mut name = [0_u16; 128];
            // SAFETY: the buffer's length is passed along with it.
            let length = unsafe { GetClipboardFormatNameW(format, &mut name) };
            names.push(match usize::try_from(length) {
                Ok(length) if length > 0 => String::from_utf16_lossy(&name[..length]),
                _ => format!("#{format}"),
            });
        }
    }

    fn dropped_files(data: &IDataObject) -> Vec<PathBuf> {
        // SAFETY: `data` is live and the format is fully filled in.
        let mut medium = unsafe { data.GetData(&hdrop_format()) }.unwrap();
        // SAFETY: TYMED_HGLOBAL was asked for, so this is the active union field.
        let drop = HDROP(unsafe { medium.u.hGlobal }.0);
        // SAFETY: `drop` is a valid HDROP until the medium is released.
        let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
        let files = (0..count)
            .map(|index| {
                let mut name = [0_u16; 1024];
                // SAFETY: as above; the buffer's length is passed along with it.
                let length = unsafe { DragQueryFileW(drop, index, Some(&mut name)) };
                PathBuf::from(String::from_utf16(&name[..length as usize]).unwrap())
            })
            .collect();
        // SAFETY: the medium came from GetData and is not used afterwards.
        unsafe { ReleaseStgMedium(&raw mut medium) };
        files
    }

    #[test]
    fn data_object_offers_the_file_and_does_not_lead_with_a_url() {
        let (_dir, path) = text_file(AWKWARD_NAME);
        let _ole = Ole::init().unwrap();
        let data = file_data_object(&path).unwrap();

        // SAFETY: `data` is live and the format is fully filled in.
        assert_eq!(unsafe { data.QueryGetData(&hdrop_format()) }, S_OK);
        assert_eq!(dropped_files(&data), [path]);

        let names = format_names(&data);
        let hdrop = names
            .iter()
            .position(|name| *name == format!("#{}", CF_HDROP.0));
        let url = names
            .iter()
            .position(|name| name.starts_with("UniformResourceLocator"));
        assert!(hdrop.is_some(), "{names:?}");
        assert!(url.is_none_or(|url| hdrop < Some(url)), "{names:?}");
    }

    #[test]
    fn data_object_accepts_forward_slashes() {
        let (_dir, path) = text_file("clip.txt");
        let _ole = Ole::init().unwrap();
        let slashes = path.to_str().unwrap().replace('\\', "/");
        let data = file_data_object(Path::new(&slashes)).unwrap();
        assert_eq!(dropped_files(&data), [path]);
    }

    #[test]
    fn a_missing_file_is_an_error_before_any_drag_or_copy() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.mp4");
        for result in [
            start_file_drag(0, &missing).map(drop),
            copy_file_to_clipboard(&missing),
            reveal(&missing),
            explorer_thumbnail(&missing, 320).map(drop),
        ] {
            let error = result.unwrap_err();
            // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
            assert!(
                matches!(
                    error,
                    ShellError::Windows {
                        code: 0x8007_0002,
                        ..
                    }
                ),
                "{error}"
            );
        }
    }

    #[test]
    fn ole_refuses_a_multithreaded_thread() {
        // SAFETY: balanced below.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
        let error = Ole::init().map(drop).unwrap_err();
        // SAFETY: balances the call above.
        unsafe { CoUninitialize() };
        assert!(error.to_string().contains("OleInitialize"), "{error}");
    }

    #[test]
    fn ole_and_com_are_left_as_they_were() {
        {
            let _outer = Ole::init().unwrap();
            let _inner = Ole::init().unwrap();
            let _com = Com::init().unwrap();
        }
        // SAFETY: balanced below.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        assert_eq!(hr, S_OK, "nothing may be left of the apartment above");
        drop(Com::init().unwrap());
        // SAFETY: balanced below.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        assert_eq!(hr, S_FALSE, "the caller's apartment has to survive");
        // SAFETY: balances the two calls above.
        unsafe {
            CoUninitialize();
            CoUninitialize();
        }
    }

    #[test]
    fn drop_effects_become_outcomes() {
        use DragOutcome::{Cancelled, Copied, Linked, Other};
        let dropped = |effect| drag_outcome(DRAGDROP_S_DROP, effect);
        assert_eq!(dropped(DROPEFFECT_COPY), Copied);
        assert_eq!(dropped(DROPEFFECT_LINK), Linked);
        assert_eq!(dropped(DROPEFFECT(2)), Other(2));
        assert_eq!(dropped(DROPEFFECT_NONE), Cancelled);
        assert_eq!(drag_outcome(DRAGDROP_S_CANCEL, DROPEFFECT_COPY), Cancelled);
    }

    #[test]
    fn points_are_packed_as_two_words() {
        assert_eq!(pack_point(POINT { x: 3, y: 2 }), 0x0002_0003);
        assert_eq!(pack_point(POINT { x: -1, y: -2 }), 0xFFFE_FFFF);
    }

    #[test]
    fn the_window_is_told_that_the_button_is_up() {
        // SAFETY: a message-only window of a system class: never visible, no input.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .unwrap();
        release_mouse_after_drag(window).unwrap();
        let mut message = MSG::default();
        // SAFETY: `message` is a valid out pointer, the window is this thread's own.
        let found = unsafe {
            PeekMessageW(
                &raw mut message,
                Some(window),
                WM_LBUTTONUP,
                WM_LBUTTONUP,
                PM_REMOVE,
            )
        };
        // SAFETY: created above on this thread.
        unsafe { DestroyWindow(window) }.unwrap();
        assert!(found.as_bool());
        assert_eq!(message.wParam, WPARAM(0));
    }

    #[test]
    fn id_lists_keep_spaces_and_commas() {
        let (_dir, path) = text_file(AWKWARD_NAME);
        let _com = Com::init().unwrap();
        let item = Pidl::parse(&shell_path(&path).unwrap()).unwrap();
        let mut buffer = [0_u16; 260];
        // SAFETY: the id list is valid, the buffer has the required MAX_PATH size.
        assert!(unsafe { SHGetPathFromIDListW(item.0, &mut buffer) }.as_bool());
        let length = buffer.iter().position(|&unit| unit == 0).unwrap();
        let shown = String::from_utf16(&buffer[..length]).unwrap();
        assert_eq!(PathBuf::from(shown), path);
    }

    #[test]
    #[ignore = "overwrites the user's clipboard"]
    fn copied_file_is_on_the_clipboard() {
        let (_dir, path) = text_file(AWKWARD_NAME);
        let _ole = Ole::init().unwrap();
        copy_file_to_clipboard(&path).unwrap();
        // SAFETY: OLE is initialised on this thread.
        let data = unsafe { OleGetClipboard() }.unwrap();
        assert_eq!(dropped_files(&data), [path]);
    }

    /// Red above, blue below, saved in the format the extension names.
    fn two_colours(name: &str, width: u32, height: u32) -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        RgbImage::from_fn(width, height, |_, y| {
            if y < height / 2 {
                Rgb([250, 10, 10])
            } else {
                Rgb([10, 10, 250])
            }
        })
        .save(&path)
        .unwrap();
        (dir, path)
    }

    fn pixel(thumbnail: &Thumbnail, x: u32, y: u32) -> [u8; 3] {
        let start = (y * thumbnail.width + x) as usize * 3;
        thumbnail.rgb[start..start + 3].try_into().unwrap()
    }

    #[track_caller]
    fn assert_close(actual: [u8; 3], expected: [u8; 3]) {
        let near = actual
            .iter()
            .zip(expected)
            .all(|(&a, b)| a.abs_diff(b) <= 12);
        assert!(near, "{actual:?} is not close to {expected:?}");
    }

    #[track_caller]
    fn assert_two_colours(thumbnail: &Thumbnail, width: u32, height: u32) {
        assert_eq!((thumbnail.width, thumbnail.height), (width, height));
        assert_eq!(thumbnail.rgb.len(), (width * height * 3) as usize);
        assert_close(pixel(thumbnail, 5, 5), [250, 10, 10]);
        assert_close(pixel(thumbnail, width - 5, height - 5), [10, 10, 250]);
    }

    #[test]
    fn thumbnail_of_a_jpeg_from_a_worker_thread() {
        let (_dir, path) = two_colours("wide, picture.jpg", 1280, 720);
        let thumbnail = std::thread::spawn(move || explorer_thumbnail(&path, 320))
            .join()
            .unwrap()
            .unwrap();
        assert_two_colours(&thumbnail, 320, 180);
    }

    #[test]
    fn thumbnail_width_also_counts_for_tall_pictures() {
        let (_dir, path) = two_colours("tall.jpg", 720, 1280);
        let thumbnail = explorer_thumbnail(&path, 360).unwrap();
        let (width, height) = (thumbnail.width, thumbnail.height);
        assert!((357..=360).contains(&width), "{width}x{height}");
        assert!(height.abs_diff(width * 16 / 9) <= 1, "{width}x{height}");
        assert_two_colours(&thumbnail, width, height);
    }

    #[test]
    fn the_second_request_never_gets_too_wide() {
        let got = |width, height| Thumbnail {
            width,
            height,
            rgb: Vec::new(),
        };
        assert_eq!(side_for_width(&got(320, 180), 320), None);
        assert_eq!(side_for_width(&got(320, 320), 320), None);
        assert_eq!(side_for_width(&got(100, 200), 320), None, "all there is");
        assert_eq!(side_for_width(&got(180, 320), 320), Some(567));
        assert_eq!(side_for_width(&got(2, 320), 320), Some(MAX_SIDE));
        // Really 79.5 to 80.5 wide, rounded to 80.
        let side = f64::from(side_for_width(&got(80, 320), 320).unwrap());
        assert!(side * 80.5 / 320.0 <= 320.0, "{side}");
    }

    #[test]
    fn alpha_blends_onto_black_unless_there_is_none() {
        assert_eq!(
            on_black(&[0x00C8_6428, 0x80C8_6428, 0xFFC8_6428]),
            [0, 0, 0, 100, 50, 20, 200, 100, 40]
        );
        assert_eq!(on_black(&[0x00C8_6428, 0]), [200, 100, 40, 0, 0, 0]);
    }

    #[test]
    fn thumbnail_is_not_enlarged() {
        let (_dir, path) = two_colours("small.jpg", 200, 100);
        assert_two_colours(&explorer_thumbnail(&path, 512).unwrap(), 200, 100);
    }

    #[test]
    fn transparent_pictures_come_out_on_black() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clear.png");
        RgbaImage::from_fn(400, 400, |x, _| {
            Rgba([200, 100, 40, if x < 200 { 0 } else { 255 }])
        })
        .save(&path)
        .unwrap();
        let thumbnail = explorer_thumbnail(&path, 200).unwrap();
        assert_close(pixel(&thumbnail, 5, 100), [0, 0, 0]);
        assert_close(pixel(&thumbnail, 195, 100), [200, 100, 40]);
    }

    #[test]
    fn a_text_file_has_no_thumbnail() {
        let (_dir, path) = text_file("notes.txt");
        let error = explorer_thumbnail(&path, 320).unwrap_err();
        assert!(error.to_string().contains("GetImage"), "{error}");
    }

    #[test]
    fn both_row_orders_are_read_from_the_top() {
        // 24 bits and three pixels wide, so the rows are padded as well.
        for height in [2, -2] {
            let format = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of_u32::<BITMAPINFOHEADER>(),
                    biWidth: 3,
                    biHeight: height,
                    biPlanes: 1,
                    biBitCount: 24,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            // SAFETY: `format` is filled in and `bits` is a valid out pointer.
            let bitmap: HBITMAP =
                unsafe { CreateDIBSection(None, &format, DIB_RGB_COLORS, &raw mut bits, None, 0) }
                    .unwrap();
            // SAFETY: the bitmap was just made and has no other owner.
            let bitmap = unsafe { Owned::new(bitmap) };
            // SAFETY: two rows of nine bytes, each padded to twelve.
            let memory = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), 24) };
            let top = if height > 0 { 12 } else { 0 };
            memory[top..top + 3].copy_from_slice(&[1, 2, 3]);

            let read = read_bitmap(&bitmap).unwrap();
            assert_eq!((read.width, read.height), (3, 2));
            assert_eq!(pixel(&read, 0, 0), [3, 2, 1], "height {height}");
            assert_eq!(pixel(&read, 0, 1), [0, 0, 0], "height {height}");
        }
    }
}
