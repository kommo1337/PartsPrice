use std::mem::{size_of, zeroed};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::win32::*;

pub const WINDOW_CLASS: &str = "PartsPriceWindow";
pub const WM_APP_ACTIVATE: u32 = 0x8001;
const WM_APP_WORKER: u32 = 0x8002;

const CW_USEDEFAULT: i32 = i32::MIN;
const COLOR_WINDOW: usize = 5;
const IDC_ARROW: usize = 32512;
const SW_SHOW: i32 = 5;
const SW_RESTORE: i32 = 9;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const FVIRTKEY: u8 = 0x01;
const FCONTROL: u8 = 0x08;
const FSHIFT: u8 = 0x04;
const VK_RETURN: usize = 0x0d;
const VK_ESCAPE: usize = 0x1b;
const VK_HOME: usize = 0x24;
const VK_END: usize = 0x23;
const VK_PRIOR: usize = 0x21;
const VK_NEXT: usize = 0x22;
const VK_LEFT: usize = 0x25;
const VK_UP: usize = 0x26;
const VK_RIGHT: usize = 0x27;
const VK_DOWN: usize = 0x28;

const WS_OVERLAPPEDWINDOW: u32 = 0x00cf_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_GROUP: u32 = 0x0002_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const ES_MULTILINE: u32 = 0x0000_0004;
const ES_AUTOVSCROLL: u32 = 0x0000_0040;
const ES_READONLY: u32 = 0x0000_0800;
const ES_AUTOHSCROLL: u32 = 0x0000_0080;
const BS_PUSHBUTTON: u32 = 0;
const BS_DEFPUSHBUTTON: u32 = 1;
const LVS_REPORT: u32 = 0x0001;
const LVS_OWNERDATA: u32 = 0x1000;
const LVS_SHOWSELALWAYS: u32 = 0x0008;
const LVS_SINGLESEL: u32 = 0x0004;
const LVS_EX_FULLROWSELECT: u32 = 0x0020;
const LVS_EX_GRIDLINES: u32 = 0x0001;
const LVS_EX_DOUBLEBUFFER: u32 = 0x0001_0000;

const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_SETFOCUS: u32 = 0x0007;
const WM_CLOSE: u32 = 0x0010;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_SETFONT: u32 = 0x0030;
const WM_NOTIFY: u32 = 0x004e;
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const WM_DPICHANGED: u32 = 0x02e0;
const WM_KEYDOWN: u32 = 0x0100;
const WM_NCDESTROY: u32 = 0x0082;
const EM_SETLIMITTEXT: u32 = 0x00c5;
const GWLP_USERDATA: i32 = -21;
const LVIF_TEXT: u32 = 0x0001;
const LVIS_SELECTED: u32 = 0x0002;
const LVIS_FOCUSED: u32 = 0x0001;
const LVCF_TEXT: u32 = 0x0004;
const LVCF_WIDTH: u32 = 0x0002;
const LVCF_SUBITEM: u32 = 0x0008;
const LVCF_FMT: u32 = 0x0001;
const LVCFMT_RIGHT: i32 = 1;
const LVM_FIRST: u32 = 0x1000;
const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = LVM_FIRST + 54;
const LVM_INSERTCOLUMNW: u32 = LVM_FIRST + 97;
const LVM_SETITEMCOUNT: u32 = LVM_FIRST + 47;
const LVM_SETCOLUMNWIDTH: u32 = LVM_FIRST + 30;
const LVM_SETITEMSTATE: u32 = LVM_FIRST + 43;
const LVN_FIRST: u32 = -100i32 as u32;
const LVN_GETDISPINFOW: u32 = LVN_FIRST.wrapping_sub(77);
const LVN_COLUMNCLICK: u32 = LVN_FIRST.wrapping_sub(8);
const LVN_ITEMCHANGED: u32 = LVN_FIRST.wrapping_sub(1);
const HDN_ENDTRACKW: u32 = (-327i32) as u32;
const PBM_SETRANGE32: u32 = 0x0406;
const PBM_SETPOS: u32 = 0x0402;

const MF_STRING: u32 = 0x0000;
const MF_POPUP: u32 = 0x0010;
const MB_OK: u32 = 0x0000;
const MB_ICONERROR: u32 = 0x0010;
const MB_ICONINFORMATION: u32 = 0x0040;
const MB_ICONQUESTION: u32 = 0x0020;
const MB_YESNO: u32 = 0x0004;
const IDYES: i32 = 6;
const MF_BYCOMMAND: u32 = 0;
const MF_CHECKED: u32 = 8;
const MF_UNCHECKED: u32 = 0;

pub const ID_LICENSES: usize = 1001;
const ID_ABOUT: usize = 1002;
const ID_START: usize = 1101;
const ID_CANCEL: usize = 1102;
const ID_DEMO: usize = 1103;
const ID_HOME: usize = 1104;
const ID_COPY: usize = 1106;
const ID_PDF: usize = 1107;
const ID_STOCK: usize = 1108;
const ID_PRICE: usize = 1109;
const ID_DELAY: usize = 1110;
const ID_MANUAL: usize = 1111;
const ID_ANALOG: usize = 1112;
const ID_LINKS: usize = 1113;
const ID_PRIMARY: usize = 1114;
const ID_ALTERNATIVE: usize = 1115;
const ID_SAVE: usize = 1116;
const ID_ISSUE: usize = 1117;
const ID_METADATA: usize = 1118;
const ID_NEW_VERSION: usize = 1119;
const ID_VERSIONS: usize = 1120;
const ID_OPTION: usize = 1121;
const ID_STOCK_ISSUED: usize = 1122;
const ID_CLOSE_PROPOSAL: usize = 1123;
const ID_CANCEL_PROPOSAL: usize = 1124;
const ID_RULES: usize = 1125;
const ID_RECALC_MANUAL: usize = 1126;
const ID_FILTER_EXACT: usize = 1127;
const ID_FILTER_ANALOG: usize = 1128;
const ID_FILTER_STOCK: usize = 1129;
const ID_FILTER_SOURCE: usize = 1130;
const ID_FILTER_PRICE: usize = 1131;
const ID_FILTER_DELIVERY: usize = 1132;
const ID_FILTER_CLEAR: usize = 1133;
const ID_COPY_NUMBER: usize = 1134;
const ID_CLIENT_COPY: usize = 1135;
const ID_TEXT: usize = 1136;
const ID_HISTORY: usize = 1137;
const ID_HISTORY_NEXT: usize = 1138;
const ID_HISTORY_FILTERS: usize = 1139;
const ID_HISTORY_OPEN: usize = 1140;
const ID_HISTORY_DELETE: usize = 1141;
const ID_BACKUP: usize = 1142;
const ID_BACKUPS: usize = 1143;
const ID_RESTORE: usize = 1144;
const ID_ORGANIZATION: usize = 1145;
const ID_SECRET: usize = 1146;
const ID_ANONYMIZE: usize = 1147;
const ID_DIAGNOSTIC: usize = 1148;
const ID_SAVE_DIAGNOSTIC: usize = 1149;
const ID_RESET_UI: usize = 1150;
const ID_RECENT: usize = 1151;
const ID_GROUP_TOGGLE: usize = 1152;
const ID_ORDERS: usize = 1153;
const ID_INPUT_MODE: usize = 1154;
const ID_SOURCES: usize = 1155;
const ID_SOURCE_CHECK: usize = 1156;
const ID_SOURCE_ENABLE: usize = 1157;
const ID_SOURCE_DISABLE: usize = 1158;
const ID_SOURCE_CAPABILITY: usize = 1159;
const ID_SOURCE_FALLBACK: usize = 1160;
const ID_SOURCE_RETRY: usize = 1161;
const NOTICES_RESOURCE_ID: usize = 1000;
const RT_RCDATA: usize = 10;
const DEMO_ROWS: usize = 5000;
const ICC_LISTVIEW_CLASSES: u32 = 0x0001;
const ICC_PROGRESS_CLASS: u32 = 0x0020;
const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 0x0002;
const DEFAULT_CHARSET: u32 = 1;
const CLEARTYPE_QUALITY: u32 = 5;
const CBS_DROPDOWNLIST: u32 = 0x0003;
const CB_ADDSTRING: u32 = 0x0143;
const CB_SETCURSEL: u32 = 0x014e;
const CB_GETCURSEL: u32 = 0x0147;
const ES_WANTRETURN: u32 = 0x1000;
const EN_CHANGE: usize = 0x0300;
const EN_KILLFOCUS: usize = 0x0200;
const GROUP_ROW: u32 = 0x8000_0000;
const COLUMN_WIDTHS: [i32; 15] = [
    60, 120, 160, 110, 160, 180, 100, 120, 120, 170, 110, 100, 140, 260, 230,
];

#[derive(Default)]
struct Controls {
    input_label: Handle,
    input: Handle,
    number_type: Handle,
    search_mode: Handle,
    stock: Handle,
    price: Handle,
    apply_price: Handle,
    start: Handle,
    cancel: Handle,
    demo: Handle,
    status_label: Handle,
    status: Handle,
    total: Handle,
    progress: Handle,
    list_label: Handle,
    list: Handle,
    notices: Handle,
    home: Handle,
}

struct Worker {
    cancel: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn stop(&mut self) {
        let (lock, wake) = &*self.cancel;
        if let Ok(mut cancelled) = lock.lock() {
            *cancelled = true;
            wake.notify_all();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

enum Job {
    Pdf {
        destination: std::path::PathBuf,
        version_id: [u8; 16],
        document: crate::pdf::ClientDocument,
    },
    Text {
        destination: std::path::PathBuf,
        version_id: [u8; 16],
        document: crate::pdf::ClientDocument,
    },
    Backup {
        only_if_changed: bool,
    },
    Delay,
    Sort {
        column: i32,
        ascending: bool,
        indices: Vec<u32>,
    },
    StockImport(std::path::PathBuf),
    SourceCheck([u8; 16]),
    StockSearch {
        batch: crate::input::Batch,
        number_type: crate::input::NumberType,
        include_analogs: bool,
    },
}

enum WorkerMessage {
    PdfReady {
        receipt: crate::pdf::PdfReceipt,
        version_id: [u8; 16],
    },
    TextReady {
        receipt: crate::client::ExportReceipt,
        version_id: [u8; 16],
    },
    BackupReady(Result<Option<std::path::PathBuf>, String>),
    Progress(usize),
    Finished(String),
    Sorted {
        indices: Vec<u32>,
        elapsed_us: u128,
    },
    StockReady(Result<crate::db::StockSearchResult, String>),
    StockImported(Result<String, String>),
    SourceChecked(Result<crate::sources::CheckResult, String>),
}

#[derive(Default)]
struct Filters {
    exact_only: bool,
    analogs_only: bool,
    in_stock_only: bool,
    source: Option<String>,
    maximum_price: Option<i64>,
    maximum_delivery: Option<(i64, crate::offers::DeliveryUnit)>,
}

struct App {
    storage: Arc<Mutex<crate::db::Storage>>,
    draft: crate::proposals::Draft,
    filters: Filters,
    stock_view: bool,
    fixture: Option<bool>,
    job_is_pdf: bool,
    window: Handle,
    controls: Controls,
    font: Handle,
    dpi: u32,
    worker: Option<Worker>,
    receiver: Option<Receiver<WorkerMessage>>,
    generation: u64,
    indices: Vec<u32>,
    selected_id: Option<u32>,
    sort_column: i32,
    sort_ascending: bool,
    history_mode: bool,
    history_filter: crate::history::Filter,
    history_rows: Vec<crate::history::Header>,
    history_cursor: Option<crate::history::Cursor>,
    export_override: Option<[u8; 16]>,
    collapsed_groups: std::collections::HashSet<[u8; 16]>,
    column_widths: [i32; 15],
    editor_cache: String,
    recovery_dirty: bool,
    recovery_due: Option<Instant>,
    autosave_worker: Option<Worker>,
    autosave_receiver: Option<Receiver<Result<i64, String>>>,
    suspend_dirty: bool,
    diagnostic_preview: Option<String>,
    multiline_input: bool,
    online_search: Option<crate::coordinator::Search>,
    online_receiver: Option<Receiver<crate::coordinator::Event>>,
    online_sender: Option<mpsc::Sender<crate::coordinator::Event>>,
    online_view: crate::coordinator::View,
    online_override: Option<Vec<crate::coordinator::SearchSource>>,
}

impl App {
    fn new(storage: crate::db::Storage, fixture: Option<bool>) -> Self {
        Self {
            storage: Arc::new(Mutex::new(storage)),
            draft: crate::proposals::Draft::new(Vec::new(), Vec::new()),
            filters: Filters::default(),
            stock_view: false,
            fixture,
            job_is_pdf: false,
            window: null_mut(),
            controls: Controls::default(),
            font: null_mut(),
            dpi: 96,
            worker: None,
            receiver: None,
            generation: 0,
            indices: Vec::new(),
            selected_id: None,
            sort_column: 0,
            sort_ascending: true,
            history_mode: false,
            history_filter: crate::history::Filter {
                page_size: 100,
                ..Default::default()
            },
            history_rows: Vec::new(),
            history_cursor: None,
            export_override: None,
            collapsed_groups: std::collections::HashSet::new(),
            column_widths: COLUMN_WIDTHS,
            editor_cache: String::new(),
            recovery_dirty: false,
            recovery_due: None,
            autosave_worker: None,
            autosave_receiver: None,
            suspend_dirty: false,
            diagnostic_preview: None,
            multiline_input: true,
            online_search: None,
            online_receiver: None,
            online_sender: None,
            online_view: crate::coordinator::View::default(),
            online_override: None,
        }
    }

    fn selected_stable_id(&self) -> Option<u32> {
        let native =
            unsafe { SendMessageW(self.controls.list, 0x100c, -1isize as usize, 2) } as i32;
        if native >= 0 {
            self.indices
                .get(native as usize)
                .copied()
                .or(self.selected_id)
        } else {
            self.selected_id
        }
    }

    fn focus_next(&self, reverse: bool) {
        let controls = if self.controls.notices.is_null() {
            vec![
                self.controls.input,
                self.controls.number_type,
                self.controls.search_mode,
                self.controls.stock,
                self.controls.price,
                self.controls.apply_price,
                self.controls.start,
                self.controls.cancel,
                self.controls.demo,
                self.controls.list,
            ]
        } else {
            vec![self.controls.home, self.controls.notices]
        };
        let focus = unsafe { GetFocus() };
        let current = controls
            .iter()
            .position(|control| *control == focus)
            .unwrap_or(0);
        let next = if reverse {
            (current + controls.len() - 1) % controls.len()
        } else {
            (current + 1) % controls.len()
        };
        if !controls[next].is_null() {
            unsafe {
                SetFocus(controls[next]);
            }
        }
    }

    fn scale(&self, value: i32) -> i32 {
        value.saturating_mul(self.dpi as i32) / 96
    }

    fn create_control(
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
            Err(os_error("CreateWindowExW(control)"))
        } else {
            Ok(control)
        }
    }

    fn initialize(&mut self) -> Result<(), String> {
        self.suspend_dirty = true;
        self.dpi = unsafe { GetDpiForWindow(self.window) };
        if self.dpi == 0 {
            self.dpi = 96;
        }
        self.font = create_font(self.dpi)?;
        self.controls.input_label = self.create_control(
            "STATIC",
            "&Номера деталей (Ctrl+Enter — поиск; номер<TAB>количество или номер;количество):",
            WS_GROUP,
            0,
            0,
        )?;
        self.controls.input = self.create_control(
            "EDIT",
            "",
            WS_TABSTOP | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL,
            1201,
            WS_EX_CLIENTEDGE,
        )?;
        self.controls.number_type = self.create_control(
            "COMBOBOX",
            "Тип номера",
            WS_TABSTOP | CBS_DROPDOWNLIST,
            1206,
            0,
        )?;
        self.controls.search_mode = self.create_control(
            "COMBOBOX",
            "Режим поиска",
            WS_TABSTOP | CBS_DROPDOWNLIST,
            1208,
            0,
        )?;
        self.controls.stock = self.create_control(
            "BUTTON",
            "&Склад: sklad.db…",
            WS_TABSTOP | BS_PUSHBUTTON,
            ID_STOCK,
            0,
        )?;
        self.controls.price = self.create_control(
            "EDIT",
            "",
            WS_TABSTOP | ES_AUTOHSCROLL,
            1207,
            WS_EX_CLIENTEDGE,
        )?;
        self.controls.apply_price = self.create_control(
            "BUTTON",
            "&Ручная цена",
            WS_TABSTOP | BS_PUSHBUTTON,
            ID_PRICE,
            0,
        )?;
        self.controls.start = self.create_control(
            "BUTTON",
            "&Искать склад",
            WS_TABSTOP | BS_DEFPUSHBUTTON,
            ID_START,
            0,
        )?;
        self.controls.cancel = self.create_control(
            "BUTTON",
            "&Отмена (Esc)",
            WS_TABSTOP | BS_PUSHBUTTON,
            ID_CANCEL,
            0,
        )?;
        self.controls.demo = self.create_control(
            "BUTTON",
            "&Технические 5000 строк",
            WS_TABSTOP | BS_PUSHBUTTON,
            ID_DEMO,
            0,
        )?;
        self.controls.status_label = self.create_control("STATIC", "Состояние:", 0, 0, 0)?;
        self.controls.status = self.create_control(
            "STATIC",
            "Готово. Выберите sklad.db; сеть не используется.",
            0,
            1205,
            0,
        )?;
        self.controls.total = self.create_control(
            "STATIC",
            "Итого по выбранным вариантам: 0.00 RUB; Выбрано 0 из 0 групп",
            0,
            1209,
            0,
        )?;
        self.controls.progress =
            self.create_control("msctls_progress32", "Прогресс фоновой операции", 0, 1202, 0)?;
        self.controls.list_label = self.create_control(
            "STATIC",
            "&Результаты (группы сохраняются независимо):",
            0,
            0,
            0,
        )?;
        self.controls.list = self.create_control(
            "SysListView32",
            "Технические строки",
            WS_TABSTOP
                | WS_VSCROLL
                | WS_GROUP
                | LVS_REPORT
                | LVS_OWNERDATA
                | LVS_SHOWSELALWAYS
                | LVS_SINGLESEL,
            1203,
            WS_EX_CLIENTEDGE,
        )?;
        unsafe {
            SendMessageW(self.controls.progress, PBM_SETRANGE32, 0, 100);
            SendMessageW(
                self.controls.list,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                0,
                (LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES | LVS_EX_DOUBLEBUFFER) as isize,
            );
            SendMessageW(self.controls.input, EM_SETLIMITTEXT, 52_000, 0);
            for number_type in ["Авто", "OEM", "ARTICLE", "ANALOG", "SUPPLIER"] {
                let value = wide(number_type);
                SendMessageW(
                    self.controls.number_type,
                    CB_ADDSTRING,
                    0,
                    value.as_ptr() as isize,
                );
            }
            SendMessageW(self.controls.number_type, CB_SETCURSEL, 0, 0);
            for mode in ["Только совпадения", "Оригинал и прямые аналоги"]
            {
                let value = wide(mode);
                SendMessageW(
                    self.controls.search_mode,
                    CB_ADDSTRING,
                    0,
                    value.as_ptr() as isize,
                );
            }
            SendMessageW(self.controls.search_mode, CB_SETCURSEL, 0, 0);
        }
        for (index, (heading, width, format)) in [
            ("Группа", 60, LVCFMT_RIGHT),
            ("Источник", 120, 0),
            ("Совпадение", 160, 0),
            ("Бренд", 110, 0),
            ("Номер", 160, 0),
            ("Наименование", 180, 0),
            ("Наличие", 100, 0),
            ("Склад", 120, 0),
            ("Срок", 120, 0),
            ("Закупка / basis", 170, 0),
            ("Продажа", 110, 0),
            ("MOQ / step", 100, 0),
            ("Наблюдение UTC ms", 140, 0),
            ("Диагностика / provenance", 260, 0),
            ("Выбор / заказ / маржа", 230, 0),
        ]
        .iter()
        .enumerate()
        {
            let mut heading = wide(heading);
            let mut column = ListColumn {
                mask: LVCF_FMT | LVCF_WIDTH | LVCF_TEXT | LVCF_SUBITEM,
                format: *format,
                width: self.scale(*width),
                text: heading.as_mut_ptr(),
                text_max: heading.len() as i32,
                sub_item: index as i32,
                image: 0,
                order: index as i32,
                min_width: 0,
                default_width: 0,
                ideal_width: 0,
            };
            if unsafe {
                SendMessageW(
                    self.controls.list,
                    LVM_INSERTCOLUMNW,
                    index,
                    &mut column as *mut _ as isize,
                )
            } == -1
            {
                return Err("LVM_INSERTCOLUMNW failed".to_string());
            }
        }
        crate::accessibility::set_accessible_name(
            self.controls.input,
            "Номера деталей. Ctrl+Enter запускает локальный поиск склада",
        )?;
        crate::accessibility::set_accessible_name(
            self.controls.progress,
            "Прогресс фоновой операции",
        )?;
        crate::accessibility::set_accessible_name(
            self.controls.number_type,
            "Тип номера: Авто, OEM, ARTICLE, ANALOG или SUPPLIER",
        )?;
        crate::accessibility::set_accessible_name(
            self.controls.search_mode,
            "Режим: только совпадения либо оригинал и прямые аналоги без транзитивности",
        )?;
        crate::accessibility::set_accessible_name(
            self.controls.price,
            "Ручная продажная цена выбранной складской строки в рублях",
        )?;
        crate::accessibility::set_accessible_name(
            self.controls.list,
            "Результаты локального складского поиска",
        )?;
        if let Some(limit) = self.fixture {
            let text = if limit {
                (1..=101)
                    .map(|value| format!("N{value}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                "Toyota 17801-F0060\nToyota17801F0060;2\n\n---".to_string()
            };
            set_editor_text(self.controls.input, &text)?;
            if !limit {
                set_editor_text(self.controls.price, "123.45")?;
            }
        }
        self.editor_cache = control_text(self.controls.input)?;
        self.load_ui_settings()?;
        set_menu_check(self.window, ID_INPUT_MODE, self.multiline_input);
        self.apply_font();
        self.layout();
        unsafe {
            SetFocus(self.controls.input);
            if SetTimer(self.window, 1, 100, null_mut()) == 0 {
                return Err(os_error("SetTimer(recovery)"));
            }
        }
        self.suspend_dirty = false;
        self.offer_recovery();
        Ok(())
    }

    fn apply_font(&self) {
        for control in [
            self.controls.input_label,
            self.controls.input,
            self.controls.number_type,
            self.controls.search_mode,
            self.controls.stock,
            self.controls.price,
            self.controls.apply_price,
            self.controls.start,
            self.controls.cancel,
            self.controls.demo,
            self.controls.status_label,
            self.controls.status,
            self.controls.total,
            self.controls.progress,
            self.controls.list_label,
            self.controls.list,
            self.controls.notices,
            self.controls.home,
        ] {
            if !control.is_null() {
                unsafe {
                    SendMessageW(control, WM_SETFONT, self.font as usize, 1);
                }
            }
        }
    }

    fn layout(&self) {
        let mut rectangle = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            GetClientRect(self.window, &mut rectangle);
        }
        let width = (rectangle.right - rectangle.left).max(0);
        let height = (rectangle.bottom - rectangle.top).max(0);
        let margin = self.scale(12);
        let gap = self.scale(8);
        let input_label_height = self.scale(22);
        let input_height = self.scale(30);
        let start_width = self.scale(120);
        let cancel_width = self.scale(105);
        let demo_width = self.scale(170);
        let status_label_width = self.scale(78);
        let input_width = (width - margin * 2).max(self.scale(80));
        let right = width - margin;
        unsafe {
            if !self.controls.notices.is_null() {
                MoveWindow(
                    self.controls.home,
                    margin,
                    margin,
                    self.scale(150),
                    input_height,
                    1,
                );
                MoveWindow(
                    self.controls.notices,
                    0,
                    margin * 2 + input_height,
                    width,
                    (height - margin * 3 - input_height).max(0),
                    1,
                );
                return;
            }
            MoveWindow(
                self.controls.input_label,
                margin,
                margin,
                (width - margin * 2).max(0),
                input_label_height,
                1,
            );
            let input_y = margin + input_label_height;
            MoveWindow(
                self.controls.input,
                margin,
                input_y,
                input_width,
                self.scale(82),
                1,
            );
            let buttons_y = input_y + self.scale(82) + gap;
            let type_width = self.scale(90);
            let mode_width = self.scale(160);
            let stock_width = self.scale(145);
            MoveWindow(
                self.controls.number_type,
                margin,
                buttons_y,
                type_width,
                input_height,
                1,
            );
            MoveWindow(
                self.controls.search_mode,
                margin + type_width + gap,
                buttons_y,
                mode_width,
                input_height,
                1,
            );
            MoveWindow(
                self.controls.stock,
                margin + type_width + mode_width + gap * 2,
                buttons_y,
                stock_width,
                input_height,
                1,
            );
            MoveWindow(
                self.controls.demo,
                right - demo_width,
                buttons_y,
                demo_width,
                input_height,
                1,
            );
            MoveWindow(
                self.controls.cancel,
                right - demo_width - gap - cancel_width,
                buttons_y,
                cancel_width,
                input_height,
                1,
            );
            MoveWindow(
                self.controls.start,
                right - demo_width - gap * 2 - cancel_width - start_width,
                buttons_y,
                start_width,
                input_height,
                1,
            );
            let status_y = buttons_y + input_height + gap;
            MoveWindow(
                self.controls.status_label,
                margin,
                status_y,
                status_label_width,
                input_height,
                1,
            );
            MoveWindow(
                self.controls.status,
                margin + status_label_width,
                status_y,
                (width - margin * 2 - status_label_width).max(0),
                input_height,
                1,
            );
            let progress_y = status_y + input_height + gap;
            MoveWindow(
                self.controls.progress,
                margin,
                progress_y,
                (width - margin * 2).max(0),
                self.scale(12),
                1,
            );
            let list_label_y = progress_y + self.scale(16);
            MoveWindow(
                self.controls.list_label,
                margin,
                list_label_y,
                (width - margin * 2 - self.scale(230)).max(self.scale(80)),
                self.scale(20),
                1,
            );
            MoveWindow(
                self.controls.price,
                right - self.scale(215),
                list_label_y - self.scale(3),
                self.scale(100),
                input_height,
                1,
            );
            MoveWindow(
                self.controls.apply_price,
                right - self.scale(110),
                list_label_y - self.scale(3),
                self.scale(110),
                input_height,
                1,
            );
            let list_y = list_label_y + self.scale(34);
            let total_height = self.scale(28);
            let list_bottom = height - margin - total_height - gap;
            MoveWindow(
                self.controls.list,
                margin,
                list_y,
                (width - margin * 2).max(0),
                (list_bottom - list_y).max(0),
                1,
            );
            MoveWindow(
                self.controls.total,
                margin,
                height - margin - total_height,
                (width - margin * 2).max(0),
                total_height,
                1,
            );
        }
    }

    fn set_status(&self, text: &str) {
        let text = wide(&crate::errors::present(text));
        unsafe {
            SetWindowTextW(self.controls.status, text.as_ptr());
        }
    }

    fn start_job(&mut self, job: Job, status: &str) {
        self.finish_worker();
        self.job_is_pdf = matches!(job, Job::Pdf { .. });
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let cancel = Arc::new((Mutex::new(false), Condvar::new()));
        let worker_cancel = Arc::clone(&cancel);
        let (sender, receiver) = mpsc::channel();
        let window = self.window as usize;
        let storage = Arc::clone(&self.storage);
        let thread = thread::Builder::new()
            .name("partsprice-prototype".to_string())
            .spawn(move || {
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    run_job(job, &worker_cancel, &sender, &storage)
                }));
                if outcome.is_err() {
                    let _ = sender.send(WorkerMessage::Finished(
                        "Ошибка фоновой операции; интерфейс продолжает работать.".to_string(),
                    ));
                }
                unsafe {
                    PostMessageW(window as Handle, WM_APP_WORKER, generation as usize, 0);
                }
            });
        match thread {
            Ok(thread) => {
                self.worker = Some(Worker {
                    cancel,
                    thread: Some(thread),
                });
                self.receiver = Some(receiver);
                unsafe {
                    SendMessageW(self.controls.progress, PBM_SETPOS, 0, 0);
                    EnableWindow(self.controls.cancel, 1);
                }
                self.set_status(status);
            }
            Err(error) => self.set_status(&format!("Не удалось создать worker: {error}")),
        }
    }

