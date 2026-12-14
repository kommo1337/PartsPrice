use std::ffi::c_void;

pub type Handle = *mut c_void;

#[repr(C)]
pub struct FileTime {
    pub low: u32,
    pub high: u32,
}

#[repr(C)]
pub struct WindowsSystemTime {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

#[repr(C)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
pub struct Message {
    pub hwnd: Handle,
    pub message: u32,
    pub w_param: usize,
    pub l_param: isize,
    pub time: u32,
    pub point: Point,
    pub private: u32,
}

#[repr(C)]
pub struct WindowClass {
    pub style: u32,
    pub wnd_proc: Option<unsafe extern "system" fn(Handle, u32, usize, isize) -> isize>,
    pub class_extra: i32,
    pub window_extra: i32,
    pub instance: Handle,
    pub icon: Handle,
    pub cursor: Handle,
    pub background: Handle,
    pub menu_name: *const u16,
    pub class_name: *const u16,
}

#[repr(C)]
pub struct CreateStruct {
    pub create_params: *mut c_void,
    pub instance: Handle,
    pub menu: Handle,
    pub parent: Handle,
    pub height: i32,
    pub width: i32,
    pub y: i32,
    pub x: i32,
    pub style: i32,
    pub name: *const u16,
    pub class: *const u16,
    pub extended_style: u32,
}

#[repr(C)]
pub struct Accelerator {
    pub virt: u8,
    pub key: u16,
    pub command: u16,
}

#[repr(C)]
pub struct NotifyHeader {
    pub window: Handle,
    pub id: usize,
    pub code: u32,
}

#[repr(C)]
pub struct ListItem {
    pub mask: u32,
    pub item: i32,
    pub sub_item: i32,
    pub state: u32,
    pub state_mask: u32,
    pub text: *mut u16,
    pub text_max: i32,
    pub image: i32,
    pub param: isize,
    pub indent: i32,
    pub group_id: i32,
    pub columns: u32,
    pub column_indices: *mut u32,
    pub column_formats: *mut i32,
    pub group: i32,
}

#[repr(C)]
pub struct ListDisplayInfo {
    pub header: NotifyHeader,
    pub item: ListItem,
}

#[repr(C)]
pub struct ListNotification {
    pub header: NotifyHeader,
    pub item: i32,
    pub sub_item: i32,
    pub new_state: u32,
    pub old_state: u32,
    pub changed: u32,
    pub point: Point,
    pub param: isize,
    pub key: u32,
}

#[repr(C)]
pub struct ListColumn {
    pub mask: u32,
    pub format: i32,
    pub width: i32,
    pub text: *mut u16,
    pub text_max: i32,
    pub sub_item: i32,
    pub image: i32,
    pub order: i32,
    pub min_width: i32,
    pub default_width: i32,
    pub ideal_width: i32,
}

#[repr(C)]
pub struct MinMaxInfo {
    pub reserved: Point,
    pub max_size: Point,
    pub max_position: Point,
    pub min_track_size: Point,
    pub max_track_size: Point,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn SystemTimeToFileTime(system: *const WindowsSystemTime, file: *mut FileTime) -> i32;
    pub fn GetModuleHandleW(module_name: *const u16) -> Handle;
    pub fn FindResourceW(module: Handle, name: *const u16, resource_type: *const u16) -> Handle;
    pub fn LoadResource(module: Handle, resource: Handle) -> Handle;
    pub fn LockResource(resource_data: Handle) -> *mut c_void;
    pub fn SizeofResource(module: Handle, resource: Handle) -> u32;
    pub fn MoveFileExW(existing: *const u16, replacement: *const u16, flags: u32) -> i32;
    pub fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
    pub fn GlobalLock(memory: Handle) -> *mut c_void;
    pub fn GlobalUnlock(memory: Handle) -> i32;
    pub fn GlobalFree(memory: Handle) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn RegisterClassW(window_class: *const WindowClass) -> u16;
    pub fn LoadCursorW(instance: Handle, cursor_name: *const u16) -> Handle;
    pub fn CreateWindowExW(
        extended_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        parameter: *mut c_void,
    ) -> Handle;
    pub fn ShowWindow(window: Handle, command: i32) -> i32;
    pub fn UpdateWindow(window: Handle) -> i32;
    pub fn GetMessageW(
        message: *mut Message,
        window: Handle,
        filter_min: u32,
        filter_max: u32,
    ) -> i32;
    pub fn TranslateMessage(message: *const Message) -> i32;
    pub fn DispatchMessageW(message: *const Message) -> isize;
    pub fn DefWindowProcW(window: Handle, message: u32, w_param: usize, l_param: isize) -> isize;
    pub fn PostQuitMessage(exit_code: i32);
    pub fn PostMessageW(window: Handle, message: u32, w_param: usize, l_param: isize) -> i32;
    pub fn CreateMenu() -> Handle;
    pub fn CreatePopupMenu() -> Handle;
    pub fn AppendMenuW(menu: Handle, flags: u32, item: usize, text: *const u16) -> i32;
    pub fn DestroyMenu(menu: Handle) -> i32;
    pub fn MessageBoxW(window: Handle, text: *const u16, caption: *const u16, kind: u32) -> i32;
    pub fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    pub fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    pub fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    pub fn GetDlgItem(window: Handle, id: i32) -> Handle;
    pub fn SendMessageW(window: Handle, message: u32, w_param: usize, l_param: isize) -> isize;
    pub fn MoveWindow(window: Handle, x: i32, y: i32, width: i32, height: i32, repaint: i32)
    -> i32;
    pub fn DestroyWindow(window: Handle) -> i32;
    pub fn SetFocus(window: Handle) -> Handle;
    pub fn GetFocus() -> Handle;
    pub fn GetKeyState(key: i32) -> i16;
    pub fn GetClientRect(window: Handle, rectangle: *mut Rect) -> i32;
    pub fn SetWindowPos(
        window: Handle,
        insert_after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    pub fn GetDpiForWindow(window: Handle) -> u32;
    pub fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    pub fn CreateAcceleratorTableW(accelerators: *const Accelerator, count: i32) -> Handle;
    pub fn DestroyAcceleratorTable(table: Handle) -> i32;
    pub fn TranslateAcceleratorW(window: Handle, table: Handle, message: *const Message) -> i32;
    pub fn InvalidateRect(window: Handle, rectangle: *const Rect, erase: i32) -> i32;
    pub fn EnableWindow(window: Handle, enable: i32) -> i32;
    pub fn SetForegroundWindow(window: Handle) -> i32;
    pub fn SetTimer(window: Handle, id: usize, milliseconds: u32, callback: Handle) -> usize;
    pub fn KillTimer(window: Handle, id: usize) -> i32;
    pub fn OpenClipboard(owner: Handle) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn SetClipboardData(format: u32, memory: Handle) -> Handle;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        charset: u32,
        output_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> Handle;
    pub fn DeleteObject(object: Handle) -> i32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    pub fn InitCommonControlsEx(controls: *const CommonControls) -> i32;
}

#[repr(C)]
pub struct CommonControls {
    pub size: u32,
    pub classes: u32,
}

pub fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub fn os_error(operation: &str) -> String {
    format!("{operation}: {}", std::io::Error::last_os_error())
}
