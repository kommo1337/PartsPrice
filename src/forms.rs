use std::mem::zeroed;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};

use crate::win32::*;

const CLASS: &str = "PartsPricePropertyForm";
const COLOR_WINDOW: usize = 5;
const IDC_ARROW: usize = 32512;
const WS_OVERLAPPEDWINDOW: u32 = 0x00cf_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_EX_CLIENTEDGE: u32 = 0x200;
const WS_EX_DLGMODALFRAME: u32 = 1;
const ES_MULTILINE: u32 = 4;
const ES_AUTOVSCROLL: u32 = 0x40;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_WANTRETURN: u32 = 0x1000;
const ES_READONLY: u32 = 0x800;
const ES_PASSWORD: u32 = 0x20;
const CBS_DROPDOWNLIST: u32 = 3;
const CB_ADDSTRING: u32 = 0x143;
const CB_SETCURSEL: u32 = 0x14e;
const EM_SETLIMITTEXT: u32 = 0xc5;
const WM_CREATE: u32 = 1;
const WM_DESTROY: u32 = 2;
const WM_SIZE: u32 = 5;
const WM_CLOSE: u32 = 0x10;
const WM_SETFONT: u32 = 0x30;
const WM_COMMAND: u32 = 0x111;
const WM_GETTEXT: u32 = 0x0d;
const WM_GETTEXTLENGTH: u32 = 0x0e;
const WM_DPICHANGED: u32 = 0x2e0;
const WM_NCDESTROY: u32 = 0x82;
const GWLP_USERDATA: i32 = -21;
const SW_SHOW: i32 = 5;
const SWP_NOZORDER: u32 = 4;
const SWP_NOACTIVATE: u32 = 0x10;
const ID_OK: usize = 1;
const ID_CANCEL: usize = 2;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;
const SPI_GETWORKAREA: u32 = 48;

#[link(name = "user32")]
unsafe extern "system" {
    fn IsDialogMessageW(window: Handle, message: *mut Message) -> i32;
    fn SystemParametersInfoW(action: u32, parameter: u32, data: *mut Rect, flags: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
}

#[derive(Clone)]
pub enum FieldKind {
    Text,
    Password,
    ReadOnly,
    Multiline,
    ReadOnlyMultiline,
    Choice(Vec<String>),
}

#[derive(Clone)]
pub struct Field {
    pub label: String,
    pub value: String,
    pub kind: FieldKind,
}

impl Field {
    pub fn text(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            kind: FieldKind::Text,
        }
    }
    pub fn password(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            kind: FieldKind::Password,
        }
    }
    pub fn multiline(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            kind: FieldKind::Multiline,
        }
    }
    pub fn readonly(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            kind: FieldKind::ReadOnly,
        }
    }
    pub fn readonly_multiline(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            kind: FieldKind::ReadOnlyMultiline,
        }
    }
    pub fn choice(label: &str, value: &str, options: &'static [&'static str]) -> Self {
        Self {
            label: label.to_string(),
            value: value.to_string(),
            kind: FieldKind::Choice(options.iter().map(|option| (*option).to_string()).collect()),
        }
    }
    pub fn choice_owned(label: &str, value: &str, options: Vec<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.to_string(),
            kind: FieldKind::Choice(options),
        }
    }
}

struct Form {
    window: Handle,
    owner: Handle,
    fields: Vec<Field>,
    labels: Vec<Handle>,
    editors: Vec<Handle>,
    accept: Handle,
    cancel: Handle,
    font: Handle,
    dpi: u32,
    columns: usize,
    result: Option<Vec<String>>,
}

impl Form {
    fn new(owner: Handle, fields: Vec<Field>) -> Self {
        let dpi = unsafe { GetDpiForWindow(owner) }.max(1);
        let columns = if fields.len() <= 4 {
            1
        } else if fields.len() > 12 && dpi >= 144 {
            4
        } else if fields.len() <= 12 {
            2
        } else {
            3
        };
        Self {
            window: null_mut(),
            owner,
            fields,
            labels: Vec::new(),
            editors: Vec::new(),
            accept: null_mut(),
            cancel: null_mut(),
            font: null_mut(),
            dpi,
            columns,
            result: None,
        }
    }