    fn register_pdf(&self, receipt: crate::pdf::PdfReceipt, version_id: [u8; 16]) -> String {
        let export = crate::client::ExportReceipt {
            path: receipt.path.clone(),
            sha256: receipt.sha256,
            size_bytes: receipt.size_bytes,
        };
        match self.storage.lock() {
            Ok(storage) => match crate::client::register(&storage, version_id, &export) {
                Ok(()) => format!(
                    "PDF: {} страниц; SHA-256 {}; {} байт; зарегистрирован для выданной версии.",
                    receipt.pages,
                    crate::sha256::hex(&receipt.sha256),
                    receipt.size_bytes
                ),
                Err(error) => {
                    let _ = std::fs::remove_file(&receipt.path);
                    format!("PDF не зарегистрирован; новый файл удалён: {error}")
                }
            },
            Err(_) => "PDF не зарегистрирован: хранилище недоступно".to_string(),
        }
    }

    fn finish_worker(&mut self) -> Option<String> {
        self.worker.take();
        let mut status = None;
        if let Some(receiver) = self.receiver.take() {
            for message in receiver.try_iter() {
                match message {
                    WorkerMessage::PdfReady {
                        receipt,
                        version_id,
                    } => {
                        status = Some(self.register_pdf(receipt, version_id));
                    }
                    WorkerMessage::TextReady {
                        receipt,
                        version_id,
                    } => {
                        status = Some(match self.storage.lock() {
                            Ok(storage) => {
                                match crate::client::register(&storage, version_id, &receipt) {
                                    Ok(()) => format!(
                                        "Текст зарегистрирован: {}; SHA-256 {}.",
                                        receipt.path.display(),
                                        crate::sha256::hex(&receipt.sha256)
                                    ),
                                    Err(error) => {
                                        let _ = std::fs::remove_file(&receipt.path);
                                        format!(
                                            "Текст не зарегистрирован; новый файл удалён: {error}"
                                        )
                                    }
                                }
                            }
                            Err(_) => "Текст не зарегистрирован: хранилище недоступно".to_string(),
                        });
                    }
                    _ => {}
                }
            }
        }
        self.job_is_pdf = false;
        status
    }

