"""Shell-native data objects for drag & drop and clipboard (Windows, ctypes only).

Qt advertises UniformResourceLocator(W) next to CF_HDROP for URL mime data, and
some players (MPC-HC) prefer the URL format and then fail to open "file:///...".
A data object created by the shell offers exactly what Explorer offers.
"""
import ctypes
import logging
import sys
from ctypes import POINTER, byref, c_uint, c_void_p, c_wchar_p

logger = logging.getLogger(__name__)

IS_WINDOWS = sys.platform == "win32"

DROPEFFECT_COPY = 1
DROPEFFECT_LINK = 4
DRAGDROP_S_DROP = 0x00040100
DRAGDROP_S_CANCEL = 0x00040101
WM_LBUTTONUP = 0x0202


if IS_WINDOWS:
    from ctypes import wintypes

    class GUID(ctypes.Structure):
        _fields_ = [("Data1", ctypes.c_ulong), ("Data2", ctypes.c_ushort),
                    ("Data3", ctypes.c_ushort), ("Data4", ctypes.c_ubyte * 8)]

    def _guid(text):
        g = GUID()
        ole32.CLSIDFromString(text, byref(g))
        return g

    shell32 = ctypes.WinDLL("shell32")
    ole32 = ctypes.WinDLL("ole32")
    user32 = ctypes.WinDLL("user32")

    ole32.CLSIDFromString.argtypes = [c_wchar_p, c_void_p]
    ole32.CLSIDFromString.restype = ctypes.HRESULT
    shell32.SHCreateItemFromParsingName.argtypes = [
        c_wchar_p, c_void_p, c_void_p, POINTER(c_void_p)]
    shell32.SHCreateItemFromParsingName.restype = ctypes.HRESULT
    shell32.SHDoDragDrop.argtypes = [wintypes.HWND, c_void_p, c_void_p, wintypes.DWORD,
                                     POINTER(wintypes.DWORD)]
    shell32.SHDoDragDrop.restype = ctypes.c_long
    ole32.OleSetClipboard.argtypes = [c_void_p]
    ole32.OleSetClipboard.restype = ctypes.c_long
    ole32.OleFlushClipboard.argtypes = []
    ole32.OleFlushClipboard.restype = ctypes.c_long
    user32.PostMessageW.argtypes = [wintypes.HWND, c_uint, wintypes.WPARAM, wintypes.LPARAM]
    user32.PostMessageW.restype = wintypes.BOOL
    user32.GetCursorPos.argtypes = [POINTER(wintypes.POINT)]
    user32.ScreenToClient.argtypes = [wintypes.HWND, POINTER(wintypes.POINT)]

    _IID_IShellItem = "{43826D1E-E718-42EE-BC55-A1E261C37BFE}"
    _IID_IDataObject = "{0000010E-0000-0000-C000-000000000046}"
    _BHID_DataObject = "{B8C0BD9F-ED24-455C-83E6-D5390C4FE8C4}"


def vtable_call(obj, index, restype, argtypes, *args):
    """Call COM method `index` on raw interface pointer `obj`."""
    vtbl = ctypes.cast(obj, POINTER(POINTER(c_void_p))).contents
    proto = ctypes.WINFUNCTYPE(restype, c_void_p, *argtypes)
    return proto(vtbl[index])(obj, *args)


def com_release(obj):
    if obj:
        vtable_call(obj, 2, ctypes.c_ulong, [])


def create_file_data_object(path):
    """Return a raw IDataObject* (caller must com_release) for an existing file."""
    if not IS_WINDOWS:
        raise OSError("shell data objects are Windows-only")
    item = c_void_p()
    hr = shell32.SHCreateItemFromParsingName(
        path, None, byref(_guid(_IID_IShellItem)), byref(item))
    if hr < 0 or not item:
        raise OSError(f"SHCreateItemFromParsingName failed: 0x{hr & 0xFFFFFFFF:08X}")
    try:
        data = c_void_p()
        hr = vtable_call(item, 3, ctypes.c_long,
                         [c_void_p, c_void_p, c_void_p, POINTER(c_void_p)],
                         None, byref(_guid(_BHID_DataObject)),
                         byref(_guid(_IID_IDataObject)), byref(data))
        if hr < 0 or not data:
            raise OSError(f"BindToHandler(BHID_DataObject) failed: 0x{hr & 0xFFFFFFFF:08X}")
        return data
    finally:
        com_release(item)


def _release_mouse_after_drag(hwnd):
    """The OLE loop eats the button-up; tell Qt the left button is released."""
    pt = wintypes.POINT()
    user32.GetCursorPos(byref(pt))
    user32.ScreenToClient(hwnd, byref(pt))
    lparam = (pt.y & 0xFFFF) << 16 | (pt.x & 0xFFFF)
    user32.PostMessageW(hwnd, WM_LBUTTONUP, 0, lparam)


def start_file_drag(hwnd, path):
    """Drag `path` with a shell data object. Returns the drop effect (0 = cancelled)
    or None when the drag could not be started (caller should fall back)."""
    if not IS_WINDOWS:
        return None
    try:
        data = create_file_data_object(path)
    except (OSError, ctypes.ArgumentError):
        logger.warning("Shell data object failed for %s", path, exc_info=True)
        return None
    try:
        effect = wintypes.DWORD(0)
        logger.info("SHDoDragDrop start: %s", path)
        hr = shell32.SHDoDragDrop(
            hwnd, data, None, DROPEFFECT_COPY | DROPEFFECT_LINK, byref(effect))
        logger.info("SHDoDragDrop end: hr=0x%08X effect=%d", hr & 0xFFFFFFFF, effect.value)
        try:
            _release_mouse_after_drag(hwnd)
        except Exception:
            logger.warning("Could not release mouse after drag", exc_info=True)
        if hr < 0:
            logger.warning("SHDoDragDrop failed: 0x%08X", hr & 0xFFFFFFFF)
            return None
        return effect.value if hr == DRAGDROP_S_DROP else 0
    finally:
        com_release(data)


def copy_file_to_clipboard(path):
    """Put the file on the clipboard like Explorer's Copy. False -> use the Qt fallback."""
    if not IS_WINDOWS:
        return False
    try:
        data = create_file_data_object(path)
    except (OSError, ctypes.ArgumentError):
        logger.warning("Shell data object failed for %s", path, exc_info=True)
        return False
    try:
        hr = ole32.OleSetClipboard(data)
        logger.info("OleSetClipboard: hr=0x%08X for %s", hr & 0xFFFFFFFF, path)
        if hr < 0:
            return False
        hr = ole32.OleFlushClipboard()
        logger.info("OleFlushClipboard: hr=0x%08X", hr & 0xFFFFFFFF)
        return True
    finally:
        com_release(data)