    fn scale(&self, value: i32) -> i32 {
        value.saturating_mul(self.dpi as i32) / 96
    }

    fn field_extent(&self, field: &Field) -> (i32, i32) {
        if matches!(
            field.kind,
            FieldKind::Multiline | FieldKind::ReadOnlyMultiline
        ) {
            (self.scale(90), self.scale(122))
        } else {
            (self.scale(30), self.scale(58))
        }
    }

    fn desired_size(&self) -> (i32, i32) {
        let width = self.columns as i32 * self.scale(330) + self.scale(24);
        let mut heights = vec![0; self.columns];
        for (index, field) in self.fields.iter().enumerate() {
            let column = index % self.columns;
            heights[column] += self.field_extent(field).1;
        }
        let height = heights.into_iter().max().unwrap_or(0) + self.scale(76);
        (width, height)
    }

    fn control(
        &self,
        class: &str,
        text: &str,
        style: u32,
        id: usize,
        extended: u32,
    ) -> Result<Handle, String> {
        let class = wide(class);
        let text = wide(text);
        let control = unsafe {
            CreateWindowExW(
                extended,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                self.window,
                id as Handle,
                instance(),
                null_mut(),
            )
        };
        if control.is_null() {
            Err(os_error("CreateWindowExW(form)"))
        } else {
            Ok(control)
        }
    }

    fn initialize(&mut self) -> Result<(), String> {
        self.dpi = unsafe { GetDpiForWindow(self.window) }.max(1);
        self.font = crate::ui::create_font(self.dpi)?;
        for (index, field) in self.fields.iter().enumerate() {
            let label = self.control("STATIC", &field.label, 0, 0, 0)?;
            let style = match field.kind {
                FieldKind::Text => WS_TABSTOP | ES_AUTOHSCROLL,
                FieldKind::Password => WS_TABSTOP | ES_AUTOHSCROLL | ES_PASSWORD,
                FieldKind::ReadOnly => WS_TABSTOP | ES_AUTOHSCROLL | ES_READONLY,
                FieldKind::Multiline => {
                    WS_TABSTOP | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL
                }
                FieldKind::ReadOnlyMultiline => {
                    WS_TABSTOP
                        | ES_MULTILINE
                        | ES_AUTOVSCROLL
                        | ES_WANTRETURN
                        | ES_READONLY
                        | WS_VSCROLL
                }
                FieldKind::Choice(_) => WS_TABSTOP | CBS_DROPDOWNLIST,
            };
            let editor = self.control(
                if matches!(field.kind, FieldKind::Choice(_)) {
                    "COMBOBOX"
                } else {
                    "EDIT"
                },
                &field.value,
                style,
                100 + index,
                if matches!(field.kind, FieldKind::Choice(_)) {
                    0
                } else {
                    WS_EX_CLIENTEDGE
                },
            )?;
            if let FieldKind::Choice(options) = &field.kind {
                let selected = options
                    .iter()
                    .position(|option| option.as_str() == field.value)
                    .unwrap_or(0);
                for option in options.iter() {
                    let option = wide(option);
                    unsafe {
                        SendMessageW(editor, CB_ADDSTRING, 0, option.as_ptr() as isize);
                    }
                }
                unsafe {
                    SendMessageW(editor, CB_SETCURSEL, selected, 0);
                }
            } else {
                unsafe {
                    SendMessageW(editor, EM_SETLIMITTEXT, 32_000, 0);
                }
            }
            crate::accessibility::set_accessible_name(editor, &field.label)?;
            self.labels.push(label);
            self.editors.push(editor);
        }
        self.accept = self.control("BUTTON", "&Сохранить", WS_TABSTOP | 1, ID_OK, 0)?;
        self.cancel = self.control("BUTTON", "&Отмена", WS_TABSTOP, ID_CANCEL, 0)?;
        self.apply_font();
        self.layout();
        if let Some(first) = self.editors.first() {
            unsafe {
                SetFocus(*first);
            }
        }
        Ok(())
    }