    fn start_pdf(&mut self) {
        let stored = match self.current_client_document() {
            Ok(Some(document)) => document,
            Ok(None) => {
                self.set_status(
                    "PDF доступен только для активной либо явно открытой выданной версии.",
                );
                return;
            }
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let name = format!(
            "{}-v{}.pdf",
            stored.document.number, stored.document.version
        );
        let Some(destination) =
            (match choose_save_file(self.window, "Сохранить клиентский PDF", &name, "pdf")
            {
                Ok(value) => value,
                Err(error) => {
                    self.set_status(&error);
                    return;
                }
            })
        else {
            return;
        };
        self.start_job(
            Job::Pdf {
                destination,
                version_id: stored.version_id,
                document: stored.document,
            },
            "Клиентский PDF создаётся вне UI-потока; предложение остаётся доступным…",
        );
    }

    fn start_text_export(&mut self) {
        let stored = match self.current_client_document() {
            Ok(Some(document)) => document,
            Ok(None) => {
                self.set_status("Сначала выдайте либо откройте выданную версию.");
                return;
            }
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let name = format!(
            "{}-v{}.txt",
            stored.document.number, stored.document.version
        );
        let Some(destination) =
            (match choose_save_file(self.window, "Сохранить безопасный текст", &name, "txt")
            {
                Ok(value) => value,
                Err(error) => {
                    self.set_status(&error);
                    return;
                }
            })
        else {
            return;
        };
        self.start_job(
            Job::Text {
                destination,
                version_id: stored.version_id,
                document: stored.document,
            },
            "Безопасный текст сохраняется атомарно вне UI-потока…",
        );
    }

    fn start_delay(&mut self) {
        self.start_job(
            Job::Delay,
            "Выполняется локальная проверка; Enter и Tab доступны, Esc отменяет.",
        );
    }

    fn start_search(&mut self) {
        self.stop_online();
        let input = unsafe { GetDlgItem(self.window, 1201) };
        let text = match control_text(input) {
            Ok(text) => text,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        self.editor_cache = text.clone();
        let batch = match crate::input::parse(&text) {
            Ok(batch) => batch,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let mut status = batch.status();
        if let Some(error) = batch.errors.first() {
            status.push_str(&format!(
                "; строка {}: {} ({})",
                error.source_line, error.code, error.raw
            ));
        }
        let warning_count = batch.lines.iter().filter(|line| line.warning).count();
        if warning_count > 0 {
            status.push_str(&format!("; необычные символы: {warning_count}"));
        }
        let button = if batch.errors.is_empty() {
            "&Искать склад".to_string()
        } else {
            format!("&Искать {} корректных", batch.lines.len())
        };
        unsafe {
            SetWindowTextW(self.controls.start, wide(&button).as_ptr());
        }
        if batch.over_limit() || batch.lines.is_empty() {
            self.set_status(&status);
            return;
        }
        let index = unsafe { SendMessageW(self.controls.number_type, CB_GETCURSEL, 0, 0) } as usize;
        let number_type = [
            crate::input::NumberType::Auto,
            crate::input::NumberType::Oem,
            crate::input::NumberType::Article,
            crate::input::NumberType::Analog,
            crate::input::NumberType::Supplier,
        ][index.min(4)];
        if self.draft.version_id.is_none()
            && self.draft.offers.iter().any(|offer| offer.in_proposal)
            && !confirm(
                self.window,
                "Новый поиск заменит текущее несохранённое представление. Сохранённые/выданные версии не изменятся. Продолжить?",
                "Новый локальный поиск",
            )
        {
            return;
        }
        self.history_mode = false;
        self.history_rows.clear();
        self.export_override = None;
        self.set_table_headers(false);
        let recent_result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::recovery::record_recent(&storage, text.clone())
                    .map_err(|error| error.to_string())
            });
        if let Err(error) = recent_result {
            self.set_status(&format!("Recent request не сохранён: {error}"));
            return;
        }
        self.draft = crate::proposals::Draft::new(Vec::new(), Vec::new());
        self.draft.groups = batch
            .lines
            .iter()
            .map(|line| crate::offers::Group {
                id: line.group_id,
                source_line: line.source_line,
                raw: line.raw.clone(),
                normalized: line.normalized.clone(),
                selected_type: number_type,
                requested_qty: line.quantity,
                stock_issue_state: crate::offers::StockIssueState::None,
            })
            .collect();
        self.mark_recovery_dirty();
        let include_analogs =
            unsafe { SendMessageW(self.controls.search_mode, CB_GETCURSEL, 0, 0) } == 1;
        self.set_status(&status);
        self.start_online();
        self.start_job(
            Job::StockSearch {
                batch,
                number_type,
                include_analogs,
            },
            "Выполняется проверка файла и локальный поиск склада…",
        );
    }

    fn online_sources(&self) -> Result<Vec<crate::coordinator::SearchSource>, String> {
        if let Some(sources) = &self.online_override {
            return Ok(sources.clone());
        }
        let events = self
            .online_sender
            .clone()
            .ok_or_else(|| "SEARCH_NOT_ACTIVE: канал событий источника недоступен".to_string())?;
        let registry = {
            let storage = self
                .storage
                .lock()
                .map_err(|_| "Хранилище недоступно".to_string())?;
            crate::sources::Registry::load(&storage).map_err(|error| error.to_string())?
        };
        Ok(registry.searchable_sources(&self.storage, events))
    }

    fn start_online(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.online_sender = Some(sender.clone());
        let sources = match self.online_sources() {
            Ok(sources) => sources,
            Err(error) => {
                self.online_sender = None;
                self.set_status(&error);
                return;
            }
        };
        match crate::coordinator::Search::start(
            self.draft.groups.clone(),
            sources,
            crate::coordinator::DEFAULT_DEADLINE_MS,
            sender,
        ) {
            Ok(search) => {
                self.online_view.begin(search.id);
                self.online_receiver = Some(receiver);
                self.online_search = Some(search);
            }
            Err(error) => {
                self.online_sender = None;
                self.set_status(&error);
            }
        }
    }

    fn stop_online(&mut self) {
        if let Some(mut search) = self.online_search.take() {
            search.shutdown();
            for (_, (state, _)) in self.online_view.states.iter_mut() {
                if !state.terminal() {
                    *state = crate::coordinator::SourceState::Cancelled;
                }
            }
        }
        if let Some(receiver) = self.online_receiver.take() {
            for event in receiver.try_iter() {
                if let Err(error) = self.apply_online_event(event) {
                    self.set_status(&error);
                }
            }
        }
        self.online_sender = None;
        self.merge_online_rows();
    }

    fn apply_online_event(&mut self, event: crate::coordinator::Event) -> Result<bool, String> {
        if let crate::coordinator::Event::BrandSelection {
            search_id,
            source_id,
            source_attempt_id,
            group_id,
            number,
            options,
            response,
        } = &event
        {
            let current = self
                .online_search
                .as_ref()
                .is_some_and(|search| search.id == *search_id)
                && self.online_view.attempts.get(source_id) == Some(source_attempt_id)
                && self.draft.groups.iter().any(|group| group.id == *group_id);
            if !current {
                response.respond(None);
                return Ok(false);
            }
            let labels: Vec<String> = options.iter().map(|option| option.label.clone()).collect();
            let Some(initial) = labels.first().cloned() else {
                response.respond(None);
                return Err("SOURCE_BRAND_SELECTION_EMPTY".to_string());
            };
            self.set_status("АвтоРусь: выберите бренд; запрос предложений ожидает ответа.");
            match crate::forms::edit(
                self.window,
                "АвтоРусь: выбор бренда до запроса предложений",
                vec![crate::forms::Field::choice_owned(
                    &format!("Бренд для номера {number}"),
                    &initial,
                    labels,
                )],
            ) {
                Ok(Some(values)) => {
                    let selected = values
                        .first()
                        .and_then(|value| options.iter().find(|option| option.label == *value));
                    if let Some(selected) = selected {
                        response.respond(Some(selected.id.clone()));
                        Ok(true)
                    } else {
                        response.respond(None);
                        Err("SOURCE_BRAND_SELECTION_INVALID".to_string())
                    }
                }
                Ok(None) => {
                    response.respond(None);
                    Ok(false)
                }
                Err(error) => {
                    response.respond(None);
                    Err(error)
                }
            }
        } else {
            let new_links = match &event {
                crate::coordinator::Event::AnalogLinks { links, .. } => links
                    .iter()
                    .filter(|link| {
                        !self
                            .online_view
                            .links
                            .iter()
                            .any(|existing| existing.same_observation(link))
                    })
                    .cloned()
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            };
            let accepted = self.online_view.apply(event);
            if accepted && !new_links.is_empty() {
                let storage = self
                    .storage
                    .lock()
                    .map_err(|_| "Хранилище недоступно".to_string())?;
                crate::analogs::record_online(&storage, new_links)
                    .map_err(|error| error.to_string())?;
            }
            Ok(accepted)
        }
    }

    fn poll_online(&mut self) {
        let events: Vec<_> = self
            .online_receiver
            .as_ref()
            .map(|receiver| receiver.try_iter().take(256).collect())
            .unwrap_or_default();
        let mut changed = false;
        for event in events {
            match self.apply_online_event(event) {
                Ok(applied) => changed |= applied,
                Err(error) => self.set_status(&error),
            }
        }
        if changed {
            self.merge_online_rows();
            let summary = self.source_summary();
            self.set_status(&summary);
        }
    }

    fn sync_online_choice(&mut self) {
        for selected in self.draft.offers.iter().filter(|offer| {
            matches!(
                offer.source_type,
                crate::offers::SourceType::OnlineApi | crate::offers::SourceType::OnlineHtml
            )
        }) {
            if let Some(row) = self
                .online_view
                .previous
                .iter_mut()
                .chain(self.online_view.rows.iter_mut())
                .find(|row| row.id == selected.id)
            {
                row.primary = selected.primary;
                row.in_proposal = selected.in_proposal;
                row.order_qty = selected.order_qty;
                row.actual_items = selected.actual_items;
                row.partial_confirmed = selected.partial_confirmed;
                row.quantity_confirmed = selected.quantity_confirmed;
                row.sale_price_kop = selected.sale_price_kop;
                row.price_origin = selected.price_origin;
                row.rule_snapshot_json = selected.rule_snapshot_json.clone();
            }
        }
    }

    fn merge_online_rows(&mut self) {
        if self.online_view.search_id.is_none() {
            return;
        }
        self.sync_online_choice();
        self.draft.offers.retain(|offer| {
            !matches!(
                offer.source_type,
                crate::offers::SourceType::OnlineApi | crate::offers::SourceType::OnlineHtml
            )
        });
        self.draft.offers.extend(self.online_view.all_rows());
        if self.stock_view {
            self.refresh_commercial_list();
        }
    }

    fn source_summary(&self) -> String {
        if !self.online_view.attempts.is_empty() {
            let (complete, total, active) = self.online_view.progress();
            let (queued, workers, _) = self
                .online_search
                .as_ref()
                .map_or((0, 0, 0), |search| search.progress());
            let remaining = self
                .online_search
                .as_ref()
                .map_or(0, |search| search.remaining_ms());
            let (analogs, analog_queue) = self
                .online_search
                .as_ref()
                .map_or((0, 0), |search| search.analog_usage());
            let counted: usize = self.online_view.counts.values().sum();
            let mut text = format!(
                "Источники: {complete}/{total}; активно {active}; очередь {queued}; workers {workers}; строк {}; учтено {counted}; прежних {}; аналоги {analogs}/200; fan-out в очереди {analog_queue}; связи {}; остаток {remaining} мс{}",
                self.online_view.rows.len(),
                self.online_view.previous.len(),
                self.online_view.links.len(),
                if self.online_view.incomplete {
                    "; набор неполный"
                } else {
                    ""
                }
            );
            if let Some((state, reason)) = self
                .online_view
                .states
                .values()
                .find(|(_, reason)| reason.is_some())
            {
                text.push_str(&format!(
                    "; {}{}",
                    state.as_str(),
                    reason
                        .as_ref()
                        .map(|reason| format!(": {reason}"))
                        .unwrap_or_default()
                ));
            }
            return text;
        }
        self.storage
            .lock()
            .ok()
            .and_then(|storage| {
                crate::sources::Registry::load(&storage)
                    .ok()
                    .map(|registry| registry.report(&storage))
            })
            .unwrap_or_else(|| "Состояние источников недоступно".to_string())
    }

    fn selected_source(
        &self,
    ) -> Result<Option<(crate::sources::Registry, crate::sources::SourceConfig)>, String> {
        let storage = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())?;
        let registry =
            crate::sources::Registry::load(&storage).map_err(|error| error.to_string())?;
        let current = registry
            .sources()
            .iter()
            .find(|source| source.supplier == "Rossko")
            .or_else(|| registry.sources().first())
            .ok_or_else(|| "SOURCE_NOT_FOUND".to_string())?;
        let supplier = current.supplier.clone();
        let values = crate::forms::edit(
            self.window,
            "Выбор источника",
            vec![crate::forms::Field::choice(
                "Поставщик",
                &supplier,
                &["Rossko", "АвтоРусь", "Armtek"],
            )],
        )?;
        let Some(values) = values else {
            return Ok(None);
        };
        let source = registry
            .sources()
            .iter()
            .find(|source| source.supplier == values[0])
            .cloned()
            .ok_or_else(|| "SOURCE_NOT_FOUND".to_string())?;
        Ok(Some((registry, source)))
    }

    fn sources_dialog(&mut self) {
        let Some((registry, source)) = (match self.selected_source() {
            Ok(value) => value,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        }) else {
            return;
        };
        let capabilities = crate::sources::CAPABILITIES
            .iter()
            .map(|name| {
                let capability = &source.capabilities[*name];
                format!(
                    "{name}={}; {}; evidence={:?}; verified_utc={:?}; protocol={:?}",
                    capability.enabled,
                    capability.reason,
                    capability.evidence,
                    capability.verified_utc,
                    capability.protocol
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let is_rossko = source.supplier == "Rossko";
        let rossko = source.rossko.clone();
        let mut fields = vec![
            crate::forms::Field::readonly(
                "Поставщик / паспорт",
                format!(
                    "{} / {} / {}",
                    source.supplier, source.passport_version, source.state
                ),
            ),
            crate::forms::Field::readonly(
                "Тип / последний успех UTC ms",
                format!("{} / {:?}", source.source_type, source.last_success_utc),
            ),
            crate::forms::Field::text(
                if is_rossko {
                    "KEY1 credentials profile (не секрет)"
                } else {
                    "Credentials profile (не секрет)"
                },
                if is_rossko && source.credentials_profile.is_none() {
                    "ROSSKO_KEY1".to_string()
                } else {
                    source.credentials_profile.clone().unwrap_or_default()
                },
            ),
            crate::forms::Field::password("Новый секрет KEY1; пусто — сохранить существующий", ""),
        ];
        if is_rossko {
            fields.push(crate::forms::Field::text(
                "KEY2 credentials profile (не секрет)",
                rossko
                    .as_ref()
                    .map(|settings| settings.key2_profile.clone())
                    .unwrap_or_else(|| "ROSSKO_KEY2".to_string()),
            ));
            fields.push(crate::forms::Field::password(
                "Новый секрет KEY2; пусто — сохранить существующий",
                "",
            ));
            fields.push(crate::forms::Field::readonly(
                "Checkout delivery_id",
                rossko
                    .as_ref()
                    .and_then(|settings| settings.delivery_id.clone())
                    .unwrap_or_else(|| "Будет получен при проверке соединения".to_string()),
            ));
            fields.push(crate::forms::Field::readonly(
                "Checkout address_id",
                rossko
                    .as_ref()
                    .and_then(|settings| settings.address_id.clone())
                    .unwrap_or_else(|| "Будет получен при проверке соединения".to_string()),
            ));
        }
        let timeout_index = fields.len();
        fields.push(crate::forms::Field::text(
            "Timeout, секунды (5…60)",
            source.timeout_seconds.to_string(),
        ));
        fields.push(crate::forms::Field::readonly_multiline(
            "Capability: unknown = false",
            capabilities,
        ));
        match crate::forms::edit(
            self.window,
            "Источник: включение только после VERIFIED passport",
            fields,
        ) {
            Ok(Some(mut values)) => {
                let result = (|| {
                    let timeout = values[timeout_index]
                        .parse::<u64>()
                        .map_err(|_| "SOURCE_DEADLINE_RANGE: timeout 5…60 секунд".to_string())?;
                    let storage = self
                        .storage
                        .lock()
                        .map_err(|_| "Хранилище недоступно".to_string())?;
                    registry
                        .save_timeout(&storage, source.id, timeout)
                        .map_err(|error| error.to_string())?;
                    let secret = std::mem::take(&mut values[3]);
                    if is_rossko {
                        let secret2 = std::mem::take(&mut values[5]);
                        let secret1 = if secret.is_empty() {
                            None
                        } else {
                            Some(
                                crate::security::SecretBuffer::new(secret.into_bytes())
                                    .map_err(|error| error.to_string())?,
                            )
                        };
                        let secret2 = if secret2.is_empty() {
                            None
                        } else {
                            Some(
                                crate::security::SecretBuffer::new(secret2.into_bytes())
                                    .map_err(|error| error.to_string())?,
                            )
                        };
                        registry
                            .save_rossko_access(
                                &storage,
                                source.id,
                                std::mem::take(&mut values[2]),
                                secret1,
                                std::mem::take(&mut values[4]),
                                secret2,
                            )
                            .map_err(|error| error.to_string())?;
                    } else if !secret.is_empty() {
                        registry
                            .save_access(
                                &storage,
                                source.id,
                                std::mem::take(&mut values[2]),
                                "API_KEY".to_string(),
                                crate::security::SecretBuffer::new(secret.into_bytes())
                                    .map_err(|error| error.to_string())?,
                            )
                            .map_err(|error| error.to_string())?;
                    }
                    Ok::<_, String>(())
                })();
                for value in &mut values {
                    for byte in unsafe { value.as_bytes_mut() } {
                        unsafe { std::ptr::write_volatile(byte, 0) };
                    }
                }
                match result {
                    Ok(()) => self.set_status("Настройки сохранены. Секрет передаётся только через DPAPI; VERIFIED passport и успешная read-only проверка всё ещё обязательны для включения."),
                    Err(error) => self.set_status(&error),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn check_source(&mut self) {
        let selected = self.selected_source();
        match selected {
            Ok(Some((_, source))) => self.start_job(Job::SourceCheck(source.id), "Явная read-only проверка выполняется вне UI; источник без VERIFIED паспорта отклоняется до сети…"),
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn set_source_enabled(&mut self, enabled: bool) {
        match self.selected_source() {
            Ok(Some((registry, source))) => {
                let result = self
                    .storage
                    .lock()
                    .map_err(|_| "Хранилище недоступно".to_string())
                    .and_then(|storage| {
                        if enabled {
                            registry.enable(&storage, source.id)
                        } else {
                            registry.disable(&storage, source.id)
                        }
                        .map_err(|error| error.to_string())
                    });
                match result {
                    Ok(()) if enabled => self.set_status("Источник включён после проверки паспорта, доступов, HTTPS и connection check."),
                    Ok(()) => self.set_status("Источник отключён; ручной fallback и локальные функции остаются доступными."),
                    Err(error) => self.set_status(&error),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn capability_dialog(&mut self) {
        let selected = self.selected_source();
        let Some((registry, source)) = (match selected {
            Ok(value) => value,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        }) else {
            return;
        };
        match crate::forms::edit(
            self.window,
            "Отдельная capability; unknown = false",
            vec![
                crate::forms::Field::choice(
                    "Capability",
                    "SEARCH_EXACT",
                    &crate::sources::CAPABILITIES,
                ),
                crate::forms::Field::choice(
                    "Разрешить только при evidence + проверке",
                    "false",
                    &["false", "true"],
                ),
            ],
        ) {
            Ok(Some(values)) => {
                let result = self
                    .storage
                    .lock()
                    .map_err(|_| "Хранилище недоступно".to_string())
                    .and_then(|storage| {
                        registry
                            .set_capability(&storage, source.id, &values[0], values[1] == "true")
                            .map_err(|error| error.to_string())
                    });
                match result {
                    Ok(()) => self.set_status("Capability сохранена с evidence либо причиной false; неизвестное не разрешается."),
                    Err(error) => self.set_status(&error),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn retry_source(&mut self) {
        let failed = self
            .online_view
            .states
            .iter()
            .find(|(_, (state, _))| {
                matches!(
                    state,
                    crate::coordinator::SourceState::Error
                        | crate::coordinator::SourceState::Timeout
                        | crate::coordinator::SourceState::Unavailable
                )
            })
            .map(|(id, _)| *id);
        let Some(id) = failed else {
            self.set_status("SOURCE_RETRY_STATE: выберите failed/timeout источник текущего поиска; остальные источники не вызываются.");
            return;
        };
        let attempt = self.online_view.attempts.get(&id).copied();
        let adapter = self
            .online_sources()
            .unwrap_or_default()
            .into_iter()
            .find(|source| source.id == id);
        match (self.online_search.as_ref(), adapter, attempt) {
            (Some(search), Some(adapter), Some(attempt)) => {
                match search
                    .retry(adapter, attempt)
                    .map_err(|error| error.to_string())
                    .and_then(|_| self.online_view.retry(id, attempt))
                {
                    Ok(()) => {
                        self.merge_online_rows();
                        let name = self
                            .online_view
                            .names
                            .get(&id)
                            .map_or("источник", String::as_str);
                        self.set_status(&format!("{name}: создан новый source_attempt_id только для этого источника. Прежние строки отмечены отдельно; выбор сохранён."));
                    }
                    Err(error) => self.set_status(&error),
                }
            }
            _ => self.set_status(
                "SOURCE_RETRY_UNAVAILABLE: адаптер не подтверждён; реальный вызов не выполняется.",
            ),
        }
    }

    fn manual_fallback(&mut self) {
        match self.selected_source() {
            Ok(Some((_, source))) => match crate::sources::open_manual_fallback(self.window, &source.supplier) {
                Ok(()) => self.set_status("Открыт только разрешённый официальный HTTPS сайт. Это ручной fallback, не API-запрос и не перенос браузерной сессии. Ручное предложение: Ctrl+M."),
                Err(error) => self.set_status(&error.to_string()),
            },
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn choose_stock(&mut self) {
        match choose_stock_file(self.window) {
            Ok(Some(path)) => self.start_job(
                Job::StockImport(path),
                "Выполняется read-only импорт sklad.db вне UI-потока…",
            ),
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn apply_manual_price(&mut self) {
        if !self.stock_view {
            self.set_status("Ручная цена доступна для выбранной коммерческой строки.");
            return;
        }
        if !self.ensure_editable() {
            return;
        }
        let Some(id) = self.selected_stable_id() else {
            self.set_status("Выберите складскую или ручную строку.");
            return;
        };
        let text = control_text(self.controls.price).unwrap_or_default();
        let value = match crate::pricing::parse_money(&text) {
            Ok(value) => value,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let result = self
            .draft
            .offers
            .get_mut(id as usize)
            .map(|offer| offer.set_manual_price(value).map(|()| offer.source_type));
        match result {
            Some(Ok(source_type)) => {
                self.mark_recovery_dirty();
                self.refresh_commercial_list();
                self.set_status(if source_type == crate::offers::SourceType::OwnStock {
                    "Ручная цена склада сохранена: MANUAL; маржа неизвестна; остаток не зарезервирован и не списан."
                } else {
                    "Ручная цена поставщика сохранена: MANUAL. Изменение правил её не пересчитывает без явной команды."
                });
            }
            Some(Err(error)) => self.set_status(&error),
            None => self.set_status("Выбранная строка отсутствует."),
        }
    }

    fn cancel(&mut self) {
        let online = self.online_search.is_some();
        self.stop_online();
        if self.worker.is_some() {
            let pdf = self.job_is_pdf;
            let pdf_status = self.finish_worker();
            unsafe {
                SendMessageW(self.controls.progress, PBM_SETPOS, 0, 0);
            }
            self.set_status(&if pdf {
                pdf_status.unwrap_or_else(|| "PDF-операция завершена.".to_string())
            } else {
                "Отменено. Фоновая операция завершена; сетевых запросов не было.".to_string()
            });
        } else if online {
            self.set_status(
                "Поиск источников отменён; полученные строки сохранены. Поздние события отброшены.",
            );
        } else {
            self.set_status("Активной операции нет. Esc не заказывает и не удаляет данные.");
        }
    }

    fn poll_worker(&mut self, generation: usize) {
        if generation as u64 != self.generation {
            return;
        }
        let messages: Vec<_> = self
            .receiver
            .as_ref()
            .map(|receiver| receiver.try_iter().collect())
            .unwrap_or_default();
        for message in messages {
            match message {
                WorkerMessage::PdfReady {
                    receipt,
                    version_id,
                } => {
                    self.worker.take();
                    self.receiver = None;
                    let status = self.register_pdf(receipt, version_id);
                    unsafe {
                        SendMessageW(self.controls.progress, PBM_SETPOS, 100, 0);
                    }
                    self.set_status(&status);
                }
                WorkerMessage::TextReady {
                    receipt,
                    version_id,
                } => {
                    self.worker.take();
                    self.receiver = None;
                    let status = match self.storage.lock() {
                        Ok(storage) => {
                            match crate::client::register(&storage, version_id, &receipt) {
                                Ok(()) => format!(
                                    "Текст сохранён и зарегистрирован: {}; SHA-256 {}; {} байт.",
                                    receipt.path.display(),
                                    crate::sha256::hex(&receipt.sha256),
                                    receipt.size_bytes
                                ),
                                Err(error) => {
                                    let _ = std::fs::remove_file(&receipt.path);
                                    format!("Текст не зарегистрирован; новый файл удалён: {error}")
                                }
                            }
                        }
                        Err(_) => "Текст не зарегистрирован: хранилище недоступно".to_string(),
                    };
                    unsafe {
                        SendMessageW(self.controls.progress, PBM_SETPOS, 100, 0);
                    }
                    self.set_status(&status);
                }
                WorkerMessage::BackupReady(result) => {
                    self.worker.take();
                    self.receiver = None;
                    unsafe {
                        SendMessageW(self.controls.progress, PBM_SETPOS, 100, 0);
                    }
                    match result {
                        Ok(Some(path)) => self.set_status(&format!("Проверенный backup создан: {}. {}", path.display(), crate::history::BACKUP_BOUNDARY)),
                        Ok(None) => self.set_status("БД не изменилась с последней успешной копии; новый backup не требуется."),
                        Err(error) => {
                            if let Ok(storage) = self.storage.lock()
                                && let Ok(mut log) = crate::db::DiagnosticLog::open(&storage.directory) {
                                    let _ = log.append(crate::db::LogEvent::BackupFailed);
                                }
                            self.set_status(&format!("Backup не создан: {error}. Рабочая БД и прежние копии сохранены; проверьте свободное место."));
                        }
                    }
                }
                WorkerMessage::Progress(position) => unsafe {
                    SendMessageW(self.controls.progress, PBM_SETPOS, position, 0);
                },
                WorkerMessage::Finished(text) => {
                    self.worker.take();
                    self.receiver = None;
                    unsafe {
                        SendMessageW(self.controls.progress, PBM_SETPOS, 100, 0);
                    }
                    self.set_status(&text);
                }
                WorkerMessage::StockImported(result) => {
                    self.worker.take();
                    self.receiver = None;
                    unsafe {
                        SendMessageW(self.controls.progress, PBM_SETPOS, 100, 0);
                    }
                    self.set_status(&match result {
                        Ok(summary) => {
                            format!("Склад успешно прочитан и снимок активирован. {summary}")
                        }
                        Err(error) => {
                            format!("Новое чтение не выполнено: {error}. Прежний снимок сохранён.")
                        }
                    });
                }
                WorkerMessage::StockReady(result) => {
                    self.worker.take();
                    self.receiver = None;
                    unsafe {
                        SendMessageW(self.controls.progress, PBM_SETPOS, 100, 0);
                    }
                    match result {
                        Ok(result) => {
                            let warning = result.warning;
                            let search_id = result.search_id;
                            let valid_groups = result.valid_groups;
                            let matched_groups = result.matched_groups;
                            let converted = result
                                .rows
                                .iter()
                                .map(|row| {
                                    crate::offers::Offer::from_stock(
                                        row,
                                        self.online_view.search_id.unwrap_or(search_id),
                                    )
                                })
                                .collect::<Result<Vec<_>, _>>();
                            let mut offers = match converted {
                                Ok(offers) => offers,
                                Err(error) => {
                                    self.set_status(&error);
                                    return;
                                }
                            };
                            if let Err(error) = crate::offers::dedup(&mut offers) {
                                self.set_status(&error);
                                return;
                            }
                            crate::offers::default_order(&mut offers, &self.draft.groups);
                            self.stock_view = true;
                            self.draft.offers = offers;
                            self.mark_recovery_dirty();
                            self.selected_id = None;
                            self.refresh_commercial_list();
                            let mut status = format!(
                                "Групп: {}; с совпадениями: {}; строк: {}. Прямые аналоги без транзитивности; цена склада MANUAL.",
                                valid_groups,
                                matched_groups,
                                self.draft.offers.len()
                            );
                            if let Some(warning) = warning {
                                status.push_str(&format!(" {warning}"));
                            }
                            status.push_str(&format!(" {}", self.source_summary()));
                            self.set_status(&status);
                        }
                        Err(error) => self.set_status(&error),
                    }
                }
                WorkerMessage::SourceChecked(result) => {
                    self.worker.take();
                    self.receiver = None;
                    match result {
                        Ok(result) => self.set_status(&format!("{}: {}. Сетевых вызовов: {}. Включение требует VERIFIED passport, успешную проверку и SEARCH_EXACT.", result.state.as_str(), result.reason, result.network_calls)),
                        Err(error) => self.set_status(&error),
                    }
                }
                WorkerMessage::Sorted {
                    indices,
                    elapsed_us,
                } => {
                    self.clear_list_selection();
                    self.indices = indices;
                    self.worker.take();
                    self.receiver = None;
                    unsafe {
                        InvalidateRect(self.controls.list, null(), 0);
                    }
                    self.restore_selection();
                    self.set_status(&format!(
                        "Сортировка завершена за {elapsed_us} мкс. Выбор сохранён."
                    ));
                }
            }
        }
    }

    fn show_demo(&mut self) {
        self.finish_worker();
        self.receiver = None;
        self.history_mode = false;
        self.history_rows.clear();
        self.set_table_headers(false);
        self.stock_view = false;
        self.indices = (0..DEMO_ROWS as u32).collect();
        self.selected_id = None;
        self.sort_column = 0;
        self.sort_ascending = true;
        unsafe {
            SendMessageW(self.controls.list, LVM_SETITEMCOUNT, self.indices.len(), 0);
            SetFocus(self.controls.list);
        }
        self.set_status(
            "5000 технических строк; это не предложения поставщиков. Один виртуальный ListView.",
        );
    }

    fn clear_list_selection(&self) {
        let mut item: ListItem = unsafe { zeroed() };
        item.state_mask = LVIS_SELECTED | LVIS_FOCUSED;
        item.mask = 0x0008;
        item.item = -1;
        unsafe {
            SendMessageW(
                self.controls.list,
                LVM_SETITEMSTATE,
                -1isize as usize,
                &item as *const _ as isize,
            );
        }
    }

    fn restore_selection(&mut self) {
        let Some(selected_id) = self.selected_id else {
            return;
        };
        let Some(index) = self.indices.iter().position(|id| *id == selected_id) else {
            return;
        };
        let mut item: ListItem = unsafe { zeroed() };
        item.state_mask = LVIS_SELECTED | LVIS_FOCUSED;
        item.mask = 0x0008;
        item.state = LVIS_SELECTED | LVIS_FOCUSED;
        item.item = index as i32;
        unsafe {
            SendMessageW(
                self.controls.list,
                LVM_SETITEMSTATE,
                index,
                &mut item as *mut _ as isize,
            );
            InvalidateRect(self.controls.list, null(), 0);
        }
    }

    fn sort(&mut self, column: i32) {
        if self.indices.is_empty() {
            self.set_status("Сначала откройте технические строки.");
            return;
        }
        if self.worker.is_some() {
            self.set_status("Дождитесь завершения либо нажмите Esc.");
            return;
        }
        let started = Instant::now();
        if self.stock_view {
            let ascending = if self.sort_column == column {
                !self.sort_ascending
            } else {
                true
            };
            self.sort_column = column;
            self.sort_ascending = ascending;
            let offers = &self.draft.offers;
            let groups = &self.draft.groups;
            self.indices.retain(|id| id & GROUP_ROW == 0);
            self.clear_list_selection();
            self.indices.sort_unstable_by(|left, right| {
                let left_offer = &offers[*left as usize];
                let right_offer = &offers[*right as usize];
                let line = |offer: &crate::offers::Offer| {
                    groups
                        .iter()
                        .find(|group| group.id == offer.group_id)
                        .map(|group| group.source_line)
                        .unwrap_or(usize::MAX)
                };
                let ordering = match column {
                    0 => line(left_offer).cmp(&line(right_offer)),
                    1 => left_offer.source_label().cmp(right_offer.source_label()),
                    2 => left_offer
                        .match_type
                        .rank()
                        .cmp(&right_offer.match_type.rank()),
                    3 => left_offer.brand.cmp(&right_offer.brand),
                    4 => left_offer.offered_raw.cmp(&right_offer.offered_raw),
                    5 => left_offer.name.cmp(&right_offer.name),
                    6 => left_offer
                        .availability
                        .exact
                        .or(left_offer.availability.lower_bound)
                        .cmp(
                            &right_offer
                                .availability
                                .exact
                                .or(right_offer.availability.lower_bound),
                        ),
                    7 => left_offer.warehouse.cmp(&right_offer.warehouse),
                    8 => left_offer.delivery.compare(&right_offer.delivery),
                    9 => left_offer.purchase_kop.cmp(&right_offer.purchase_kop),
                    10 => left_offer.sale_price_kop.cmp(&right_offer.sale_price_kop),
                    11 => left_offer
                        .minimum_order_qty
                        .cmp(&right_offer.minimum_order_qty)
                        .then_with(|| left_offer.order_step_qty.cmp(&right_offer.order_step_qty)),
                    12 => left_offer.observed_utc.cmp(&right_offer.observed_utc),
                    13 => left_offer.diagnostic.cmp(&right_offer.diagnostic),
                    14 => left_offer.primary.cmp(&right_offer.primary),
                    _ => left.cmp(right),
                };
                if ascending {
                    ordering
                } else {
                    ordering.reverse()
                }
                .then_with(|| left.cmp(right))
            });
            self.group_rows();
            unsafe {
                InvalidateRect(self.controls.list, null(), 0);
            }
            self.restore_selection();
            self.set_status(&format!(
                "Сортировка завершена за {} мкс. Выбор и основной вариант сохранены.",
                started.elapsed().as_micros()
            ));
            return;
        }
        let ascending = if self.sort_column == column {
            !self.sort_ascending
        } else {
            true
        };
        self.sort_column = column;
        self.sort_ascending = ascending;
        self.start_job(
            Job::Sort {
                column,
                ascending,
                indices: self.indices.clone(),
            },
            "Сортировка выполняется вне UI-потока…",
        );
    }

    fn copy_selection(&mut self) {
        let Some(id) = self.selected_stable_id() else {
            self.set_status("Выберите строку для копирования.");
            return;
        };
        let text = if self.stock_view {
            let Some(offer) = self.draft.offers.get(id as usize) else {
                return;
            };
            let group = self.group_for(offer);
            format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                group.map(|group| group.source_line).unwrap_or(0),
                offer.source_label(),
                offer.match_type.as_str(),
                offer.offered_raw,
                offer.name,
                offer.brand.as_deref().unwrap_or("Не указан"),
                offer.availability.label(),
                offer.delivery.label(),
                offer.purchase_label(),
                offer.sale_label(),
                offer.observed_utc,
                offer.diagnostic_label(),
            )
        } else {
            format!("{id}\tТехническая строка {id}\t{id}\tВиртуальный список")
        };
        match copy_text(&text) {
            Ok(()) if self.stock_view => {
                self.set_status("Скопирована выбранная коммерческая строка с происхождением.")
            }
            Ok(()) => self.set_status("Скопированы только технические данные выбранной строки."),
            Err(error) => self.set_status(&error),
        }
    }

    fn show_text_page(&mut self, text: &str) -> Result<(), String> {
        if self.controls.notices.is_null() {
            self.controls.home =
                self.create_control("BUTTON", "&Основной экран", WS_TABSTOP, ID_HOME, 0)?;
            self.controls.notices = self.create_control(
                "EDIT",
                "",
                WS_TABSTOP | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY,
                1204,
                WS_EX_CLIENTEDGE,
            )?;
            crate::accessibility::set_accessible_name(
                self.controls.notices,
                "Текстовые данные PartsPrice",
            )?;
        }
        set_editor_text(self.controls.notices, text)?;
        self.apply_font();
        self.layout();
        unsafe {
            SetWindowTextW(
                self.window,
                wide("PartsPrice — данные и provenance").as_ptr(),
            );
            SetFocus(self.controls.notices);
        }
        Ok(())
    }

    fn show_notices(&mut self) -> Result<(), String> {
        let notices = load_notices()?;
        self.show_text_page(&notices)
    }

    fn close_notices(&mut self) {
        self.export_override = None;
        if !self.controls.notices.is_null() {
            unsafe {
                DestroyWindow(self.controls.notices);
                DestroyWindow(self.controls.home);
                SetWindowTextW(
                    self.window,
                    wide("PartsPrice — локальные предложения").as_ptr(),
                );
                SetFocus(self.controls.input);
            }
            self.controls.notices = null_mut();
            self.controls.home = null_mut();
            self.layout();
        }
    }

    fn change_dpi(&mut self, dpi: u32, rectangle: *const Rect) {
        self.dpi = dpi.max(1);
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
        match create_font(self.dpi) {
            Ok(font) => {
                let old = self.font;
                self.font = font;
                self.apply_font();
                if !old.is_null() {
                    unsafe {
                        DeleteObject(old);
                    }
                }
            }
            Err(error) => self.set_status(&error),
        }
        self.set_table_headers(self.history_mode);
        self.layout();
    }
}

impl App {
    fn group_for(&self, offer: &crate::offers::Offer) -> Option<&crate::offers::Group> {
        self.draft
            .groups
            .iter()
            .find(|group| group.id == offer.group_id)
    }

    fn update_total(&self) {
        let text = match crate::proposals::summary(&self.draft) {
            Ok(summary) => {
                let mut text = format!(
                    "Итого по выбранным вариантам: {} RUB; Выбрано {} из {} групп",
                    crate::pricing::format_money(summary.total_kop)
                        .unwrap_or_else(|_| "Ошибка".to_string()),
                    summary.selected_groups,
                    summary.group_count,
                );
                if summary.warning.is_some() {
                    text.push_str("; итог неполный");
                }
                text
            }
            Err(error) => format!("Итог не рассчитан: {error}"),
        };
        unsafe {
            SetWindowTextW(self.controls.total, wide(&text).as_ptr());
        }
    }

    fn ensure_editable(&mut self) -> bool {
        let issued = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                self.draft
                    .is_issued(&storage)
                    .map_err(|error| error.to_string())
            });
        match issued {
            Ok(false) => true,
            Ok(true) => {
                self.set_status(
                    "Выданная версия неизменяема. Выберите «Новая версия» в меню предложения.",
                );
                false
            }
            Err(error) => {
                self.set_status(&error);
                false
            }
        }
    }

    fn ensure_groups(&mut self) -> bool {
        if !self.draft.groups.is_empty() {
            return true;
        }
        let text = match control_text(self.controls.input) {
            Ok(text) => text,
            Err(error) => {
                self.set_status(&error);
                return false;
            }
        };
        let batch = match crate::input::parse(&text) {
            Ok(batch) if !batch.lines.is_empty() && !batch.over_limit() => batch,
            Ok(_) => {
                self.set_status("Нужна хотя бы одна корректная исходная строка.");
                return false;
            }
            Err(error) => {
                self.set_status(&error);
                return false;
            }
        };
        self.draft.groups = batch
            .lines
            .iter()
            .map(|line| crate::offers::Group {
                id: line.group_id,
                source_line: line.source_line,
                raw: line.raw.clone(),
                normalized: line.normalized.clone(),
                selected_type: crate::input::NumberType::Auto,
                requested_qty: line.quantity,
                stock_issue_state: crate::offers::StockIssueState::None,
            })
            .collect();
        true
    }

    fn refresh_commercial_list(&mut self) {
        let filters = &self.filters;
        let offers = &self.draft.offers;
        self.indices = (0..offers.len() as u32)
            .filter(|index| {
                let offer = &offers[*index as usize];
                (!filters.exact_only
                    || matches!(
                        offer.match_type,
                        crate::offers::MatchType::Exact
                            | crate::offers::MatchType::NumberMatchUnknownType
                    ))
                    && (!filters.analogs_only
                        || offer.match_type == crate::offers::MatchType::DirectAnalog)
                    && (!filters.in_stock_only
                        || offer.availability.status == crate::offers::AvailabilityStatus::InStock)
                    && filters.source.as_ref().is_none_or(|source| {
                        offer.source_label().eq_ignore_ascii_case(source)
                            || &offer.supplier == source
                    })
                    && filters.maximum_price.is_none_or(|maximum| {
                        offer.sale_price_kop.is_some_and(|price| price <= maximum)
                    })
                    && filters
                        .maximum_delivery
                        .is_none_or(|(maximum, unit)| offer.delivery.passes(maximum, unit))
            })
            .collect();
        let groups = &self.draft.groups;
        self.indices.sort_by(|left, right| {
            let left_offer = &offers[*left as usize];
            let right_offer = &offers[*right as usize];
            left_offer
                .match_type
                .rank()
                .cmp(&right_offer.match_type.rank())
                .then_with(
                    || match (left_offer.sale_price_kop, right_offer.sale_price_kop) {
                        (Some(left), Some(right)) => left.cmp(&right),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => std::cmp::Ordering::Equal,
                    },
                )
                .then_with(|| left_offer.delivery.compare(&right_offer.delivery))
                .then_with(|| {
                    let line = |offer: &crate::offers::Offer| {
                        groups
                            .iter()
                            .find(|group| group.id == offer.group_id)
                            .map(|group| group.source_line)
                            .unwrap_or(usize::MAX)
                    };
                    line(left_offer).cmp(&line(right_offer))
                })
                .then_with(|| left.cmp(right))
        });
        self.group_rows();
        if self
            .selected_id
            .is_some_and(|selected| !self.indices.contains(&selected))
        {
            self.selected_id = None;
        }
        self.clear_list_selection();
        unsafe {
            SendMessageW(self.controls.list, LVM_SETITEMCOUNT, self.indices.len(), 0);
            InvalidateRect(self.controls.list, null(), 0);
        }
        self.restore_selection();
        self.update_total();
    }

    fn analog_dialog(&mut self) {
        let now = match crate::db::utc_millis() {
            Ok(value) => value,
            Err(error) => {
                self.set_status(&error.to_string());
                return;
            }
        };
        let fields = vec![
            crate::forms::Field::readonly("Направление", "FROM → TO; обратная запись не создаётся"),
            crate::forms::Field::text("Исходный raw номер", "OPERATOR-A"),
            crate::forms::Field::choice(
                "Исходный тип",
                "OEM",
                &["OEM", "ARTICLE", "ANALOG", "SUPPLIER"],
            ),
            crate::forms::Field::text("Исходный бренд (необязательно)", ""),
            crate::forms::Field::text("Целевой raw номер", "Toyota 17801-F0060"),
            crate::forms::Field::choice(
                "Целевой тип",
                "OEM",
                &["OEM", "ARTICLE", "ANALOG", "SUPPLIER"],
            ),
            crate::forms::Field::text("Целевой бренд (необязательно)", ""),
            crate::forms::Field::text("Тип связи или UNKNOWN", "UNKNOWN"),
            crate::forms::Field::text("Время наблюдения UTC ms", now.to_string()),
            crate::forms::Field::multiline(
                "Основание / комментарий (обязательно)",
                "Указано оператором: ",
            ),
        ];
        let values = match crate::forms::edit(
            self.window,
            "Прямой аналог A→B (provenance=OPERATOR)",
            fields,
        ) {
            Ok(Some(values)) => values,
            Ok(None) => return,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let observed = match values[8].trim().parse::<i64>() {
            Ok(value) => value,
            Err(_) => {
                self.set_status("ANALOG_TIME: время наблюдения должно быть UTC milliseconds");
                return;
            }
        };
        let input = crate::analogs::NewAnalogLink {
            source_raw: values[1].clone(),
            source_type: values[2].clone(),
            source_brand: optional_text(&values[3]),
            target_raw: values[4].clone(),
            target_type: values[5].clone(),
            target_brand: optional_text(&values[6]),
            relation_type: values[7].clone(),
            observed_utc: observed,
            basis: values[9].clone(),
        };
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::analogs::create(&storage, input).map_err(|error| error.to_string())
            });
        match result {
            Ok(id) => self.set_status(&format!("Связь {} сохранена: OPERATOR / Указано оператором. Обратная и транзитивная связи не создавались.", crate::sha256::hex(&id))),
            Err(error) => self.set_status(&error),
        }
    }

    fn show_analog_links(&mut self) {
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| crate::analogs::list(&storage).map_err(|error| error.to_string()));
        match result {
            Ok(links) => {
                let mut text = String::from(
                    "Прямые связи; автоматическая обратная связь отсутствует.\r\n\r\n",
                );
                for link in links {
                    text.push_str(&format!(
                        "{} [{}; {}] → {} [{}; {}]\r\nNormalized: {} [{}] → {} [{}]\r\nТип: {}; {}; наблюдение: {}; основание: {}{}\r\nID: {}\r\n\r\n",
                        link.source_raw, link.source_type, link.source_brand.unwrap_or_else(|| "бренд не указан".to_string()),
                        link.target_raw, link.target_type, link.target_brand.unwrap_or_else(|| "бренд не указан".to_string()),
                        link.source_normalized, link.source_type, link.target_normalized, link.target_type,
                        link.relation_type, link.provenance, link.observed_utc, link.basis,
                        if link.conflict { "; КОНФЛИКТ ИСТОЧНИКОВ" } else { "" }, crate::sha256::hex(&link.id),
                    ));
                }
                if let Err(error) = self.show_text_page(&text) {
                    self.set_status(&error);
                }
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn manual_dialog(&mut self) {
        if !self.ensure_editable() || !self.ensure_groups() {
            return;
        }
        let selected_group = self.selected_stable_id().and_then(|id| {
            if id & GROUP_ROW != 0 {
                self.draft.groups.get((id & !GROUP_ROW) as usize)
            } else {
                self.draft
                    .offers
                    .get(id as usize)
                    .and_then(|offer| self.group_for(offer))
            }
        });
        let group_line = selected_group.map_or_else(
            || self.draft.groups[0].source_line,
            |group| group.source_line,
        );
        let group = self
            .draft
            .groups
            .iter()
            .find(|group| group.source_line == group_line)
            .cloned()
            .unwrap_or_else(|| self.draft.groups[0].clone());
        let now = match crate::db::utc_millis() {
            Ok(value) => value,
            Err(error) => {
                self.set_status(&error.to_string());
                return;
            }
        };
        let default_type = if group.selected_type == crate::input::NumberType::Auto {
            "OEM"
        } else {
            group.selected_type.as_str()
        };
        let default_match = if group.selected_type == crate::input::NumberType::Auto {
            "NUMBER_MATCH_UNKNOWN_TYPE"
        } else {
            "EXACT"
        };
        let fields = vec![
            crate::forms::Field::text("Строка исходной группы", group_line.to_string()),
            crate::forms::Field::readonly("Исходный raw номер", group.raw.clone()),
            crate::forms::Field::text("Поставщик", "Ручной поставщик"),
            crate::forms::Field::text("Бренд (необязательно)", ""),
            crate::forms::Field::text("Предложенный raw номер", group.raw.clone()),
            crate::forms::Field::choice(
                "Тип предложенного номера",
                default_type,
                &["OEM", "ARTICLE", "ANALOG", "SUPPLIER"],
            ),
            crate::forms::Field::text("Наименование", "Ручная деталь"),
            crate::forms::Field::choice(
                "Тип совпадения",
                default_match,
                &[
                    "EXACT",
                    "NUMBER_MATCH_UNKNOWN_TYPE",
                    "DIRECT_ANALOG",
                    "SOURCE_REPLACEMENT_UNKNOWN",
                ],
            ),
            crate::forms::Field::text("Закупка RUB", "100,00"),
            crate::forms::Field::choice(
                "Basis",
                "PER_UNIT",
                &["PER_UNIT", "PER_PACKAGE", "UNKNOWN"],
            ),
            crate::forms::Field::text("Единиц в упаковке", "1"),
            crate::forms::Field::text("Наличие: 0/5/мало/>10/пусто", ""),
            crate::forms::Field::choice(
                "Единица срока",
                "UNKNOWN",
                &["HOURS", "CALENDAR_DAYS", "BUSINESS_DAYS", "UNKNOWN"],
            ),
            crate::forms::Field::text("Срок min", ""),
            crate::forms::Field::text("Срок max", ""),
            crate::forms::Field::text("Исходный текст срока", ""),
            crate::forms::Field::text("MOQ в order unit", "1"),
            crate::forms::Field::text("Step в order unit", "1"),
            crate::forms::Field::text("Склад (необязательно)", ""),
            crate::forms::Field::text("Время ручного наблюдения UTC ms", now.to_string()),
            crate::forms::Field::text("HTTPS URL (сохранить; не открывать)", ""),
            crate::forms::Field::multiline("Комментарий", ""),
            crate::forms::Field::text("External offer ID (необязательно)", ""),
        ];
        let values = match crate::forms::edit(
            self.window,
            "Ручное предложение — Ручной ввод, без recheck/API order",
            fields,
        ) {
            Ok(Some(values)) => values,
            Ok(None) => return,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let result = (|| {
            let line = values[0]
                .trim()
                .parse::<usize>()
                .map_err(|_| "MANUAL_GROUP: строка группы должна быть числом".to_string())?;
            let group = self
                .draft
                .groups
                .iter()
                .find(|group| group.source_line == line)
                .cloned()
                .ok_or_else(|| "MANUAL_GROUP: группа не найдена".to_string())?;
            if values[1] != group.raw {
                return Err("MANUAL_GROUP: исходный raw номер изменился".to_string());
            }
            let integer = |index: usize| {
                values[index]
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| format!("MANUAL_NUMBER: неверное поле {}", index + 1))
            };
            let basis = crate::offers::PriceBasis::parse(&values[9])
                .ok_or_else(|| "BASIS_INVALID".to_string())?;
            let unit = crate::offers::DeliveryUnit::parse(&values[12])
                .ok_or_else(|| "DELIVERY_UNIT_INVALID".to_string())?;
            let (minimum, maximum) = if unit == crate::offers::DeliveryUnit::Unknown {
                (None, None)
            } else {
                (Some(integer(13)?), Some(integer(14)?))
            };
            let delivery =
                crate::offers::Delivery::new(unit, minimum, maximum, optional_text(&values[15]))?;
            let match_type = crate::offers::MatchType::parse(&values[7])
                .ok_or_else(|| "MATCH_TYPE_INVALID".to_string())?;
            let storage = self
                .storage
                .lock()
                .map_err(|_| "Хранилище недоступно".to_string())?;
            let source = storage
                .manual_source_id()
                .map_err(|error| error.to_string())?;
            let mut offer = crate::offers::Offer::manual(
                &group,
                source,
                values[2].trim().to_string(),
                optional_text(&values[3]),
                values[4].clone(),
                values[5].clone(),
                values[6].trim().to_string(),
                match_type,
                crate::pricing::parse_money(&values[8])?,
                basis,
                integer(10)?,
                crate::offers::Availability::parse(&values[11])?,
                delivery,
                integer(16)?,
                integer(17)?,
                optional_text(&values[18]),
                integer(19)?,
                optional_text(&values[20]),
                optional_text(&values[21]),
                optional_text(&values[22]),
            )?;
            if match_type == crate::offers::MatchType::DirectAnalog {
                offer.analog_provenance = Some(
                    crate::analogs::operator_provenance(
                        &storage,
                        &group.normalized,
                        group.selected_type,
                        &offer.offered_normalized,
                        &offer.offered_type,
                        offer.brand.as_deref(),
                    )
                    .map_err(|error| error.to_string())?,
                );
            }
            let rules = crate::pricing::load_rules(&storage).map_err(|error| error.to_string())?;
            let pricing_warning = crate::pricing::recalculate(&mut offer, &rules, false).err();
            drop(storage);
            Ok((offer, pricing_warning))
        })();
        match result {
            Ok((offer, warning)) => {
                self.draft.offers.push(offer);
                self.mark_recovery_dirty();
                self.stock_view = true;
                self.refresh_commercial_list();
                self.set_status(&match warning {
                    Some(warning) => format!("Ручное предложение добавлено с диагностикой: {warning}"),
                    None => "Ручное предложение добавлено: «Ручной ввод»; онлайн-актуальность и API order не утверждаются.".to_string(),
                });
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn add_alternative(&mut self) {
        if !self.ensure_editable() {
            return;
        }
        let Some(id) = self.selected_stable_id() else {
            self.set_status("Выберите строку для добавления альтернативы.");
            return;
        };
        let already_primary = if let Some(offer) = self.draft.offers.get_mut(id as usize) {
            if offer.primary {
                true
            } else {
                offer.in_proposal = true;
                false
            }
        } else {
            false
        };
        if already_primary {
            self.set_status("Строка уже является основной; выбор не изменён.");
            return;
        }
        self.mark_recovery_dirty();
        self.refresh_commercial_list();
        self.set_status("Альтернатива добавлена. Основной вариант автоматически не назначается.");
    }

    fn make_primary(&mut self) {
        if !self.ensure_editable() {
            return;
        }
        let Some(id) = self.selected_stable_id() else {
            self.set_status("Выберите основной вариант.");
            return;
        };
        let Some(offer) = self.draft.offers.get(id as usize).cloned() else {
            return;
        };
        let Some(group) = self.group_for(&offer).cloned() else {
            self.set_status("Группа выбранной строки отсутствует.");
            return;
        };
        if offer.sale_price_kop.is_none() || offer.price_origin == crate::offers::PriceOrigin::None
        {
            self.set_status("Сначала задайте ручную цену либо настройте правило; неизвестная цена не является нулём.");
            return;
        }
        let plan = match crate::pricing::quantity_plan(&offer, group.requested_qty) {
            Ok(plan) => plan,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        if plan.correction_required || plan.shortage.is_some() || plan.unknown_availability {
            let text = format!(
                "Запрошено: {} шт.\nЗаказ: {} {}\nФактически единиц: {}\n{}\n{}\nПодтвердить явно это количество и основной вариант?",
                plan.requested_items,
                plan.order_qty,
                plan.order_unit,
                plan.actual_items,
                if plan.correction_required {
                    "Количество скорректировано по упаковке/MOQ/step."
                } else {
                    "Количество без коррекции."
                },
                if let Some(shortage) = plan.shortage {
                    format!("Частичное предложение: недостаёт {shortage} шт.")
                } else if plan.unknown_availability {
                    "Точное наличие неизвестно — риск виден.".to_string()
                } else {
                    "Наличие подтверждено.".to_string()
                },
            );
            if !confirm(self.window, &text, "Явное подтверждение количества")
            {
                self.set_status("Количество и основной вариант не изменены.");
                return;
            }
        }
        let selected_uuid = offer.id;
        if let Some(selected) = self.draft.offers.get_mut(id as usize) {
            match crate::pricing::apply_quantity_plan(selected, group.requested_qty, true, true) {
                Ok(_) => {
                    selected.in_proposal = true;
                    selected.primary = true;
                }
                Err(error) => {
                    self.set_status(&error);
                    return;
                }
            }
        }
        for other in self
            .draft
            .offers
            .iter_mut()
            .filter(|other| other.group_id == group.id && other.id != selected_uuid)
        {
            other.primary = false;
        }
        self.mark_recovery_dirty();
        self.refresh_commercial_list();
        self.set_status(
            "Основной вариант назначен явно; сортировка и поздние строки его не заменяют.",
        );
    }
}

impl App {
    fn save_draft(&mut self) {
        if !self.ensure_editable() || !self.ensure_groups() {
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::proposals::save(&storage, &mut self.draft).map_err(|error| error.to_string())
            });
        match result {
            Ok(()) => {
                self.mark_recovery_dirty();
                self.start_autosave();
                let summary = crate::proposals::summary(&self.draft).ok();
                self.update_total();
                self.set_status(&format!(
                    "Черновик {} v{} сохранён без выдачи и без сети.{}",
                    self.draft.proposal_number,
                    self.draft.version_number,
                    summary
                        .and_then(|summary| summary.warning)
                        .map(|warning| format!(" {warning}"))
                        .unwrap_or_default(),
                ));
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn metadata_dialog(&mut self) {
        if !self.ensure_editable() {
            return;
        }
        let fields = vec![
            crate::forms::Field::text(
                "Имя клиента (необязательно)",
                self.draft.client_name.clone().unwrap_or_default(),
            ),
            crate::forms::Field::text(
                "Контакт (необязательно)",
                self.draft.client_contact.clone().unwrap_or_default(),
            ),
            crate::forms::Field::text(
                "Срок действия: часы 1…720",
                self.draft.validity_hours.to_string(),
            ),
            crate::forms::Field::multiline(
                "Комментарий",
                self.draft.comment.clone().unwrap_or_default(),
            ),
        ];
        match crate::forms::edit(self.window, "Параметры предложения", fields) {
            Ok(Some(values)) => {
                match values[2].trim().parse::<i64>() {
                    Ok(hours) if (1..=720).contains(&hours) => {
                        self.draft.client_name = optional_text(&values[0]);
                        self.draft.client_contact = optional_text(&values[1]);
                        self.draft.validity_hours = hours;
                        self.draft.comment = optional_text(&values[3]);
                        self.mark_recovery_dirty();
                        self.set_status("Параметры несохранённой версии обновлены. Срок отсчитывается от выдачи.");
                    }
                    _ => self.set_status("VALIDITY_RANGE: введите 1…720 часов"),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn issue_proposal(&mut self) {
        if !self.ensure_editable() || !self.ensure_groups() {
            return;
        }
        let summary = match crate::proposals::summary(&self.draft) {
            Ok(summary) => summary,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        if let Some(warning) = &summary.warning
            && !confirm(
                self.window,
                &format!("{warning}.\nВыдать предложение с явным предупреждением?"),
                "Неполный итог",
            )
        {
            return;
        }
        let zero = self
            .draft
            .offers
            .iter()
            .any(|offer| offer.primary && offer.sale_price_kop == Some(0));
        let zero_confirmed = zero
            && confirm(
                self.window,
                "В выбранных строках есть нулевая РУЧНАЯ цена склада без закупки. Подтверждаете документ с нулевой продажной ценой?",
                "Подтверждение нулевой цены",
            );
        if zero && !zero_confirmed {
            self.set_status("Выдача отменена; нулевая цена не подтверждена.");
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::proposals::issue(&storage, &mut self.draft, zero_confirmed)
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(summary) => {
                self.mark_recovery_dirty();
                let pending: Vec<_> = self
                    .draft
                    .offers
                    .iter()
                    .filter(|offer| {
                        offer.primary && offer.source_type == crate::offers::SourceType::OwnStock
                    })
                    .map(|offer| offer.group_id)
                    .collect();
                for group in &mut self.draft.groups {
                    if pending.contains(&group.id) {
                        group.stock_issue_state = crate::offers::StockIssueState::Pending;
                    }
                }
                self.update_total();
                self.set_status(&format!(
                    "Предложение {} v{} выдано: {} RUB; выбрано {} из {}. Версия неизменяема; PDF относится к R1-T08.",
                    self.draft.proposal_number, self.draft.version_number,
                    crate::pricing::format_money(summary.total_kop).unwrap_or_default(), summary.selected_groups, summary.group_count,
                ));
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn new_version(&mut self) {
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                let mut next = crate::proposals::create_next_version(&storage, &self.draft)
                    .map_err(|error| error.to_string())?;
                let rules =
                    crate::pricing::load_rules(&storage).map_err(|error| error.to_string())?;
                crate::pricing::recalculate_all(&mut next.offers, &rules, false);
                Ok(next)
            });
        match result {
            Ok(next) => {
                let previous = self.draft.version_number;
                self.draft = next;
                self.mark_recovery_dirty();
                self.stock_view = true;
                self.refresh_commercial_list();
                self.set_status(&format!(
                    "Есть новый черновик v{}. Активной остаётся выданная v{} до выдачи новой.",
                    self.draft.version_number, previous
                ));
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn show_versions(&mut self) {
        let Some(id) = self.draft.proposal_id else {
            self.set_status("Сначала сохраните предложение.");
            return;
        };
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::proposals::versions(&storage, id).map_err(|error| error.to_string())
            });
        match result {
            Ok(versions) => {
                let mut text = format!("Предложение: {}\r\n\r\n", self.draft.proposal_number);
                for version in versions {
                    text.push_str(&format!(
                        "v{}: {}; активная={}; superseded_by={}; итог={} RUB; выбрано {}/{}; valid_until_utc={}; истекла={}\r\nID: {}\r\n\r\n",
                        version.version_number,
                        if version.issued_utc.is_some() { "ISSUED" } else { "DRAFT" }, version.active,
                        version.superseded_by.map(|id| crate::sha256::hex(&id)).unwrap_or_else(|| "—".to_string()),
                        crate::pricing::format_money(version.total_kop).unwrap_or_default(), version.selected_groups, version.group_count,
                        version.valid_until_utc.map(|value| value.to_string()).unwrap_or_else(|| "—".to_string()), version.expired,
                        crate::sha256::hex(&version.id),
                    ));
                }
                if let Err(error) = self.show_text_page(&text) {
                    self.set_status(&error);
                }
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn proposal_transition(&mut self, target: crate::proposals::ProposalState) {
        let Some(id) = self.draft.proposal_id else {
            self.set_status("Сначала сохраните предложение.");
            return;
        };
        if matches!(
            target,
            crate::proposals::ProposalState::Closed | crate::proposals::ProposalState::Cancelled
        ) && !confirm(
            self.window,
            &format!(
                "Явно выполнить переход в {}? Выданные версии не удаляются.",
                target.as_str()
            ),
            "Состояние предложения",
        ) {
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::proposals::transition(&storage, id, target)
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(()) => self.set_status(&format!("Состояние предложения: {}.", target.as_str())),
            Err(error) => self.set_status(&error),
        }
    }

    fn stock_issue(&mut self) {
        let Some(proposal) = self.draft.proposal_id else {
            self.set_status("Сначала выдайте предложение.");
            return;
        };
        let Some(id) = self.selected_stable_id() else {
            self.set_status("Выберите основную складскую строку.");
            return;
        };
        let Some(offer) = self.draft.offers.get(id as usize) else {
            return;
        };
        if !offer.primary || offer.source_type != crate::offers::SourceType::OwnStock {
            self.set_status("Отметка доступна только для основной строки OWN_STOCK.");
            return;
        }
        let group = offer.group_id;
        if !confirm(
            self.window,
            "Отметить выдачу со склада оператором? Остаток не резервируется и не списывается; выполните складскую операцию отдельно.",
            "Складская выдача",
        ) {
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::proposals::mark_stock_issued(&storage, proposal, group)
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(()) => {
                if let Some(group) = self.draft.groups.iter_mut().find(|item| item.id == group) {
                    group.stock_issue_state = crate::offers::StockIssueState::IssuedByOperator;
                }
                self.mark_recovery_dirty();
                self.set_status("Выдача отмечена оператором. Остаток sklad.db не изменён; резерв/списание отсутствуют.");
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn rules_dialog(&mut self) {
        let initial = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::pricing::load_rules(&storage).map_err(|error| error.to_string())
            });
        let rules = match initial {
            Ok(rules) => rules,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let fields = vec![
            crate::forms::Field::choice("Уровень", "GLOBAL", &["GLOBAL", "SOURCE", "SUPPLIER"]),
            crate::forms::Field::text("Владелец: пусто/MANUAL для SOURCE; имя для SUPPLIER", ""),
            crate::forms::Field::multiline(
                "Диапазоны: from RUB;to RUB|пусто;M %;Nmin RUB;F RUB;step RUB",
                crate::pricing::rules_editor_text(
                    &rules,
                    crate::pricing::RuleLevel::Global,
                    None,
                    None,
                ),
            ),
        ];
        let values =
            match crate::forms::edit(self.window, "Правила наценки — checked integer RUB", fields)
            {
                Ok(Some(values)) => values,
                Ok(None) => return,
                Err(error) => {
                    self.set_status(&error);
                    return;
                }
            };
        let level = match crate::pricing::RuleLevel::parse(&values[0]) {
            Some(level) => level,
            None => return,
        };
        let owner = optional_text(&values[1]);
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                let (source, supplier) = match level {
                    crate::pricing::RuleLevel::Global if owner.is_none() => (None, None),
                    crate::pricing::RuleLevel::Source
                        if owner.as_deref().is_none_or(|owner| owner == "MANUAL") =>
                    {
                        (
                            Some(
                                storage
                                    .manual_source_id()
                                    .map_err(|error| error.to_string())?,
                            ),
                            None,
                        )
                    }
                    crate::pricing::RuleLevel::Supplier if owner.is_some() => (None, owner.clone()),
                    _ => return Err("PRICE_RULE_OWNER: проверьте владельца уровня".to_string()),
                };
                let parsed =
                    crate::pricing::parse_rule_lines(&values[2], level, source, supplier.clone())?;
                crate::pricing::replace_rules(&storage, level, source, supplier, parsed)
                    .map_err(|error| error.to_string())?;
                let rules =
                    crate::pricing::load_rules(&storage).map_err(|error| error.to_string())?;
                let issued = self
                    .draft
                    .is_issued(&storage)
                    .map_err(|error| error.to_string())?;
                Ok((rules, issued))
            });
        match result {
            Ok((rules, issued)) => {
                let errors = if issued {
                    0
                } else {
                    crate::pricing::recalculate_all(&mut self.draft.offers, &rules, false)
                };
                self.mark_recovery_dirty();
                self.refresh_commercial_list();
                self.set_status(&format!("Правила сохранены атомарно. Пересчитаны только невыданные RULE; MANUAL и выданные версии сохранены. Ошибок строк: {errors}."));
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn recalculate_manual(&mut self) {
        if !self.ensure_editable() {
            return;
        }
        if !confirm(
            self.window,
            "Пересчитать РУЧНЫЕ цены поставщиков по текущим правилам? Происхождение станет RULE. Ручная цена собственного склада не изменится.",
            "Пересчёт ручных цен",
        ) {
            return;
        }
        let rules = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::pricing::load_rules(&storage).map_err(|error| error.to_string())
            });
        match rules {
            Ok(rules) => {
                let errors = crate::pricing::recalculate_all(&mut self.draft.offers, &rules, true);
                self.mark_recovery_dirty();
                self.refresh_commercial_list();
                self.set_status(&format!("Ручные цены поставщиков пересчитаны; склад MANUAL сохранён. Ошибок строк: {errors}."));
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn toggle_filter(&mut self, id: usize) {
        let checked = match id {
            ID_FILTER_EXACT => {
                self.filters.exact_only = !self.filters.exact_only;
                self.filters.exact_only
            }
            ID_FILTER_ANALOG => {
                self.filters.analogs_only = !self.filters.analogs_only;
                self.filters.analogs_only
            }
            ID_FILTER_STOCK => {
                self.filters.in_stock_only = !self.filters.in_stock_only;
                self.filters.in_stock_only
            }
            _ => return,
        };
        set_menu_check(self.window, id, checked);
        self.save_ui_settings();
        self.refresh_commercial_list();
        self.set_status("Фильтр применён к лёгким индексам; выбор основного варианта не изменён.");
    }

    fn filter_source(&mut self) {
        let current = self.filters.source.clone().unwrap_or_default();
        match crate::forms::edit(
            self.window,
            "Фильтр источника/поставщика",
            vec![crate::forms::Field::text(
                "Точное имя; пусто — сброс",
                current,
            )],
        ) {
            Ok(Some(values)) => {
                if values[0].len() > 256 {
                    self.set_status("FILTER_SOURCE_LIMIT: имя источника не более 256 байт");
                    return;
                }
                self.filters.source = optional_text(&values[0]);
                self.save_ui_settings();
                self.refresh_commercial_list();
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn filter_price(&mut self) {
        let current = self
            .filters
            .maximum_price
            .map(|value| crate::pricing::format_money(value).unwrap_or_default())
            .unwrap_or_default();
        match crate::forms::edit(
            self.window,
            "Максимальная продажная цена",
            vec![crate::forms::Field::text("RUB; пусто — сброс", current)],
        ) {
            Ok(Some(values)) => {
                if values[0].trim().is_empty() {
                    self.filters.maximum_price = None;
                    self.save_ui_settings();
                    self.refresh_commercial_list();
                    return;
                }
                match crate::pricing::parse_money(&values[0]) {
                    Ok(value) => {
                        self.filters.maximum_price = Some(value);
                        self.save_ui_settings();
                        self.refresh_commercial_list();
                    }
                    Err(error) => self.set_status(&error),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn filter_delivery(&mut self) {
        let current = self
            .filters
            .maximum_delivery
            .map(|(value, _)| value.to_string())
            .unwrap_or_default();
        let unit = self
            .filters
            .maximum_delivery
            .map(|(_, unit)| unit.as_str())
            .unwrap_or("HOURS");
        let fields = vec![
            crate::forms::Field::text("Максимум; пусто — сброс", current),
            crate::forms::Field::choice(
                "Единица",
                unit,
                &["HOURS", "CALENDAR_DAYS", "BUSINESS_DAYS"],
            ),
        ];
        match crate::forms::edit(self.window, "Максимальный срок", fields) {
            Ok(Some(values)) => {
                if values[0].trim().is_empty() {
                    self.filters.maximum_delivery = None;
                    self.save_ui_settings();
                    self.refresh_commercial_list();
                    return;
                }
                match (
                    values[0].trim().parse::<i64>(),
                    crate::offers::DeliveryUnit::parse(&values[1]),
                ) {
                    (Ok(value), Some(unit)) if value >= 0 => {
                        self.filters.maximum_delivery = Some((value, unit));
                        self.save_ui_settings();
                        self.refresh_commercial_list();
                    }
                    _ => self.set_status("DELIVERY_FILTER: нужны неотрицательный срок и единица"),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn clear_filters(&mut self) {
        self.filters = Filters::default();
        for id in [ID_FILTER_EXACT, ID_FILTER_ANALOG, ID_FILTER_STOCK] {
            set_menu_check(self.window, id, false);
        }
        self.save_ui_settings();
        self.refresh_commercial_list();
        self.set_status("Все фильтры сброшены; коммерческие данные и выбор сохранены.");
    }

    fn copy_number(&mut self) {
        let Some(id) = self.selected_stable_id() else {
            self.set_status("Выберите строку для копирования номера.");
            return;
        };
        if let Some(offer) = self.draft.offers.get(id as usize) {
            match copy_text(&offer.offered_raw) {
                Ok(()) => self.set_status("Raw номер скопирован без нормализованной подмены."),
                Err(error) => self.set_status(&error),
            }
        }
    }
}

impl App {
    fn group_rows(&mut self) {
        let sorted = std::mem::take(&mut self.indices);
        let mut grouped = Vec::with_capacity(sorted.len() + self.draft.groups.len());
        for (index, group) in self.draft.groups.iter().enumerate() {
            grouped.push(GROUP_ROW | index as u32);
            if self.collapsed_groups.contains(&group.id) {
                continue;
            }
            grouped.extend(sorted.iter().copied().filter(|id| {
                self.draft
                    .offers
                    .get(*id as usize)
                    .is_some_and(|offer| offer.group_id == group.id)
            }));
        }
        self.indices = grouped;
    }

    fn toggle_group(&mut self) {
        if !self.stock_view {
            self.set_status("Свертывание доступно в коммерческих результатах.");
            return;
        }
        let Some(selected) = self.selected_stable_id() else {
            self.set_status("Выберите заголовок либо строку группы.");
            return;
        };
        let group_id = if selected & GROUP_ROW != 0 {
            self.draft
                .groups
                .get((selected & !GROUP_ROW) as usize)
                .map(|group| group.id)
        } else {
            self.draft
                .offers
                .get(selected as usize)
                .map(|offer| offer.group_id)
        };
        let Some(group_id) = group_id else {
            return;
        };
        let collapsed = !self.collapsed_groups.insert(group_id);
        if collapsed {
            self.collapsed_groups.remove(&group_id);
        }
        self.refresh_commercial_list();
        if let Some(index) = self
            .draft
            .groups
            .iter()
            .position(|group| group.id == group_id)
        {
            self.selected_id = Some(GROUP_ROW | index as u32);
            self.restore_selection();
        }
        self.set_status(if collapsed {
            "Группа развернута; состав и primary не изменены."
        } else {
            "Группа свернута; строки скрыты только визуально, состав и primary сохранены."
        });
    }

    fn current_client_document(&self) -> Result<Option<crate::client::StoredDocument>, String> {
        let storage = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())?;
        let version_id = if let Some(version) = self.export_override {
            version
        } else {
            let Some(proposal) = self.draft.proposal_id else {
                return Ok(None);
            };
            let active: Option<Vec<u8>> = storage
                .reader()
                .query_row(
                    "SELECT active_version_id FROM proposals WHERE id=?1",
                    [proposal.as_slice()],
                    |row| row.get(0),
                )
                .map_err(|error| error.to_string())?;
            let Some(active) = active else {
                return Ok(None);
            };
            active
                .as_slice()
                .try_into()
                .map_err(|_| "CLIENT_VERSION_ID".to_string())?
        };
        crate::client::load(&storage, version_id)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn copy_client_text(&mut self) {
        let result = self.current_client_document().and_then(|stored| {
            let stored = stored
                .ok_or_else(|| "Сначала выдайте либо откройте выданную версию.".to_string())?;
            let text = crate::client::text(&stored.document)?;
            copy_text(&text)?;
            Ok((stored.document.number, stored.document.version))
        });
        match result {
            Ok((number, version)) => self.set_status(&format!("Безопасный текст {number} v{version} скопирован. Закупка, маржа, правила и секреты не входят в клиентскую модель.")),
            Err(error) => self.set_status(&error),
        }
    }

    fn load_ui_settings(&mut self) -> Result<(), String> {
        let storage = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())?;
        if let Some(value) = storage
            .setting("ui_history_page_size")
            .map_err(|error| error.to_string())?
        {
            let size = value
                .parse::<i64>()
                .map_err(|_| "UI_SETTINGS: неверный размер страницы".to_string())?;
            if matches!(size, 50 | 100 | 200) {
                self.history_filter.page_size = size;
            }
        }
        let Some(value) = storage
            .setting("ui_result_settings")
            .map_err(|error| error.to_string())?
        else {
            return Ok(());
        };
        drop(storage);
        let fields: Vec<_> = value.splitn(9, ';').collect();
        if fields.len() != 9 {
            return Err("UI_SETTINGS: повреждён формат; выполните сброс UI".to_string());
        }
        self.filters.exact_only = fields[0] == "1";
        self.filters.analogs_only = fields[1] == "1";
        self.filters.in_stock_only = fields[2] == "1";
        self.filters.maximum_price = if fields[3].is_empty() {
            None
        } else {
            Some(
                fields[3]
                    .parse()
                    .map_err(|_| "UI_SETTINGS: цена".to_string())?,
            )
        };
        if fields[4].is_empty() {
            self.filters.maximum_delivery = None;
        } else {
            let maximum = fields[4]
                .parse()
                .map_err(|_| "UI_SETTINGS: срок".to_string())?;
            let unit = crate::offers::DeliveryUnit::parse(fields[5])
                .filter(|unit| *unit != crate::offers::DeliveryUnit::Unknown)
                .ok_or_else(|| "UI_SETTINGS: единица срока".to_string())?;
            self.filters.maximum_delivery = Some((maximum, unit));
        }
        let widths: Vec<_> = fields[6].split(',').collect();
        if widths.len() == 15 {
            for (index, width) in widths.into_iter().enumerate() {
                let width = width
                    .parse::<i32>()
                    .map_err(|_| "UI_SETTINGS: ширина".to_string())?;
                if (40..=500).contains(&width) {
                    self.column_widths[index] = width;
                }
            }
        }
        let length = fields[7]
            .parse::<usize>()
            .map_err(|_| "UI_SETTINGS: источник".to_string())?;
        if fields[8].len() != length || length > 256 {
            return Err("UI_SETTINGS: длина источника".to_string());
        }
        self.filters.source = if fields[8].is_empty() {
            None
        } else {
            Some(fields[8].to_string())
        };
        for index in 0..15 {
            unsafe {
                SendMessageW(
                    self.controls.list,
                    LVM_SETCOLUMNWIDTH,
                    index,
                    self.scale(self.column_widths[index]) as isize,
                );
            }
        }
        for (id, checked) in [
            (ID_FILTER_EXACT, self.filters.exact_only),
            (ID_FILTER_ANALOG, self.filters.analogs_only),
            (ID_FILTER_STOCK, self.filters.in_stock_only),
        ] {
            set_menu_check(self.window, id, checked);
        }
        Ok(())
    }

    fn save_ui_settings(&self) {
        let widths = (0..15)
            .map(
                |index| unsafe { SendMessageW(self.controls.list, LVM_FIRST + 29, index, 0) }
                    as i32,
            )
            .map(|width| {
                (width * 96 / self.dpi.max(1) as i32)
                    .clamp(40, 500)
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(",");
        let (delivery, unit) = self
            .filters
            .maximum_delivery
            .map(|(value, unit)| (value.to_string(), unit.as_str()))
            .unwrap_or_else(|| (String::new(), ""));
        let source = self.filters.source.as_deref().unwrap_or("");
        let value = format!(
            "{};{};{};{};{delivery};{unit};{widths};{};{source}",
            u8::from(self.filters.exact_only),
            u8::from(self.filters.analogs_only),
            u8::from(self.filters.in_stock_only),
            self.filters
                .maximum_price
                .map(|value| value.to_string())
                .unwrap_or_default(),
            source.len()
        );
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                storage
                    .save_setting("ui_result_settings", value)
                    .map_err(|error| error.to_string())
            });
        if let Err(error) = result {
            self.set_status(&error);
        }
    }

    fn reset_ui(&mut self) {
        if !confirm(
            self.window,
            "Сбросить только фильтры, ширины колонок и размер страницы? История, черновики, цены и выданные версии не удаляются.",
            "Сброс настроек UI",
        ) {
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                storage
                    .reset_ui_settings()
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(()) => {
                self.filters = Filters::default();
                self.column_widths = COLUMN_WIDTHS;
                self.history_filter = crate::history::Filter {
                    page_size: 100,
                    ..Default::default()
                };
                for id in [ID_FILTER_EXACT, ID_FILTER_ANALOG, ID_FILTER_STOCK] {
                    set_menu_check(self.window, id, false);
                }
                for index in 0..15 {
                    unsafe {
                        SendMessageW(
                            self.controls.list,
                            LVM_SETCOLUMNWIDTH,
                            index,
                            self.scale(self.column_widths[index]) as isize,
                        );
                    }
                }
                self.refresh_commercial_list();
                self.set_status("Настройки UI сброшены; коммерческие данные и история сохранены.");
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn mark_recovery_dirty(&mut self) {
        if self.suspend_dirty {
            return;
        }
        self.recovery_dirty = true;
        self.recovery_due = Some(Instant::now() + Duration::from_millis(400));
    }

    fn start_autosave(&mut self) {
        if !self.recovery_dirty || self.autosave_worker.is_some() {
            return;
        }
        let snapshot = crate::recovery::Snapshot {
            editor: self.editor_cache.clone(),
            draft: self.draft.clone(),
        };
        self.recovery_dirty = false;
        self.recovery_due = None;
        let cancel = Arc::new((Mutex::new(false), Condvar::new()));
        let (sender, receiver) = mpsc::channel();
        let storage = Arc::clone(&self.storage);
        let thread = thread::Builder::new()
            .name("partsprice-recovery".to_string())
            .spawn(move || {
                let result = storage
                    .lock()
                    .map_err(|_| "Хранилище недоступно".to_string())
                    .and_then(|storage| {
                        crate::recovery::save(&storage, &snapshot)
                            .map_err(|error| error.to_string())
                    });
                let _ = sender.send(result);
            });
        match thread {
            Ok(thread) => {
                self.autosave_worker = Some(Worker {
                    cancel,
                    thread: Some(thread),
                });
                self.autosave_receiver = Some(receiver);
            }
            Err(error) => {
                self.recovery_dirty = true;
                self.set_status(&format!("Автосохранение не запущено: {error}"));
            }
        }
    }

    fn poll_autosave(&mut self) {
        let result = self
            .autosave_receiver
            .as_ref()
            .and_then(|receiver| receiver.try_iter().last());
        let Some(result) = result else { return };
        self.autosave_worker.take();
        self.autosave_receiver = None;
        match result {
            Ok(time) => self.set_status(&format!(
                "Автосохранение зафиксировано: {time} UTC ms; выдача/поиск/сеть не запускались."
            )),
            Err(error) => {
                self.recovery_dirty = true;
                self.set_status(&format!(
                    "Автосохранение не выполнено: {error}. Прежний committed черновик сохранён."
                ));
            }
        }
    }

    fn recovery_timer(&mut self) {
        self.poll_autosave();
        if self.recovery_dirty && self.recovery_due.is_some_and(|due| Instant::now() >= due) {
            self.start_autosave();
        }
    }

    fn flush_autosave(&mut self) -> Result<(), String> {
        self.start_autosave();
        if let Some(worker) = self.autosave_worker.take() {
            drop(worker);
        }
        if let Some(receiver) = self.autosave_receiver.take() {
            let result = receiver
                .recv()
                .map_err(|_| "Автосохранение не вернуло результат".to_string())?;
            if let Err(error) = result {
                self.recovery_dirty = true;
                self.recovery_due = Some(Instant::now());
                return Err(error);
            }
        }
        if self.recovery_dirty {
            return Err("Черновик остаётся несохранённым".to_string());
        }
        Ok(())
    }

    fn offer_recovery(&mut self) {
        let pending = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::recovery::pending(&storage).map_err(|error| error.to_string())
            });
        let pending = match pending {
            Ok(Some(pending)) => pending,
            Ok(None) => return,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        let draft = &pending.snapshot.draft;
        let text = format!(
            "Найден черновик; автосохранение: {} UTC ms.\nИсходные группы: {}; ручные/складские строки: {}; основные: {}; ручные цены: {}.\nКонтакт: {}; комментарий: {}.\n\nДа — «Восстановить» без повторного поиска/заказа.\nНет — «Отклонить» (потребуется второе подтверждение удаления recovery snapshot).",
            pending.autosave_utc,
            draft.groups.len(),
            draft.offers.len(),
            draft.offers.iter().filter(|offer| offer.primary).count(),
            draft
                .offers
                .iter()
                .filter(|offer| offer.price_origin == crate::offers::PriceOrigin::Manual)
                .count(),
            if draft.client_name.is_some() || draft.client_contact.is_some() {
                "есть"
            } else {
                "нет"
            },
            if draft.comment.is_some() {
                "есть"
            } else {
                "нет"
            },
        );
        if confirm(self.window, &text, "Восстановить или отклонить черновик")
        {
            self.suspend_dirty = true;
            self.editor_cache = pending.snapshot.editor.clone();
            let _ = set_editor_text(self.controls.input, &pending.snapshot.editor);
            self.draft = pending.snapshot.draft;
            self.stock_view = !self.draft.offers.is_empty();
            self.history_mode = false;
            self.refresh_commercial_list();
            self.suspend_dirty = false;
            if let Ok(storage) = self.storage.lock()
                && let Ok(mut log) = crate::db::DiagnosticLog::open(&storage.directory)
            {
                let _ = log.append(crate::db::LogEvent::DraftRecovered);
            }
            self.set_status(&format!("Восстановлен снимок {}: исходные строки/QTY, ручные и складские предложения, primary, MANUAL цены, контакт/комментарий. Поиск и сеть не запускались.", pending.autosave_utc));
        } else if confirm(
            self.window,
            "Отклонить и удалить только recovery snapshot? Выданные версии и история не изменятся.",
            "Подтверждение отклонения черновика",
        ) {
            let result = self
                .storage
                .lock()
                .map_err(|_| "Хранилище недоступно".to_string())
                .and_then(|storage| {
                    crate::recovery::discard(&storage).map_err(|error| error.to_string())
                });
            match result {
                Ok(()) => self.set_status(
                    "Recovery snapshot отклонён и удалён; выданные версии не изменены.",
                ),
                Err(error) => self.set_status(&error),
            }
        } else {
            self.set_status(
                "Черновик оставлен в хранилище и будет предложен при следующем запуске.",
            );
        }
    }

    fn start_backup(&mut self, only_if_changed: bool) {
        if self.worker.is_some() {
            if !only_if_changed {
                self.set_status("Дождитесь завершения текущей фоновой операции перед backup.");
            }
            return;
        }
        self.start_job(
            Job::Backup { only_if_changed },
            "Проверка изменений и backup выполняются после открытия окна в фоне…",
        );
    }

    fn show_backups(&mut self) {
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| storage.backup_paths().map_err(|error| error.to_string()));
        match result {
            Ok(paths) => {
                let mut text = format!("{}\r\n\r\n", crate::history::BACKUP_BOUNDARY);
                for path in paths {
                    text.push_str(&format!("{}\r\n", path.display()));
                }
                if let Err(error) = self.show_text_page(&text) {
                    self.set_status(&error);
                }
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn restore_backup(&mut self) {
        if self.worker.is_some() {
            self.set_status("Завершите фоновую операцию перед восстановлением.");
            return;
        }
        let path = match choose_database_file(self.window, "Выберите проверенный backup PartsPrice")
        {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        if !confirm(
            self.window,
            &format!(
                "Восстановить выбранную копию после проверки и safety-copy текущей БД?\n{}\nВторой writer будет заблокирован тем же instance mutex.",
                crate::history::BACKUP_BOUNDARY
            ),
            "Восстановление PartsPrice",
        ) {
            return;
        }
        if let Err(error) = self.flush_autosave() {
            self.set_status(&error);
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|mut storage| {
                storage.restore(&path).map_err(|error| error.to_string())?;
                let reentry = crate::security::mark_unavailable_secrets(&storage)
                    .map_err(|error| error.to_string())?;
                if let Ok(mut log) = crate::db::DiagnosticLog::open(&storage.directory) {
                    let _ = log.append(crate::db::LogEvent::RestoreComplete);
                }
                Ok(reentry)
            });
        match result {
            Ok(reentry) => {
                self.suspend_dirty = true;
                self.draft = crate::proposals::Draft::new(Vec::new(), Vec::new());
                self.editor_cache.clear();
                let _ = set_editor_text(self.controls.input, "");
                self.indices.clear();
                self.history_rows.clear();
                self.stock_view = false;
                self.history_mode = false;
                self.suspend_dirty = false;
                unsafe {
                    SendMessageW(self.controls.list, LVM_SETITEMCOUNT, 0, 0);
                }
                self.update_total();
                self.set_status(&format!("Проверенная копия восстановлена после safety-copy. История доступна; источников с повторным вводом доступа: {reentry}. {}", crate::history::BACKUP_BOUNDARY));
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn set_table_headers(&self, history: bool) {
        let commercial = [
            "Группа",
            "Источник",
            "Совпадение",
            "Бренд",
            "Номер",
            "Наименование",
            "Наличие",
            "Склад",
            "Срок",
            "Закупка / basis",
            "Продажа",
            "MOQ / step",
            "Наблюдение UTC ms",
            "Диагностика / provenance",
            "Выбор / заказ / маржа",
        ];
        let history_titles = [
            "Номер",
            "Создано UTC ms",
            "Состояние",
            "Клиент",
            "Версия",
            "Итог RUB",
            "Выбрано",
            "Обновлено UTC ms",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
        ];
        for index in 0..15 {
            let mut title = wide(if history {
                history_titles[index]
            } else {
                commercial[index]
            });
            let mut column: ListColumn = unsafe { zeroed() };
            column.mask = LVCF_TEXT | LVCF_WIDTH;
            column.text = title.as_mut_ptr();
            column.text_max = title.len() as i32;
            column.width = self.scale(if history {
                [220, 140, 150, 160, 70, 110, 90, 140, 0, 0, 0, 0, 0, 0, 0][index]
            } else {
                self.column_widths[index]
            });
            unsafe {
                SendMessageW(
                    self.controls.list,
                    LVM_FIRST + 96,
                    index,
                    &mut column as *mut _ as isize,
                );
            }
        }
    }

    fn open_history(&mut self, next: bool) {
        self.close_notices();
        let cursor = if next {
            let Some(cursor) = self.history_cursor else {
                self.set_status("Следующей страницы нет.");
                return;
            };
            Some(cursor)
        } else {
            None
        };
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::history::page(&storage, self.history_filter.clone(), cursor)
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(page) => {
                self.history_mode = true;
                self.stock_view = false;
                self.export_override = None;
                self.history_cursor = page.next;
                self.history_rows = page.rows;
                self.indices = (0..self.history_rows.len() as u32).collect();
                self.selected_id = None;
                self.set_table_headers(true);
                unsafe {
                    SendMessageW(self.controls.list, LVM_SETITEMCOUNT, self.indices.len(), 0);
                    InvalidateRect(self.controls.list, null(), 0);
                    SetFocus(self.controls.list);
                }
                self.set_status(&format!("История: {} заголовков; размер страницы {}; позиции не загружались. Следующая страница: {}.", self.indices.len(), self.history_filter.page_size, self.history_cursor.is_some()));
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn history_filters(&mut self) {
        let fields = vec![
            crate::forms::Field::text(
                "Дата от UTC ms (включительно)",
                self.history_filter
                    .from_utc
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            crate::forms::Field::text(
                "Дата до UTC ms (исключительно)",
                self.history_filter
                    .to_utc
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            crate::forms::Field::text(
                "Имя клиента, точное",
                self.history_filter.client.clone().unwrap_or_default(),
            ),
            crate::forms::Field::choice(
                "Состояние",
                self.history_filter.state.as_deref().unwrap_or(""),
                &[
                    "",
                    "DRAFT",
                    "ISSUED",
                    "OPTION_SELECTED",
                    "PARTIALLY_ORDERED",
                    "ORDERED",
                    "CLOSED",
                    "CANCELLED",
                ],
            ),
            crate::forms::Field::text(
                "Raw или normalized номер",
                self.history_filter.normalized.clone().unwrap_or_default(),
            ),
            crate::forms::Field::text(
                "Поставщик, точное имя",
                self.history_filter.supplier.clone().unwrap_or_default(),
            ),
            crate::forms::Field::choice(
                "Заголовков на странице",
                &self.history_filter.page_size.to_string(),
                &["50", "100", "200"],
            ),
        ];
        match crate::forms::edit(self.window, "Фильтры истории — без полной загрузки", fields)
        {
            Ok(Some(values)) => {
                let number = optional_text(&values[4])
                    .map(|value| crate::numbers::normalize(&value))
                    .transpose();
                let parsed = (|| -> Result<crate::history::Filter, String> {
                    let optional_i64 = |index: usize| {
                        if values[index].trim().is_empty() {
                            Ok(None)
                        } else {
                            values[index]
                                .trim()
                                .parse::<i64>()
                                .map(Some)
                                .map_err(|_| format!("HISTORY_DATE: поле {}", index + 1))
                        }
                    };
                    Ok(crate::history::Filter {
                        from_utc: optional_i64(0)?,
                        to_utc: optional_i64(1)?,
                        client: optional_text(&values[2]),
                        state: optional_text(&values[3]),
                        normalized: number?,
                        supplier: optional_text(&values[5]),
                        page_size: values[6]
                            .parse()
                            .map_err(|_| "HISTORY_PAGE_SIZE".to_string())?,
                    })
                })();
                match parsed {
                    Ok(filter) => {
                        self.history_filter = filter;
                        if let Ok(storage) = self.storage.lock() {
                            let _ = storage.save_setting(
                                "ui_history_page_size",
                                self.history_filter.page_size.to_string(),
                            );
                        }
                        self.open_history(false);
                    }
                    Err(error) => self.set_status(&error),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn open_history_version(&mut self) {
        let Some(id) = self.selected_stable_id() else {
            self.set_status("Выберите заголовок истории.");
            return;
        };
        let Some(header) = self.history_rows.get(id as usize) else {
            return;
        };
        let Some(version) = header.active_version_id else {
            self.set_status("У DRAFT нет выданной активной версии; recovery открывается отдельно.");
            return;
        };
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                let stored =
                    crate::client::load(&storage, version).map_err(|error| error.to_string())?;
                let text =
                    crate::client::text(&stored.document).map_err(|error| error.to_string())?;
                Ok(text)
            });
        match result {
            Ok(text) => {
                self.export_override = Some(version);
                if let Err(error) = self.show_text_page(&text) {
                    self.set_status(&error);
                }
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn selected_history_proposal(&self) -> Option<([u8; 16], String)> {
        let id = self.selected_stable_id()?;
        let header = self.history_rows.get(id as usize)?;
        Some((header.id, header.number.clone()))
    }

    fn delete_history(&mut self) {
        let Some((id, number)) = self.selected_history_proposal() else {
            self.set_status("Откройте историю и выберите предложение для удаления.");
            return;
        };
        if !confirm(
            self.window,
            &format!(
                "Удалить {number} и все его внутренние версии из рабочей БД? Предложения с заказами отклоняются. Внешние PDF/текст и прежние backup не удаляются. Автоматического удаления по возрасту нет."
            ),
            "Подтверждение удаления истории",
        ) {
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::history::delete(&storage, id, true).map_err(|error| error.to_string())?;
                if let Ok(mut log) = crate::db::DiagnosticLog::open(&storage.directory) {
                    let _ = log.append(crate::db::LogEvent::HistoryDeleted);
                }
                Ok(())
            });
        match result {
            Ok(()) => {
                self.open_history(false);
                self.set_status("Выбранная история удалена транзакционно; внешние документы и backup сохранены.");
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn recent_dialog(&mut self) {
        let recent = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::recovery::recent(&storage).map_err(|error| error.to_string())
            });
        let recent = match recent {
            Ok(value) => value,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        if recent.is_empty() {
            self.set_status(
                "Последних запросов нет. Записи создаются только после явного локального поиска.",
            );
            return;
        }
        let list = recent
            .iter()
            .enumerate()
            .map(|(index, (time, raw))| format!("{}. [{}] {}", index + 1, time, raw))
            .collect::<Vec<_>>()
            .join("\n");
        let fields = vec![
            crate::forms::Field::text("Номер запроса для явного повтора", "1"),
            crate::forms::Field::multiline("До 20 последних; это поле только для просмотра", list),
        ];
        match crate::forms::edit(
            self.window,
            "Последние запросы — без автоматической сети",
            fields,
        ) {
            Ok(Some(values)) => {
                let index = values[0]
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .and_then(|value| value.checked_sub(1));
                let Some(raw) = index
                    .and_then(|index| recent.get(index))
                    .map(|(_, raw)| raw.clone())
                else {
                    self.set_status("RECENT_REQUEST: выберите номер из списка");
                    return;
                };
                self.editor_cache = raw.clone();
                let _ = set_editor_text(self.controls.input, &raw);
                self.close_notices();
                self.start_search();
                self.set_status("Явный повтор создаёт новый search_id; старый результат не считается актуальным кэшем.");
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn organization_dialog(&mut self) {
        let current = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                storage
                    .setting("organization_details")
                    .map_err(|error| error.to_string())
            });
        let current = match current {
            Ok(value) => value.unwrap_or_default(),
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        match crate::forms::edit(
            self.window,
            "Реквизиты организации для клиентского PDF/текста",
            vec![crate::forms::Field::multiline(
                "Необязательные реквизиты; без доступов/секретов",
                current,
            )],
        ) {
            Ok(Some(values)) => {
                let result = self
                    .storage
                    .lock()
                    .map_err(|_| "Хранилище недоступно".to_string())
                    .and_then(|storage| {
                        storage
                            .save_setting("organization_details", values[0].clone())
                            .map_err(|error| error.to_string())
                    });
                match result {
                    Ok(()) => {
                        self.set_status("Реквизиты сохранены; ранее выданные PDF не изменены.")
                    }
                    Err(error) => self.set_status(&error),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn secret_dialog(&mut self) {
        let fields = vec![
            crate::forms::Field::text("Credentials profile (не секрет)", "LOCAL-TEST"),
            crate::forms::Field::choice(
                "Тип",
                "API_KEY",
                &["PASSWORD", "TOKEN", "COOKIE", "API_KEY"],
            ),
            crate::forms::Field::password(
                "Секрет; не отображается и не включается в диагностику",
                "",
            ),
        ];
        match crate::forms::edit(
            self.window,
            "DPAPI CurrentUser — только ciphertext в БД/backup",
            fields,
        ) {
            Ok(Some(mut values)) => {
                let profile = values[0].clone();
                let plaintext = std::mem::take(&mut values[2]).into_bytes();
                let result = crate::security::SecretBuffer::new(plaintext)
                    .map_err(|error| error.to_string())
                    .and_then(|secret| {
                        let storage = self
                            .storage
                            .lock()
                            .map_err(|_| "Хранилище недоступно".to_string())?;
                        crate::security::save_secret(
                            &storage,
                            std::mem::take(&mut values[0]),
                            std::mem::take(&mut values[1]),
                            secret,
                        )
                        .map_err(|error| error.to_string())?;
                        Ok(!crate::security::secret_requires_reentry(
                            &storage, &profile,
                        ))
                    });
                match result {
                    Ok(true) => self.set_status("Секрет сохранён как DPAPI CurrentUser ciphertext и проверен round-trip. Plaintext не записан в настройки, logs, PDF/текст или диагностику."),
                    Ok(false) => self.set_status("Ciphertext сохранён, но проверка расшифровки не прошла; требуется повторный ввод."),
                    Err(error) => self.set_status(&error),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_status(&error),
        }
    }

    fn anonymize_selected(&mut self) {
        let selected = if self.history_mode {
            self.selected_history_proposal()
        } else {
            self.draft
                .proposal_id
                .map(|id| (id, self.draft.proposal_number.clone()))
        };
        let Some((id, number)) = selected else {
            self.set_status("Выберите предложение в истории либо текущее сохранённое предложение.");
            return;
        };
        if !confirm(
            self.window,
            &format!(
                "Обезличить {number}? Имя/контакт будут удалены из всех внутренних версий и recovery snapshot без изменения номеров, цен, QTY, заказов и коммерческого snapshot.\nВыданные внешние PDF нельзя отозвать. Копии в backup исчезнут по мере штатной ротации. Это отдельно от удаления истории."
            ),
            "Подтверждение обезличивания",
        ) {
            return;
        }
        let result = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::security::anonymize(&storage, id).map_err(|error| error.to_string())
            });
        match result {
            Ok(()) => {
                if self.draft.proposal_id == Some(id) {
                    self.draft.client_name = None;
                    self.draft.client_contact = None;
                    self.mark_recovery_dirty();
                }
                if self.history_mode {
                    self.open_history(false);
                }
                self.set_status("Контактные поля очищены во всех внутренних версиях; событие сохранено без значения. Коммерческие поля и прежние PDF/export hashes не изменены.");
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn diagnostic(&mut self) {
        let preview = self
            .storage
            .lock()
            .map_err(|_| "Хранилище недоступно".to_string())
            .and_then(|storage| {
                crate::security::diagnostic_preview(&storage).map_err(|error| error.to_string())
            });
        match preview {
            Ok(preview) => {
                self.diagnostic_preview = Some(preview.clone());
                if let Err(error) = self.show_text_page(&(preview + "\r\nДля записи используйте «Настройки → Сохранить диагностику после предпросмотра». Автоматической отправки нет.")) { self.set_status(&error); }
            }
            Err(error) => self.set_status(&error),
        }
    }

    fn save_diagnostic(&mut self) {
        let Some(preview) = self.diagnostic_preview.clone() else {
            self.set_status("Сначала откройте предпросмотр диагностики.");
            return;
        };
        let destination = match choose_save_file(
            self.window,
            "Сохранить просмотренный диагностический пакет",
            "PartsPrice-diagnostic.txt",
            "txt",
        ) {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                self.set_status(&error);
                return;
            }
        };
        match crate::client::publish_text(&preview, &destination) {
            Ok(receipt) => self.set_status(&format!(
                "Просмотренная диагностика сохранена без отправки: {}; SHA-256 {}.",
                receipt.path.display(),
                crate::sha256::hex(&receipt.sha256)
            )),
            Err(error) => self.set_status(&error),
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.finish_worker();
        if !self.font.is_null() {
            unsafe {
                DeleteObject(self.font);
            }
        }
    }
}

fn run_job(
    job: Job,
    cancel: &Arc<(Mutex<bool>, Condvar)>,
    sender: &mpsc::Sender<WorkerMessage>,
    storage: &Arc<Mutex<crate::db::Storage>>,
) {
    match job {
        Job::Pdf {
            destination,
            version_id,
            document,
        } => match crate::pdf::publish(&document, &destination) {
            Ok(receipt) => {
                let _ = sender.send(WorkerMessage::PdfReady {
                    receipt,
                    version_id,
                });
            }
            Err(error) => {
                let _ = sender.send(WorkerMessage::Finished(error));
            }
        },
        Job::Text {
            destination,
            version_id,
            document,
        } => {
            let result = crate::client::text(&document)
                .and_then(|text| crate::client::publish_text(&text, &destination));
            match result {
                Ok(receipt) => {
                    let _ = sender.send(WorkerMessage::TextReady {
                        receipt,
                        version_id,
                    });
                }
                Err(error) => {
                    let _ = sender.send(WorkerMessage::Finished(error));
                }
            }
        }
        Job::Backup { only_if_changed } => {
            let result = storage
                .lock()
                .map_err(|_| "Хранилище недоступно".to_string())
                .and_then(|storage| {
                    if only_if_changed {
                        storage
                            .backup_if_changed()
                            .map_err(|error| error.to_string())
                    } else {
                        storage
                            .backup()
                            .map(Some)
                            .map_err(|error| error.to_string())
                    }
                });
            let _ = sender.send(WorkerMessage::BackupReady(result));
        }
        Job::Delay => {
            for step in 0..100 {
                let (lock, wake) = &**cancel;
                let Ok(cancelled) = lock.lock() else { return };
                let Ok((cancelled, _)) = wake.wait_timeout(cancelled, Duration::from_millis(40))
                else {
                    return;
                };
                if *cancelled {
                    return;
                }
                drop(cancelled);
                if step % 5 == 4 && sender.send(WorkerMessage::Progress(step + 1)).is_err() {
                    return;
                }
            }
            let _ = sender.send(WorkerMessage::Finished(
                "Фоновая проверка завершена. Сетевых запросов: 0.".to_string(),
            ));
        }
        Job::StockImport(path) => {
            let result = storage
                .lock()
                .map_err(|_| "Хранилище недоступно".to_string())
                .and_then(|storage| {
                    storage
                        .save_stock_path(path.to_string_lossy().into_owned())
                        .map_err(|error| error.to_string())?;
                    crate::stock::import(&storage, &path, None).map_err(|error| error.to_string())
                });
            let _ = sender.send(WorkerMessage::StockImported(result));
        }
        Job::StockSearch {
            batch,
            number_type,
            include_analogs,
        } => {
            let result = storage
                .lock()
                .map_err(|_| "Хранилище недоступно".to_string())
                .and_then(|storage| {
                    crate::stock::search_with_refresh_mode(
                        &storage,
                        &batch,
                        number_type,
                        include_analogs,
                    )
                    .map_err(|error| error.to_string())
                });
            let _ = sender.send(WorkerMessage::StockReady(result));
        }
        Job::SourceCheck(id) => {
            let cancellation = crate::coordinator::Cancellation::new();
            let trigger = cancellation.clone();
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let monitor_stop = Arc::clone(&stop);
            let job_cancel = Arc::clone(cancel);
            let monitor = thread::spawn(move || {
                loop {
                    if monitor_stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    if job_cancel.0.lock().map(|value| *value).unwrap_or(true) {
                        trigger.cancel();
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            });
            let result = (|| {
                let registry = {
                    let storage = storage
                        .lock()
                        .map_err(|_| "Хранилище недоступно".to_string())?;
                    crate::sources::Registry::load(&storage).map_err(|error| error.to_string())?
                };
                registry
                    .check_connection_live(storage, id, &cancellation)
                    .map_err(|error| error.to_string())
            })();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = monitor.join();
            let _ = sender.send(WorkerMessage::SourceChecked(result));
        }
        Job::Sort {
            column,
            ascending,
            mut indices,
        } => {
            let started = Instant::now();
            indices.sort_unstable_by(|left, right| {
                let ordering = match column {
                    1 => demo_text(*left).cmp(&demo_text(*right)),
                    _ => left.cmp(right),
                };
                if ascending {
                    ordering
                } else {
                    ordering.reverse()
                }
            });
            let _ = sender.send(WorkerMessage::Sorted {
                indices,
                elapsed_us: started.elapsed().as_micros(),
            });
        }
    }
}

fn demo_text(id: u32) -> String {
    format!("Техническая строка {id:05}")
}

pub(crate) fn create_font(dpi: u32) -> Result<Handle, String> {
    let face = wide("Segoe UI");
    let font = unsafe {
        CreateFontW(
            -((10 * dpi as i32 + 36) / 72),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            face.as_ptr(),
        )
    };
    if font.is_null() {
        Err(os_error("CreateFontW"))
    } else {
        Ok(font)
    }
}

fn instance() -> Handle {
    unsafe { GetModuleHandleW(null()) }
}

fn copy_text(text: &str) -> Result<(), String> {
    let text = wide(text);
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return Err(os_error("OpenClipboard"));
        }
        let result = (|| {
            if EmptyClipboard() == 0 {
                return Err(os_error("EmptyClipboard"));
            }
            let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
            if memory.is_null() {
                return Err(os_error("GlobalAlloc"));
            }
            let pointer = GlobalLock(memory);
            if pointer.is_null() {
                GlobalFree(memory);
                return Err(os_error("GlobalLock"));
            }
            std::ptr::copy_nonoverlapping(text.as_ptr(), pointer.cast::<u16>(), text.len());
            GlobalUnlock(memory);
            if SetClipboardData(CF_UNICODETEXT, memory).is_null() {
                GlobalFree(memory);
                return Err(os_error("SetClipboardData"));
            }
            Ok(())
        })();
        CloseClipboard();
        result
    }
}

#[link(name = "cabinet")]
unsafe extern "system" {
    fn CreateDecompressor(
        algorithm: u32,
        routines: *mut std::ffi::c_void,
        decompressor: *mut Handle,
    ) -> i32;
    fn Decompress(
        decompressor: Handle,
        source: *const std::ffi::c_void,
        source_size: usize,
        destination: *mut std::ffi::c_void,
        destination_capacity: usize,
        destination_size: *mut usize,
    ) -> i32;
    fn CloseDecompressor(decompressor: Handle) -> i32;
}

fn load_notices() -> Result<String, String> {
    let bytes = unsafe {
        let module = instance();
        if module.is_null() {
            return Err(os_error("GetModuleHandleW"));
        }
        let resource = FindResourceW(
            module,
            NOTICES_RESOURCE_ID as *const u16,
            RT_RCDATA as *const u16,
        );
        if resource.is_null() {
            return Err(os_error("FindResourceW(NOTICES)"));
        }
        let size = SizeofResource(module, resource) as usize;
        let loaded = LoadResource(module, resource);
        if loaded.is_null() || size <= 8 {
            return Err(os_error("LoadResource(NOTICES)"));
        }
        let data = LockResource(loaded);
        if data.is_null() {
            return Err(os_error("LockResource(NOTICES)"));
        }
        std::slice::from_raw_parts(data.cast::<u8>(), size)
    };
    let original_size = u64::from_le_bytes(bytes[..8].try_into().map_err(|_| "NOTICES_HEADER")?);
    let original_size = usize::try_from(original_size).map_err(|_| "NOTICES_SIZE")?;
    if original_size == 0 || original_size > 16 * 1024 * 1024 {
        return Err("NOTICES_SIZE: неверный размер распакованного ресурса".to_string());
    }
    let mut decompressor = null_mut();
    if unsafe { CreateDecompressor(4, null_mut(), &mut decompressor) } == 0 {
        return Err(os_error("CreateDecompressor(NOTICES)"));
    }
    let mut output = vec![0u8; original_size];
    let mut written = 0usize;
    let result = unsafe {
        Decompress(
            decompressor,
            bytes[8..].as_ptr().cast(),
            bytes.len() - 8,
            output.as_mut_ptr().cast(),
            output.len(),
            &mut written,
        )
    };
    unsafe { CloseDecompressor(decompressor) };
    if result == 0 || written != original_size {
        return Err(os_error("Decompress(NOTICES)"));
    }
    String::from_utf8(output).map_err(|error| format!("NOTICES is not UTF-8: {error}"))
}

pub fn notices_diagnostic() -> Result<String, String> {
    let notices = load_notices()?;
    let mut hash = crate::sha256::Sha256::new();
    hash.update(notices.as_bytes());
    Ok(format!(
        "{{\"status\":\"PASS\",\"size_bytes\":{},\"sha256\":\"{}\"}}",
        notices.len(),
        crate::sha256::hex(&hash.finish()),
    ))
}

fn set_editor_text(control: Handle, text: &str) -> Result<(), String> {
    let text = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n");
    let limit = text.encode_utf16().count().saturating_add(1).max(52_000);
    let text = wide(&text);
    unsafe {
        SendMessageW(control, EM_SETLIMITTEXT, limit, 0);
        if SetWindowTextW(control, text.as_ptr()) == 0 {
            Err(os_error("SetWindowTextW"))
        } else {
            Ok(())
        }
    }
}

fn control_text(control: Handle) -> Result<String, String> {
    unsafe {
        let lines = SendMessageW(control, 0x00ba, 0, 0);
        if !(1..=52_000).contains(&lines) {
            return Err("INPUT_READ: не удалось определить строки редактора".to_string());
        }
        let mut output = String::new();
        for line in 0..lines {
            let index = SendMessageW(control, 0x00bb, line as usize, 0);
            if index < 0 {
                return Err("INPUT_READ: не удалось определить начало строки".to_string());
            }
            let length = SendMessageW(control, 0x00c1, index as usize, 0);
            if !(0..=52_000).contains(&length) {
                return Err("INPUT_LIMIT: недопустимая длина строки".to_string());
            }
            let mut buffer = vec![0u16; length as usize + 2];
            buffer[0] = (length as usize + 1) as u16;
            let written =
                SendMessageW(control, 0x00c4, line as usize, buffer.as_mut_ptr() as isize);
            if written < 0 || written > length || output.len() + written as usize > 104_000 {
                return Err("INPUT_READ: не удалось прочитать строку редактора".to_string());
            }
            let text = String::from_utf16(&buffer[..written as usize])
                .map_err(|_| "INPUT_UNICODE: непарный UTF-16 surrogate".to_string())?;
            output.push_str(&text);
            if line + 1 < lines {
                output.push('\n');
            }
        }
        Ok(output)
    }
}

fn optional_text(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn confirm(window: Handle, text: &str, title: &str) -> bool {
    let text = wide(text);
    let title = wide(title);
    unsafe {
        MessageBoxW(
            window,
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMenu(window: Handle) -> Handle;
    fn CheckMenuItem(menu: Handle, id: u32, flags: u32) -> u32;
}

fn set_menu_check(window: Handle, id: usize, checked: bool) {
    unsafe {
        let menu = GetMenu(window);
        if !menu.is_null() {
            CheckMenuItem(
                menu,
                id as u32,
                MF_BYCOMMAND | if checked { MF_CHECKED } else { MF_UNCHECKED },
            );
        }
    }
}

#[repr(C)]
struct OpenFileName {
    size: u32,
    owner: Handle,
    instance: Handle,
    filter: *const u16,
    custom_filter: *mut u16,
    custom_filter_max: u32,
    filter_index: u32,
    file: *mut u16,
    file_max: u32,
    file_title: *mut u16,
    file_title_max: u32,
    initial_directory: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    extension_offset: u16,
    default_extension: *const u16,
    custom_data: isize,
    hook: Handle,
    template: *const u16,
    reserved: *mut std::ffi::c_void,
    reserved_size: u32,
    flags_ex: u32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(parameters: *mut OpenFileName) -> i32;
    fn GetSaveFileNameW(parameters: *mut OpenFileName) -> i32;
}

fn choose_stock_file(window: Handle) -> Result<Option<std::path::PathBuf>, String> {
    let filter = wide("SQLite sklad.db\0sklad.db\0SQLite database\0*.db\0");
    let title = wide("Выберите локальный sklad.db (только чтение)");
    let mut file = [0u16; 32_768];
    let mut parameters: OpenFileName = unsafe { zeroed() };
    parameters.size = size_of::<OpenFileName>() as u32;
    parameters.owner = window;
    parameters.filter = filter.as_ptr();
    parameters.file = file.as_mut_ptr();
    parameters.file_max = file.len() as u32;
    parameters.title = title.as_ptr();
    parameters.flags = 0x0008_1804;
    if unsafe { GetOpenFileNameW(&mut parameters) } == 0 {
        return Ok(None);
    }
    let length = file
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file.len());
    let path = String::from_utf16(&file[..length])
        .map_err(|_| "STOCK_PATH: неверный UTF-16 путь".to_string())?;
    Ok(Some(std::path::PathBuf::from(path)))
}

fn choose_save_file(
    window: Handle,
    title: &str,
    name: &str,
    extension: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    let filter = wide(&format!("PartsPrice {extension}\0*.{extension}\0"));
    let title = wide(title);
    let extension_wide = wide(extension);
    let mut file = [0u16; 32_768];
    let initial = wide(name);
    file[..initial.len()].copy_from_slice(&initial);
    let mut parameters: OpenFileName = unsafe { zeroed() };
    parameters.size = size_of::<OpenFileName>() as u32;
    parameters.owner = window;
    parameters.filter = filter.as_ptr();
    parameters.file = file.as_mut_ptr();
    parameters.file_max = file.len() as u32;
    parameters.title = title.as_ptr();
    parameters.default_extension = extension_wide.as_ptr();
    parameters.flags = 0x0008_080c;
    if unsafe { GetSaveFileNameW(&mut parameters) } == 0 {
        return Ok(None);
    }
    let length = file
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file.len());
    let path = String::from_utf16(&file[..length])
        .map_err(|_| "EXPORT_PATH: неверный UTF-16 путь".to_string())?;
    Ok(Some(std::path::PathBuf::from(path)))
}

fn choose_database_file(window: Handle, title: &str) -> Result<Option<std::path::PathBuf>, String> {
    let filter = wide("PartsPrice backup\0*.db\0");
    let title = wide(title);
    let mut file = [0u16; 32_768];
    let mut parameters: OpenFileName = unsafe { zeroed() };
    parameters.size = size_of::<OpenFileName>() as u32;
    parameters.owner = window;
    parameters.filter = filter.as_ptr();
    parameters.file = file.as_mut_ptr();
    parameters.file_max = file.len() as u32;
    parameters.title = title.as_ptr();
    parameters.flags = 0x0008_1804;
    if unsafe { GetOpenFileNameW(&mut parameters) } == 0 {
        return Ok(None);
    }
    let length = file
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file.len());
    let path = String::from_utf16(&file[..length])
        .map_err(|_| "BACKUP_PATH: неверный UTF-16 путь".to_string())?;
    Ok(Some(std::path::PathBuf::from(path)))
}

fn show_error(window: Handle, message: &str) {
    let message = wide(&crate::errors::present(message));
    let title = wide("PartsPrice — ошибка");
    unsafe {
        MessageBoxW(
            window,
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn show_about(window: Handle) {
    let text = wide(concat!(
        "PartsPrice 0.1.0\n",
        "Локальный MVP: R1-T01…R1-T14\nСетевой контур: R2-T01…R2-T04; поставщики UNVERIFIED\n",
        "Target: x86_64-pc-windows-msvc\nCRT: static\n",
        env!("PARTSPRICE_RUSTC"),
        "\n\nОбычное окно не запускает сеть. Лицензии встроены в exe."
    ));
    let title = wide("О PartsPrice");
    unsafe {
        MessageBoxW(
            window,
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

unsafe fn app(window: Handle) -> Option<&'static mut App> {
    unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *mut App).as_mut() }
}

fn fill_item(window: Handle, l_param: isize) {
    let Some(app) = (unsafe { app(window) }) else {
        return;
    };
    let info = unsafe { &mut *(l_param as *mut ListDisplayInfo) };
    if info.item.mask & LVIF_TEXT == 0 || info.item.text.is_null() || info.item.text_max <= 0 {
        return;
    }
    let Some(id) = app.indices.get(info.item.item as usize).copied() else {
        return;
    };
    let text = if app.history_mode {
        let Some(row) = app.history_rows.get(id as usize) else {
            return;
        };
        match info.item.sub_item {
            0 => row.number.clone(),
            1 => row.created_utc.to_string(),
            2 => row.state.clone(),
            3 => row
                .client_name
                .clone()
                .unwrap_or_else(|| "Не указан".to_string()),
            4 => row
                .version_number
                .map(|value| format!("v{value}"))
                .unwrap_or_else(|| "Нет выданной".to_string()),
            5 => row
                .total_kop
                .map(|value| crate::pricing::format_money(value).unwrap_or_default())
                .unwrap_or_else(|| "—".to_string()),
            6 => match (row.selected_groups, row.group_count) {
                (Some(selected), Some(count)) => format!("{selected} из {count}"),
                _ => "—".to_string(),
            },
            7 => row.updated_utc.to_string(),
            _ => String::new(),
        }
    } else if app.stock_view {
        if id & GROUP_ROW != 0 {
            let Some(group) = app.draft.groups.get((id & !GROUP_ROW) as usize) else {
                return;
            };
            let primary = app
                .draft
                .offers
                .iter()
                .find(|offer| offer.group_id == group.id && offer.primary);
            let count = app
                .draft
                .offers
                .iter()
                .filter(|offer| offer.group_id == group.id)
                .count();
            let text = if info.item.sub_item == 0 {
                format!(
                    "{} {}; normalized {}; {} шт.; вариантов {}; основной: {}; состояние: {}",
                    if app.collapsed_groups.contains(&group.id) {
                        "[+]"
                    } else {
                        "[-]"
                    },
                    group.raw,
                    group.normalized,
                    group.requested_qty,
                    count,
                    primary
                        .map(|offer| offer.offered_raw.as_str())
                        .unwrap_or("Не выбран"),
                    group.stock_issue_state.as_str()
                )
            } else if info.item.sub_item == 13 {
                "Заголовок исходной группы; Space — свернуть/развернуть; повторный raw остаётся отдельной группой".to_string()
            } else {
                String::new()
            };
            let encoded: Vec<u16> = text
                .encode_utf16()
                .take(info.item.text_max as usize - 1)
                .collect();
            unsafe {
                std::ptr::copy_nonoverlapping(encoded.as_ptr(), info.item.text, encoded.len());
                *info.item.text.add(encoded.len()) = 0;
            }
            return;
        }
        let Some(offer) = app.draft.offers.get(id as usize) else {
            return;
        };
        let group = app.group_for(offer);
        match info.item.sub_item {
            0 => group
                .map(|group| format!("{}; {} шт.", group.source_line, group.requested_qty))
                .unwrap_or_default(),
            1 => format!("{} / {}", offer.source_label(), offer.supplier),
            2 => offer.match_type.as_str().to_string(),
            3 => offer
                .brand
                .clone()
                .unwrap_or_else(|| "Не указан".to_string()),
            4 => offer.offered_raw.clone(),
            5 => offer.name.clone(),
            6 => {
                let mut label = offer.availability.label();
                if let Some(shortage) = group.and_then(|group| offer.shortage(group.requested_qty))
                {
                    label.push_str(&format!("; недостаток {shortage}"));
                } else if offer.availability.exact.is_none()
                    && offer.availability.status != crate::offers::AvailabilityStatus::OutOfStock
                {
                    label.push_str("; точное N неизвестно");
                }
                label
            }
            7 => match (&offer.warehouse, &offer.warehouse_id) {
                (Some(warehouse), Some(id)) => format!("{warehouse} / {id}"),
                (Some(warehouse), None) => warehouse.clone(),
                _ => "Не указан".to_string(),
            },
            8 => match &offer.delivery.raw {
                Some(raw) if !raw.is_empty() => format!("{} / {raw}", offer.delivery.label()),
                _ => offer.delivery.label(),
            },
            9 => offer.purchase_label(),
            10 => format!("{} / {}", offer.sale_label(), offer.price_origin.as_str()),
            11 => format!(
                "{} / {} {}",
                offer.minimum_order_qty,
                offer.order_step_qty,
                offer.basis.order_unit()
            ),
            12 => offer.observed_utc.to_string(),
            13 => offer.diagnostic_label(),
            14 => format!(
                "primary={}; в предложении={}; заказ={} {}; факт={} шт.; {}; склад={}",
                offer.primary,
                offer.in_proposal,
                offer.order_qty,
                offer.basis.order_unit(),
                offer.actual_items,
                crate::pricing::margin_label(offer),
                group
                    .map(|group| group.stock_issue_state.as_str())
                    .unwrap_or("NONE"),
            ),
            _ => return,
        }
    } else {
        match info.item.sub_item {
            0 => id.to_string(),
            1 => demo_text(id),
            2 => id.to_string(),
            3 => "Виртуальный список; технические данные".to_string(),
            _ => "Технические данные".to_string(),
        }
    };
    let encoded: Vec<u16> = text
        .encode_utf16()
        .take(info.item.text_max as usize - 1)
        .collect();
    unsafe {
        std::ptr::copy_nonoverlapping(encoded.as_ptr(), info.item.text, encoded.len());
        *info.item.text.add(encoded.len()) = 0;
    }
}

fn window_proc_inner(window: Handle, message: u32, w_param: usize, l_param: isize) -> isize {
    if message == WM_CREATE {
        let parameters = unsafe { &*(l_param as *const CreateStruct) };
        let app = unsafe { &mut *(parameters.create_params.cast::<App>()) };
        app.window = window;
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, app as *mut App as isize);
        }
        return match app.initialize() {
            Ok(()) => 0,
            Err(error) => {
                show_error(window, &error);
                -1
            }
        };
    }
    match message {
        WM_SIZE => {
            if let Some(app) = unsafe { app(window) } {
                app.layout();
            }
            0
        }
        WM_GETMINMAXINFO => {
            let dpi = unsafe { app(window) }.map_or(96, |app| app.dpi);
            let info = unsafe { &mut *(l_param as *mut MinMaxInfo) };
            info.min_track_size.x = 900 * dpi as i32 / 96;
            info.min_track_size.y = 480 * dpi as i32 / 96;
            0
        }
        WM_SETFOCUS => {
            if let Some(app) = unsafe { app(window) }
                && !app.controls.input.is_null()
                && app.controls.notices.is_null()
            {
                unsafe {
                    SetFocus(app.controls.input);
                }
            }
            0
        }
        WM_COMMAND => match w_param & 0xffff {
            1201 if (w_param >> 16) & 0xffff == EN_CHANGE => {
                if let Some(app) = unsafe { app(window) } {
                    app.editor_cache = control_text(app.controls.input).unwrap_or_default();
                    app.mark_recovery_dirty();
                }
                0
            }
            1201 if (w_param >> 16) & 0xffff == EN_KILLFOCUS => {
                if let Some(app) = unsafe { app(window) }
                    && app.recovery_dirty
                {
                    app.recovery_due = Some(Instant::now());
                    app.start_autosave();
                }
                0
            }
            ID_LICENSES => {
                if let Some(app) = unsafe { app(window) }
                    && let Err(error) = app.show_notices()
                {
                    show_error(window, &error);
                }
                0
            }
            ID_ABOUT => {
                show_about(window);
                0
            }
            ID_HOME => {
                if let Some(app) = unsafe { app(window) } {
                    app.close_notices();
                }
                0
            }
            ID_START => {
                if let Some(app) = unsafe { app(window) } {
                    app.start_search();
                }
                0
            }
            ID_DELAY => {
                if let Some(app) = unsafe { app(window) } {
                    app.start_delay();
                }
                0
            }
            ID_STOCK => {
                if let Some(app) = unsafe { app(window) } {
                    app.choose_stock();
                }
                0
            }
            ID_PRICE => {
                if let Some(app) = unsafe { app(window) } {
                    app.apply_manual_price();
                }
                0
            }
            ID_CANCEL => {
                if let Some(app) = unsafe { app(window) } {
                    app.cancel();
                }
                0
            }
            ID_DEMO => {
                if let Some(app) = unsafe { app(window) } {
                    app.show_demo();
                }
                0
            }
            ID_PDF => {
                if let Some(app) = unsafe { app(window) } {
                    app.start_pdf();
                }
                0
            }
            ID_COPY => {
                if let Some(app) = unsafe { app(window) } {
                    app.copy_selection();
                }
                0
            }
            command @ (ID_MANUAL | ID_ANALOG | ID_LINKS | ID_PRIMARY | ID_ALTERNATIVE | ID_SAVE
            | ID_ISSUE | ID_METADATA | ID_NEW_VERSION | ID_VERSIONS | ID_OPTION
            | ID_STOCK_ISSUED | ID_CLOSE_PROPOSAL | ID_CANCEL_PROPOSAL | ID_RULES
            | ID_RECALC_MANUAL | ID_FILTER_EXACT | ID_FILTER_ANALOG
            | ID_FILTER_STOCK | ID_FILTER_SOURCE | ID_FILTER_PRICE
            | ID_FILTER_DELIVERY | ID_FILTER_CLEAR | ID_COPY_NUMBER | ID_CLIENT_COPY
            | ID_TEXT | ID_HISTORY | ID_HISTORY_NEXT | ID_HISTORY_FILTERS
            | ID_HISTORY_OPEN | ID_HISTORY_DELETE | ID_BACKUP | ID_BACKUPS
            | ID_RESTORE | ID_ORGANIZATION | ID_SECRET | ID_ANONYMIZE
            | ID_DIAGNOSTIC | ID_SAVE_DIAGNOSTIC | ID_RESET_UI | ID_RECENT
            | ID_GROUP_TOGGLE | ID_ORDERS | ID_INPUT_MODE | ID_SOURCES
            | ID_SOURCE_CHECK | ID_SOURCE_ENABLE | ID_SOURCE_DISABLE
            | ID_SOURCE_CAPABILITY | ID_SOURCE_FALLBACK | ID_SOURCE_RETRY) => {
                if let Some(app) = unsafe { app(window) } {
                    match command {
                        ID_MANUAL => app.manual_dialog(),
                        ID_ANALOG => app.analog_dialog(),
                        ID_LINKS => app.show_analog_links(),
                        ID_PRIMARY => app.make_primary(),
                        ID_ALTERNATIVE => app.add_alternative(),
                        ID_SAVE => app.save_draft(),
                        ID_ISSUE => app.issue_proposal(),
                        ID_METADATA => app.metadata_dialog(),
                        ID_NEW_VERSION => app.new_version(),
                        ID_VERSIONS => app.show_versions(),
                        ID_OPTION => {
                            app.proposal_transition(crate::proposals::ProposalState::OptionSelected)
                        }
                        ID_STOCK_ISSUED => app.stock_issue(),
                        ID_CLOSE_PROPOSAL => {
                            app.proposal_transition(crate::proposals::ProposalState::Closed)
                        }
                        ID_CANCEL_PROPOSAL => {
                            app.proposal_transition(crate::proposals::ProposalState::Cancelled)
                        }
                        ID_RULES => app.rules_dialog(),
                        ID_RECALC_MANUAL => app.recalculate_manual(),
                        ID_FILTER_EXACT | ID_FILTER_ANALOG | ID_FILTER_STOCK => {
                            app.toggle_filter(command)
                        }
                        ID_FILTER_SOURCE => app.filter_source(),
                        ID_FILTER_PRICE => app.filter_price(),
                        ID_FILTER_DELIVERY => app.filter_delivery(),
                        ID_FILTER_CLEAR => app.clear_filters(),
                        ID_COPY_NUMBER => app.copy_number(),
                        ID_CLIENT_COPY => app.copy_client_text(),
                        ID_TEXT => app.start_text_export(),
                        ID_HISTORY => app.open_history(false),
                        ID_HISTORY_NEXT => app.open_history(true),
                        ID_HISTORY_FILTERS => app.history_filters(),
                        ID_HISTORY_OPEN => app.open_history_version(),
                        ID_HISTORY_DELETE => app.delete_history(),
                        ID_BACKUP => app.start_backup(false),
                        ID_BACKUPS => app.show_backups(),
                        ID_RESTORE => app.restore_backup(),
                        ID_ORGANIZATION => app.organization_dialog(),
                        ID_SECRET => app.secret_dialog(),
                        ID_ANONYMIZE => app.anonymize_selected(),
                        ID_DIAGNOSTIC => app.diagnostic(),
                        ID_SAVE_DIAGNOSTIC => app.save_diagnostic(),
                        ID_RESET_UI => app.reset_ui(),
                        ID_RECENT => app.recent_dialog(),
                        ID_GROUP_TOGGLE => app.toggle_group(),
                        ID_INPUT_MODE => {
                            app.multiline_input = !app.multiline_input;
                            set_menu_check(window, ID_INPUT_MODE, app.multiline_input);
                            app.set_status(if app.multiline_input { "Пакетный ввод: Enter добавляет строку, Ctrl+Enter запускает поиск." } else { "Однострочный/HID ввод: завершающий Enter запускает поиск." });
                        }
                        ID_SOURCES => app.sources_dialog(),
                        ID_SOURCE_CHECK => app.check_source(),
                        ID_SOURCE_ENABLE => app.set_source_enabled(true),
                        ID_SOURCE_DISABLE => app.set_source_enabled(false),
                        ID_SOURCE_CAPABILITY => app.capability_dialog(),
                        ID_SOURCE_FALLBACK => app.manual_fallback(),
                        ID_SOURCE_RETRY => app.retry_source(),
                        ID_ORDERS => app.set_status("Заказы относятся к релизу 3. Локальный MVP не создаёт supplier order и не отправляет сеть."),
                        _ => unreachable!(),
                    }
                }
                0
            }
            _ => unsafe { DefWindowProcW(window, message, w_param, l_param) },
        },
        WM_NOTIFY => {
            let header = unsafe { &*(l_param as *const NotifyHeader) };
            match header.code {
                LVN_GETDISPINFOW => fill_item(window, l_param),
                LVN_COLUMNCLICK => {
                    let notification = unsafe { &*(l_param as *const ListNotification) };
                    if let Some(app) = unsafe { app(window) } {
                        app.sort(notification.sub_item);
                    }
                }
                LVN_ITEMCHANGED => {
                    let notification = unsafe { &*(l_param as *const ListNotification) };
                    if notification.new_state & LVIS_SELECTED != 0
                        && notification.old_state & LVIS_SELECTED == 0
                        && notification.item >= 0
                        && let Some(app) = unsafe { app(window) }
                        && let Some(id) = app.indices.get(notification.item as usize).copied()
                    {
                        app.selected_id = Some(id);
                    }
                }
                HDN_ENDTRACKW => {
                    if let Some(app) = unsafe { app(window) }
                        && !app.history_mode
                    {
                        for index in 0..15 {
                            let width = unsafe {
                                SendMessageW(app.controls.list, LVM_FIRST + 29, index, 0)
                            } as i32;
                            app.column_widths[index] =
                                (width * 96 / app.dpi.max(1) as i32).clamp(40, 500);
                        }
                        app.save_ui_settings();
                    }
                }
                _ => {}
            }
            0
        }
        WM_DPICHANGED => {
            if let Some(app) = unsafe { app(window) } {
                app.change_dpi(w_param as u32 & 0xffff, l_param as *const Rect);
            }
            0
        }
        WM_APP_WORKER => {
            if let Some(app) = unsafe { app(window) } {
                app.poll_worker(w_param);
            }
            0
        }
        WM_TIMER => {
            if let Some(app) = unsafe { app(window) } {
                app.poll_online();
                app.recovery_timer();
            }
            0
        }
        WM_APP_ACTIVATE => {
            if let Some(app) = unsafe { app(window) } {
                app.set_status("Повторный запуск отклонён: активировано существующее окно, второй writer не создан.");
            }
            unsafe {
                ShowWindow(window, SW_RESTORE);
                SetForegroundWindow(window);
            }
            0
        }
        WM_CLOSE => {
            if let Some(app) = unsafe { app(window) } {
                if let Err(error) = app.flush_autosave() {
                    show_error(
                        window,
                        &format!("Черновик не сохранён; окно оставлено открытым. {error}"),
                    );
                    return 0;
                }
                app.stop_online();
                app.finish_worker();
                app.receiver = None;
            }
            unsafe {
                KillTimer(window, 1);
                DestroyWindow(window);
            }
            0
        }
        WM_DESTROY => {
            if let Some(app) = unsafe { app(window) } {
                app.stop_online();
                app.finish_worker();
            }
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

unsafe extern "system" fn window_proc(
    window: Handle,
    message: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match catch_unwind(AssertUnwindSafe(|| {
        window_proc_inner(window, message, w_param, l_param)
    })) {
        Ok(result) => result,
        Err(_) => unsafe { DefWindowProcW(window, message, w_param, l_param) },
    }
}

fn menu_item(menu: Handle, id: usize, text: &str) -> bool {
    let text = wide(text);
    unsafe { AppendMenuW(menu, MF_STRING, id, text.as_ptr()) != 0 }
}

fn create_menu() -> Result<Handle, String> {
    unsafe {
        let menu = CreateMenu();
        let search = CreatePopupMenu();
        let proposal = CreatePopupMenu();
        let history = CreatePopupMenu();
        let orders = CreatePopupMenu();
        let settings = CreatePopupMenu();
        let filters = CreatePopupMenu();
        let about = CreatePopupMenu();
        if [
            menu, search, proposal, history, orders, settings, filters, about,
        ]
        .iter()
        .any(|menu| menu.is_null())
        {
            return Err(os_error("CreateMenu/CreatePopupMenu"));
        }
        let mut valid = true;
        for (popup, title) in [
            (search, "&Поиск"),
            (proposal, "Предложение &клиенту"),
            (history, "&История"),
            (orders, "&Заказы"),
            (settings, "&Настройки"),
            (filters, "&Фильтры"),
            (about, "&О программе"),
        ] {
            let title = wide(title);
            valid &= AppendMenuW(menu, MF_POPUP, popup as usize, title.as_ptr()) != 0;
        }
        for (id, text) in [
            (ID_START, "Локальный поиск (Enter / Ctrl+Enter)"),
            (ID_CANCEL, "Отмена фоновой операции (Esc)"),
            (ID_STOCK, "Выбрать / обновить sklad.db…"),
            (ID_RECENT, "Последние 20 запросов / явный повтор…"),
            (
                ID_INPUT_MODE,
                "Многострочный ввод: Enter — строка, Ctrl+Enter — поиск",
            ),
        ] {
            valid &= menu_item(search, id, text);
        }
        for (id, text) in [
            (
                ID_GROUP_TOGGLE,
                "Свернуть / развернуть выбранную группу (Space)",
            ),
            (ID_MANUAL, "Ручное предложение (Ctrl+M)"),
            (ID_ALTERNATIVE, "Добавить альтернативу"),
            (ID_PRIMARY, "Сделать основным"),
            (ID_COPY_NUMBER, "Копировать raw номер"),
            (ID_METADATA, "Контакт / комментарий / срок"),
            (ID_SAVE, "Сохранить черновик (Ctrl+S)"),
            (ID_ISSUE, "Выдать предложение"),
            (ID_NEW_VERSION, "Новая версия из выданной"),
            (ID_VERSIONS, "Версии и срок действия"),
            (ID_PDF, "Сохранить клиентский PDF (Ctrl+P)"),
            (ID_TEXT, "Сохранить безопасный текст…"),
            (ID_CLIENT_COPY, "Копировать безопасный текст (Ctrl+Shift+C)"),
            (ID_OPTION, "Клиентский вариант выбран"),
            (ID_STOCK_ISSUED, "Выдача со склада отмечена оператором"),
            (ID_CLOSE_PROPOSAL, "Закрыть работу"),
            (ID_CANCEL_PROPOSAL, "Отменить предложение"),
        ] {
            valid &= menu_item(proposal, id, text);
        }
        for (id, text) in [
            (ID_HISTORY, "Первая страница / обновить"),
            (ID_HISTORY_NEXT, "Следующая страница"),
            (ID_HISTORY_FILTERS, "Пять фильтров и размер страницы…"),
            (ID_HISTORY_OPEN, "Открыть позиции выбранной выданной версии"),
            (ID_HISTORY_DELETE, "Удалить выбранную историю…"),
        ] {
            valid &= menu_item(history, id, text);
        }
        valid &= menu_item(
            orders,
            ID_ORDERS,
            "Локальный MVP: заказы относятся к релизу 3",
        );
        for (id, text) in [
            (ID_SOURCES, "Источники поставщиков / доступы / timeout…"),
            (
                ID_SOURCE_CHECK,
                "Проверить соединение источника (явный read-only)…",
            ),
            (
                ID_SOURCE_ENABLE,
                "Включить источник после VERIFIED passport…",
            ),
            (ID_SOURCE_DISABLE, "Отключить источник"),
            (
                ID_SOURCE_CAPABILITY,
                "Отдельная capability: unknown = false…",
            ),
            (
                ID_SOURCE_RETRY,
                "Повторить только failed/timeout источник (Ctrl+R)",
            ),
            (
                ID_SOURCE_FALLBACK,
                "Открыть официальный HTTPS сайт вручную…",
            ),
            (ID_ANALOG, "Создать прямую связь A→B"),
            (ID_LINKS, "Связи / provenance / конфликты"),
            (ID_RULES, "Диапазоны наценки"),
            (ID_RECALC_MANUAL, "Пересчитать ручные цены поставщиков…"),
            (ID_ORGANIZATION, "Реквизиты организации для PDF/текста…"),
            (ID_SECRET, "Сохранить секрет через DPAPI CurrentUser…"),
            (ID_ANONYMIZE, "Обезличить выбранное предложение…"),
            (ID_BACKUP, "Создать проверенный backup"),
            (ID_BACKUPS, "Список копий и границы восстановления"),
            (ID_RESTORE, "Восстановить проверенную копию…"),
            (ID_DIAGNOSTIC, "Предпросмотр диагностики"),
            (
                ID_SAVE_DIAGNOSTIC,
                "Сохранить диагностику после предпросмотра…",
            ),
            (ID_RESET_UI, "Сбросить только настройки UI…"),
            (ID_DEMO, "Технические 5000 строк"),
            (ID_DELAY, "Техническая фоновая проверка"),
        ] {
            valid &= menu_item(settings, id, text);
        }
        for (id, text) in [
            (ID_FILTER_EXACT, "Только точные/совпадения номера"),
            (ID_FILTER_ANALOG, "Только прямые аналоги"),
            (ID_FILTER_STOCK, "Только в наличии"),
            (ID_FILTER_SOURCE, "Источник / поставщик…"),
            (ID_FILTER_PRICE, "Максимальная цена…"),
            (ID_FILTER_DELIVERY, "Максимальный срок…"),
            (ID_FILTER_CLEAR, "Сбросить все фильтры"),
        ] {
            valid &= menu_item(filters, id, text);
        }
        for (id, text) in [(ID_ABOUT, "О PartsPrice"), (ID_LICENSES, "Лицензии")] {
            valid &= menu_item(about, id, text);
        }
        if valid {
            Ok(menu)
        } else {
            DestroyMenu(menu);
            Err(os_error("AppendMenuW"))
        }
    }
}

pub fn run(storage: crate::db::Storage, fixture: Option<bool>) -> Result<(), String> {
    run_with_override(storage, fixture, None)
}

pub fn run_with_sources(
    storage: crate::db::Storage,
    sources: Vec<crate::coordinator::SearchSource>,
) -> Result<(), String> {
    run_with_override(storage, None, Some(sources))
}

fn run_with_override(
    storage: crate::db::Storage,
    fixture: Option<bool>,
    online_override: Option<Vec<crate::coordinator::SearchSource>>,
) -> Result<(), String> {
    let _com = crate::accessibility::ComApartment::initialize()?;
    unsafe {
        if SetProcessDpiAwarenessContext(-4) == 0 {
            return Err(os_error(
                "SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)",
            ));
        }
        let controls = CommonControls {
            size: size_of::<CommonControls>() as u32,
            classes: ICC_LISTVIEW_CLASSES | ICC_PROGRESS_CLASS,
        };
        if InitCommonControlsEx(&controls) == 0 {
            return Err(os_error("InitCommonControlsEx"));
        }
    }
    let instance = instance();
    if instance.is_null() {
        return Err(os_error("GetModuleHandleW"));
    }
    let class_name = wide(WINDOW_CLASS);
    let title = wide("PartsPrice — локальные предложения");
    let window_class = WindowClass {
        style: 0,
        wnd_proc: Some(window_proc),
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: null_mut(),
        cursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW as *const u16) },
        background: (COLOR_WINDOW + 1) as Handle,
        menu_name: null(),
        class_name: class_name.as_ptr(),
    };
    if unsafe { RegisterClassW(&window_class) } == 0 {
        return Err(os_error("RegisterClassW"));
    }
    let menu = create_menu()?;
    let mut app = Box::new(App::new(storage, fixture));
    app.online_override = online_override;
    let window = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1100,
            720,
            null_mut(),
            menu,
            instance,
            (&mut *app as *mut App).cast(),
        )
    };
    if window.is_null() {
        unsafe {
            DestroyMenu(menu);
        }
        return Err(os_error("CreateWindowExW(PartsPrice)"));
    }
    unsafe {
        ShowWindow(window, SW_SHOW);
        UpdateWindow(window);
    }
    app.start_backup(true);
    let accelerators = [
        Accelerator {
            virt: FVIRTKEY | FCONTROL,
            key: b'R' as u16,
            command: ID_SOURCE_RETRY as u16,
        },
        Accelerator {
            virt: FVIRTKEY | FCONTROL | FSHIFT,
            key: b'C' as u16,
            command: ID_CLIENT_COPY as u16,
        },
        Accelerator {
            virt: FVIRTKEY | FCONTROL,
            key: b'M' as u16,
            command: ID_MANUAL as u16,
        },
        Accelerator {
            virt: FVIRTKEY | FCONTROL,
            key: b'S' as u16,
            command: ID_SAVE as u16,
        },
        Accelerator {
            virt: FVIRTKEY | FCONTROL,
            key: b'P' as u16,
            command: ID_PDF as u16,
        },
    ];
    let accelerator_table =
        unsafe { CreateAcceleratorTableW(accelerators.as_ptr(), accelerators.len() as i32) };
    if accelerator_table.is_null() {
        unsafe {
            DestroyWindow(window);
        }
        return Err(os_error("CreateAcceleratorTableW"));
    }
    let mut message: Message = unsafe { zeroed() };
    loop {
        let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if result == -1 {
            unsafe {
                DestroyAcceleratorTable(accelerator_table);
            }
            return Err(os_error("GetMessageW"));
        }
        if result == 0 {
            break;
        }
        if message.message == WM_KEYDOWN {
            if message.w_param == VK_ESCAPE {
                unsafe {
                    if !app.controls.notices.is_null() && app.worker.is_none() {
                        app.close_notices();
                    } else {
                        SendMessageW(window, WM_COMMAND, ID_CANCEL, 0);
                    }
                }
                continue;
            }
            if message.w_param == 0x20 && message.hwnd == app.controls.list && app.stock_view {
                unsafe {
                    SendMessageW(window, WM_COMMAND, ID_GROUP_TOGGLE, 0);
                }
                continue;
            }
            if message.w_param == VK_RETURN
                && message.hwnd == app.controls.input
                && ((!app.multiline_input && unsafe { GetKeyState(0x11) } >= 0)
                    || (app.multiline_input && unsafe { GetKeyState(0x11) } < 0))
            {
                unsafe {
                    SendMessageW(window, WM_COMMAND, ID_START, 0);
                }
                continue;
            }
        }
        if message.message == WM_KEYDOWN
            && matches!(
                message.w_param,
                VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN
            )
        {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            continue;
        }
        if unsafe { TranslateAcceleratorW(window, accelerator_table, &message) } != 0 {
            continue;
        }
        if message.message == WM_KEYDOWN && message.w_param == 0x09 {
            app.focus_next(unsafe { GetKeyState(0x10) } < 0);
            continue;
        }
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    unsafe {
        DestroyAcceleratorTable(accelerator_table);
    }
    drop(app);
    Ok(())
}

pub fn report_error(message: &str) {
    show_error(null_mut(), message);
}