    fn apply_font(&self) {
        for control in self
            .labels
            .iter()
            .chain(self.editors.iter())
            .chain([&self.accept, &self.cancel])
        {
            if !control.is_null() {
                unsafe {
                    SendMessageW(*control, WM_SETFONT, self.font as usize, 1);
                }
            }
        }
    }

    fn layout(&self) {
        let mut rectangle: Rect = unsafe { zeroed() };
        unsafe {
            GetClientRect(self.window, &mut rectangle);
        }
        let width = rectangle.right - rectangle.left;
        let height = rectangle.bottom - rectangle.top;
        let margin = self.scale(10);
        let gap = self.scale(8);
        let column_width = if self.columns == 0 {
            width
        } else {
            (width - margin * 2 - gap * (self.columns as i32 - 1)) / self.columns as i32
        };
        let mut heights = vec![margin; self.columns];
        for (index, field) in self.fields.iter().enumerate() {
            let column = index % self.columns;
            let x = margin + column as i32 * (column_width + gap);
            let y = heights[column];
            let (editor_height, extent) = self.field_extent(field);
            unsafe {
                MoveWindow(self.labels[index], x, y, column_width, self.scale(20), 1);
                MoveWindow(
                    self.editors[index],
                    x,
                    y + self.scale(22),
                    column_width,
                    editor_height,
                    1,
                );
            }
            heights[column] += extent;
        }
        let button_width = self.scale(120);
        let button_height = self.scale(30);
        let y = height - margin - button_height;
        unsafe {
            MoveWindow(
                self.cancel,
                width - margin - button_width,
                y,
                button_width,
                button_height,
                1,
            );
            MoveWindow(
                self.accept,
                width - margin * 2 - button_width * 2,
                y,
                button_width,
                button_height,
                1,
            );
        }
    }

    fn finish(&mut self, accepted: bool) {
        if accepted {
            let mut values = Vec::with_capacity(self.editors.len());
            for (editor_index, editor) in self.editors.iter().enumerate() {
                match window_text(*editor) {
                    Ok(value) => {
                        values.push(value);
                        if matches!(self.fields[editor_index].kind, FieldKind::Password) {
                            let empty = wide("");
                            unsafe { SetWindowTextW(*editor, empty.as_ptr()) };
                        }
                    }
                    Err(message) => {
                        crate::ui::report_error(&message);
                        return;
                    }
                }
            }
            self.result = Some(values);
        }
        unsafe {
            EnableWindow(self.owner, 1);
            DestroyWindow(self.window);
        }
    }

    fn change_dpi(&mut self, dpi: u32, rectangle: *const Rect) {
        self.dpi = dpi.max(1);
        if self.fields.len() > 12 {
            self.columns = if self.dpi >= 144 { 4 } else { 3 };
        }
        unsafe {
            SetWindowPos(
                self.window,
                null_mut(),
                (*rectangle).left,
                (*rectangle).top,
                (*rectangle).right - (*rectangle).left,
                (*rectangle).bottom - (*rectangle).top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if let Ok(font) = crate::ui::create_font(self.dpi) {
            let old = self.font;
            self.font = font;
            self.apply_font();
            if !old.is_null() {
                unsafe {
                    DeleteObject(old);
                }
            }
        }
        self.layout();
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        if !self.font.is_null() {
            unsafe {
                DeleteObject(self.font);
            }
        }
    }
}

fn instance() -> Handle {
    unsafe { GetModuleHandleW(null()) }
}

fn window_text(control: Handle) -> Result<String, String> {
    let length = unsafe { SendMessageW(control, WM_GETTEXTLENGTH, 0, 0) };
    if !(0..=32_000).contains(&length) {
        return Err("FORM_TEXT_LIMIT: текст поля слишком длинный".to_string());
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let written = unsafe {
        SendMessageW(
            control,
            WM_GETTEXT,
            buffer.len(),
            buffer.as_mut_ptr() as isize,
        )
    };
    if written < 0 || written > length {
        return Err("FORM_TEXT_READ".to_string());
    }
    String::from_utf16(&buffer[..written as usize])
        .map_err(|_| "FORM_UNICODE: непарный UTF-16 surrogate".to_string())
}

unsafe fn form(window: Handle) -> Option<&'static mut Form> {
    unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Form).as_mut() }
}

fn proc_inner(window: Handle, message: u32, w_param: usize, l_param: isize) -> isize {
    if message == WM_CREATE {
        let parameters = unsafe { &*(l_param as *const CreateStruct) };
        let form = unsafe { &mut *(parameters.create_params.cast::<Form>()) };
        form.window = window;
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, form as *mut Form as isize);
        }
        return match form.initialize() {
            Ok(()) => 0,
            Err(error) => {
                crate::ui::report_error(&error);
                -1
            }
        };
    }
    match message {
        WM_SIZE => {
            if let Some(form) = unsafe { form(window) } {
                form.layout();
            }
            0
        }
        WM_COMMAND => match w_param & 0xffff {
            ID_OK => {
                if let Some(form) = unsafe { form(window) } {
                    form.finish(true);
                }
                0
            }
            ID_CANCEL => {
                if let Some(form) = unsafe { form(window) } {
                    form.finish(false);
                }
                0
            }
            _ => unsafe { DefWindowProcW(window, message, w_param, l_param) },
        },
        WM_CLOSE => {
            if let Some(form) = unsafe { form(window) } {
                form.finish(false);
            }
            0
        }
        WM_DPICHANGED => {
            if let Some(form) = unsafe { form(window) } {
                form.change_dpi((w_param & 0xffff) as u32, l_param as *const Rect);
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            }
            unsafe { DefWindowProcW(window, message, w_param, l_param) }
        }
        _ => unsafe { DefWindowProcW(window, message, w_param, l_param) },
    }
}

unsafe extern "system" fn proc(
    window: Handle,
    message: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    catch_unwind(AssertUnwindSafe(|| {
        proc_inner(window, message, w_param, l_param)
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(window, message, w_param, l_param) })
}

pub fn edit(owner: Handle, title: &str, fields: Vec<Field>) -> Result<Option<Vec<String>>, String> {
    if fields.is_empty() || fields.len() > 30 {
        return Err("FORM_FIELDS: требуется 1…30 полей".to_string());
    }
    let instance = instance();
    let class = wide(CLASS);
    let window_class = WindowClass {
        style: 0,
        wnd_proc: Some(proc),
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: null_mut(),
        cursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW as *const u16) },
        background: (COLOR_WINDOW + 1) as Handle,
        menu_name: null(),
        class_name: class.as_ptr(),
    };
    if unsafe { RegisterClassW(&window_class) } == 0
        && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
    {
        return Err(os_error("RegisterClassW(property form)"));
    }
    let mut form = Box::new(Form::new(owner, fields));
    let (mut width, mut height) = form.desired_size();
    let mut work: Rect = unsafe { zeroed() };
    if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work, 0) } != 0 {
        width = width.min(work.right - work.left - 20);
        height = height.min(work.bottom - work.top - 20);
    }
    let x = work.left + ((work.right - work.left - width) / 2).max(0);
    let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
    let title = wide(title);
    unsafe {
        EnableWindow(owner, 0);
    }
    let window = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            instance,
            (&mut *form as *mut Form).cast(),
        )
    };
    if window.is_null() {
        unsafe {
            EnableWindow(owner, 1);
        }
        return Err(os_error("CreateWindowExW(property form)"));
    }
    unsafe {
        ShowWindow(window, SW_SHOW);
        UpdateWindow(window);
        SetForegroundWindow(window);
    }
    let mut message: Message = unsafe { zeroed() };
    loop {
        let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if result == -1 {
            unsafe {
                EnableWindow(owner, 1);
            }
            return Err(os_error("GetMessageW(property form)"));
        }
        if result == 0 {
            break;
        }
        if unsafe { IsDialogMessageW(window, &mut message) } != 0 {
            continue;
        }
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    unsafe {
        EnableWindow(owner, 1);
        SetForegroundWindow(owner);
    }
    Ok(form.result.take())
}
