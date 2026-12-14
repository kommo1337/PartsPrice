use std::collections::HashMap;
use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use rusqlite::{Connection, OpenFlags};

use crate::db::{Storage, StorageError, utc_millis};
use crate::numbers;
use crate::sha256::Sha256;
use crate::win32::{Handle, os_error, wide};

const MAX_FILE_SIZE: u64 = 128 * 1024 * 1024;
const MAX_ITEMS: i64 = 20_000;
const MAX_NUMBERS: i64 = 100_000;
const MAX_OPERATIONS: i64 = 100_000;
const BATCH: usize = 256;
const GENERIC_READ: u32 = 0x8000_0000;
const SHARE_ALL: u32 = 7;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE: Handle = -1isize as Handle;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        sharing: u32,
        security: *mut c_void,
        creation: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn GetFileInformationByHandle(handle: Handle, information: *mut FileInformation) -> i32;
    fn SetFilePointerEx(handle: Handle, distance: i64, new_position: *mut i64, method: u32) -> i32;
    fn ReadFile(
        handle: Handle,
        buffer: *mut u8,
        length: u32,
        read: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn ReplaceFileW(
        replaced: *const u16,
        replacement: *const u16,
        backup: *const u16,
        flags: u32,
        exclude: *mut c_void,
        reserved: *mut c_void,
    ) -> i32;
}

#[repr(C)]
struct FileInformation {
    attributes: u32,
    created_low: u32,
    created_high: u32,
    accessed_low: u32,
    accessed_high: u32,
    written_low: u32,
    written_high: u32,
    volume: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}

#[derive(Clone, PartialEq, Eq)]
struct Identity {
    volume: u32,
    index: u64,
    size: u64,
    written: u64,
    attributes: u32,
}

impl Identity {
    fn text(&self) -> String {
        format!(
            "{:08X}:{:016X}:{}:{:016X}:{:08X}",
            self.volume, self.index, self.size, self.written, self.attributes
        )
    }

    fn last_write_utc(&self) -> Result<i64, StorageError> {
        let milliseconds = i128::from(self.written / 10_000) - 11_644_473_600_000i128;
        i64::try_from(milliseconds).map_err(|_| {
            error(
                "STOCK_TIME",
                "Source Last Write Time is outside i64 UTC milliseconds",
            )
        })
    }
}

struct SourceFile {
    handle: Handle,
    identity: Identity,
}

impl SourceFile {
    fn open(path: &Path) -> Result<Self, StorageError> {
        let path_wide = wide(&path.to_string_lossy());
        let handle = unsafe {
            CreateFileW(
                path_wide.as_ptr(),
                GENERIC_READ,
                SHARE_ALL,
                null_mut(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE {
            return Err(error(
                "STOCK_OPEN",
                &format!(
                    "{}; выберите другой sklad.db",
                    os_error("CreateFileW(sklad.db)")
                ),
            ));
        }
        let identity = Self::identity(handle);
        match identity {
            Ok(identity) => Ok(Self { handle, identity }),
            Err(error) => {
                unsafe {
                    CloseHandle(handle);
                }
                Err(error)
            }
        }
    }

    fn identity(handle: Handle) -> Result<Identity, StorageError> {
        let mut info = FileInformation {
            attributes: 0,
            created_low: 0,
            created_high: 0,
            accessed_low: 0,
            accessed_high: 0,
            written_low: 0,
            written_high: 0,
            volume: 0,
            size_high: 0,
            size_low: 0,
            links: 0,
            index_high: 0,
            index_low: 0,
        };
        if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
            return Err(error(
                "STOCK_IDENTITY",
                &os_error("GetFileInformationByHandle"),
            ));
        }
        Ok(Identity {
            volume: info.volume,
            index: ((info.index_high as u64) << 32) | info.index_low as u64,
            size: ((info.size_high as u64) << 32) | info.size_low as u64,
            written: ((info.written_high as u64) << 32) | info.written_low as u64,
            attributes: info.attributes,
        })
    }

    fn current(&self) -> Result<Identity, StorageError> {
        Self::identity(self.handle)
    }

    fn hash(&mut self) -> Result<([u8; 32], [u8; 16]), StorageError> {
        self.read_all(None)
    }

    fn copy_hash(&mut self, path: &Path) -> Result<([u8; 32], [u8; 16]), StorageError> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|value| error("STOCK_TEMP", &value.to_string()))?;
        let result = self.read_all(Some(&mut file));
        if result.is_ok() {
            file.sync_all()
                .map_err(|value| error("STOCK_TEMP_SYNC", &value.to_string()))?;
        }
        result
    }

    fn read_all(
        &mut self,
        mut destination: Option<&mut fs::File>,
    ) -> Result<([u8; 32], [u8; 16]), StorageError> {
        if unsafe { SetFilePointerEx(self.handle, 0, null_mut(), 0) } == 0 {
            return Err(error("STOCK_SEEK", &os_error("SetFilePointerEx")));
        }
        let mut hash = Sha256::new();
        let mut header = [0u8; 16];
        let mut header_len = 0usize;
        let mut buffer = [0u8; 65_536];
        loop {
            let mut count = 0u32;
            if unsafe {
                ReadFile(
                    self.handle,
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                    &mut count,
                    null_mut(),
                )
            } == 0
            {
                return Err(error("STOCK_READ", &os_error("ReadFile")));
            }
            if count == 0 {
                break;
            }
            if header_len < header.len() {
                let copy = (header.len() - header_len).min(count as usize);
                header[header_len..header_len + copy].copy_from_slice(&buffer[..copy]);
                header_len += copy;
            }
            if let Some(file) = destination.as_deref_mut() {
                file.write_all(&buffer[..count as usize])
                    .map_err(|value| error("STOCK_COPY", &value.to_string()))?;
            }
            hash.update(&buffer[..count as usize]);
        }
        if header_len != 16 || header != *b"SQLite format 3\0" {
            return Err(error("STOCK_HEADER", "Файл не является SQLite format 3"));
        }
        Ok((hash.finish(), header))
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

struct PendingSource {
    path: PathBuf,
}

impl PendingSource {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PendingSource {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub struct NewItem {
    pub source_id: i64,
    pub external_id: String,
    pub name: String,
    pub brand: Option<String>,
    pub metadata: String,
}

pub struct NewNumber {
    pub source_id: i64,
    pub item: [u8; 16],
    pub raw: String,
    pub normalized: String,
    pub number_type: String,
}

pub struct NewOperation {
    pub source_operation_id: i64,
    pub source_item_id: i64,
    pub operation_type: String,
    pub quantity: i64,
    pub created_at_raw: String,
}

#[derive(Clone)]
pub struct StockOffer {
    pub external_id: String,
    pub name: String,
    pub brand: Option<String>,
    pub available_qty: i64,
    pub raw_number: String,
    pub number_type: String,
    pub sale_price_kop: Option<i64>,
}

impl StockOffer {
    pub fn location(&self) -> Option<&str> {
        None
    }
    pub fn price_basis(&self) -> &'static str {
        "PER_UNIT"
    }
    pub fn order_unit(&self) -> &'static str {
        "ITEM"
    }
    pub fn package_item_qty(&self) -> i64 {
        1
    }
    pub fn availability_status(&self) -> &'static str {
        if self.available_qty > 0 {
            "IN_STOCK"
        } else {
            "OUT_OF_STOCK"
        }
    }
    pub fn margin_label(&self) -> &'static str {
        "Маржа неизвестна"
    }
    pub fn supplier_order_eligible(&self) -> bool {
        false
    }
    pub fn price_label(&self) -> String {
        self.sale_price_kop.map_or_else(
            || "Цена не задана".to_string(),
            |value| format!("{}.{:02} RUB", value / 100, value % 100),
        )
    }
    pub fn set_manual_price(&mut self, value: i64) -> Result<(), String> {
        if !(0..=99_999_999_999).contains(&value) {
            return Err("PRICE_RANGE".to_string());
        }
        self.sale_price_kop = Some(value);
        Ok(())
    }
}

pub enum TestFault {
    Crash,
    Replace(PathBuf),
}

struct ItemState {
    id: [u8; 16],
    quantity: i64,
    operations: i64,
}

struct Guard<'a> {
    storage: &'a Storage,
    id: [u8; 16],
    armed: bool,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.storage.stock_abort(self.id);
        }
    }
}

pub fn import(
    storage: &Storage,
    selected: &Path,
    fault: Option<TestFault>,
) -> Result<String, StorageError> {
    let path = canonical_local_path(selected)?;
    check_sidecars(&path)?;
    let mut source = SourceFile::open(&path)?;
    if source.identity.size > MAX_FILE_SIZE {
        return Err(error(
            "STOCK_FILE_LIMIT",
            "Файл sklad.db превышает 128 МиБ; выберите поддерживаемый файл",
        ));
    }
    let before = source.identity.clone();
    let temporary = PendingSource::new(storage.directory.exports.join(format!(
        ".partsprice-stock-{}-{}.tmp",
        utc_millis()?,
        std::process::id()
    )));
    let (source_hash, _) = source.copy_hash(temporary.path())?;
    let identity_text = before.text();
    let (snapshot, _) = storage.stock_begin(
        path.to_string_lossy().into_owned(),
        identity_text,
        before.size,
        before.last_write_utc()?,
        utc_millis()?,
        source_hash,
    )?;
    let mut guard = Guard {
        storage,
        id: snapshot,
        armed: true,
    };
    let uri = sqlite_uri(temporary.path())?;
    let connection = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(sql)?;
    connection.execute_batch("PRAGMA query_only=ON; PRAGMA foreign_keys=ON; PRAGMA cache_size=-2000; PRAGMA busy_timeout=0").map_err(sql)?;
    validate_schema(&connection)?;
    let counts: (i64, i64, i64) = connection.query_row("SELECT (SELECT count(*) FROM Items), (SELECT count(*) FROM PartNumbers), (SELECT count(*) FROM Operations)", [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).map_err(sql)?;
    if counts.0 > MAX_ITEMS || counts.1 > MAX_NUMBERS || counts.2 > MAX_OPERATIONS {
        return Err(error(
            "STOCK_COUNT_LIMIT",
            "Превышен лимит 20000 позиций, 100000 номеров или 100000 операций",
        ));
    }
    let mut items = HashMap::with_capacity(counts.0 as usize);
    let mut batch = Vec::with_capacity(BATCH);
    let mut item_statement = connection.prepare("SELECT Id, Code, Name, Manufacturer, Unit, CarApplicability, Comment, Diameter, Thickness, Width FROM Items ORDER BY Id").map_err(sql)?;
    let mut rows = item_statement.query([]).map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let source_id: i64 = row.get(0).map_err(sql)?;
        let code: String = row.get(1).map_err(sql)?;
        let name: String = row.get(2).map_err(sql)?;
        let brand: Option<String> = row.get(3).map_err(sql)?;
        let unit: String = row.get(4).map_err(sql)?;
        if code.is_empty()
            || (code.len() > 1 && code.starts_with('0'))
            || name.is_empty()
            || unit != "Шт"
        {
            return Err(error(
                "STOCK_ITEM_VALUE",
                "Пустой Code/Name, ведущий ноль Code или неизвестная единица измерения",
            ));
        }
        let metadata = metadata_json(&[
            row.get(5).map_err(sql)?,
            row.get(6).map_err(sql)?,
            row.get(7).map_err(sql)?,
            row.get(8).map_err(sql)?,
            row.get(9).map_err(sql)?,
        ]);
        batch.push(NewItem {
            source_id,
            external_id: code,
            name,
            brand,
            metadata,
        });
        if batch.len() == BATCH {
            flush_items(storage, snapshot, &mut batch, &mut items)?;
        }
    }
    flush_items(storage, snapshot, &mut batch, &mut items)?;
    drop(rows);
    drop(item_statement);
    if let Some(TestFault::Crash) = fault {
        std::process::exit(73);
    }
    if let Some(TestFault::Replace(replacement)) = &fault {
        let original = wide(&path.to_string_lossy());
        let replacement = wide(&replacement.to_string_lossy());
        if unsafe {
            ReplaceFileW(
                original.as_ptr(),
                replacement.as_ptr(),
                null(),
                1,
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            return Err(error("STOCK_TEST_REPLACE", &os_error("ReplaceFileW")));
        }
    }
    let mut stored_numbers = 0i64;
    let mut duplicates = 0i64;
    let mut unusual = 0i64;
    let mut previous: Option<(i64, String, String)> = None;
    let mut number_batch = Vec::with_capacity(BATCH);
    let mut number_statement = connection.prepare("SELECT Id, ItemId, NumberType, NumberRaw FROM PartNumbers ORDER BY ItemId, NumberType, NumberRaw, Id").map_err(sql)?;
    let mut number_rows = number_statement.query([]).map_err(sql)?;
    while let Some(row) = number_rows.next().map_err(sql)? {
        let source_id: i64 = row.get(0).map_err(sql)?;
        let item_id: i64 = row.get(1).map_err(sql)?;
        let number_type: String = row.get(2).map_err(sql)?;
        let raw: String = row.get(3).map_err(sql)?;
        let item = items.get(&item_id).ok_or_else(|| {
            error(
                "STOCK_NUMBER_OWNER",
                "Номер ссылается на отсутствующую позицию",
            )
        })?;
        if number_type != "OEM" && number_type != "Аналог" {
            return Err(error("STOCK_NUMBER_TYPE", "Неизвестный NumberType"));
        }
        let normalized =
            numbers::normalize(&raw).map_err(|message| error("STOCK_NUMBER_INVALID", &message))?;
        if numbers::needs_warning(&raw) {
            unusual = unusual
                .checked_add(1)
                .ok_or_else(|| error("STOCK_COUNTER", "Warning counter overflow"))?;
        }
        if previous
            .as_ref()
            .is_some_and(|value| value.0 == item_id && value.1 == number_type && value.2 == raw)
        {
            duplicates = duplicates
                .checked_add(1)
                .ok_or_else(|| error("STOCK_COUNTER", "Duplicate counter overflow"))?;
            continue;
        }
        previous = Some((item_id, number_type.clone(), raw.clone()));
        let number_type = if number_type == "OEM" {
            "OEM"
        } else {
            "ANALOG"
        }
        .to_string();
        number_batch.push(NewNumber {
            source_id,
            item: item.id,
            raw,
            normalized,
            number_type,
        });
        stored_numbers = stored_numbers
            .checked_add(1)
            .ok_or_else(|| error("STOCK_COUNTER", "Number counter overflow"))?;
        if number_batch.len() == BATCH {
            flush_numbers(storage, snapshot, &mut number_batch)?;
        }
    }
    flush_numbers(storage, snapshot, &mut number_batch)?;
    drop(number_rows);
    drop(number_statement);
    let mut operation_batch = Vec::with_capacity(BATCH);
    let mut operation_statement = connection
        .prepare(
            "SELECT Id, OperationType, ItemId, Quantity, CreatedAt FROM Operations ORDER BY Id",
        )
        .map_err(sql)?;
    let mut operation_rows = operation_statement.query([]).map_err(sql)?;
    while let Some(row) = operation_rows.next().map_err(sql)? {
        let operation_id: i64 = row.get(0).map_err(sql)?;
        let operation_type: String = row.get(1).map_err(sql)?;
        let item_id: i64 = row.get(2).map_err(sql)?;
        let quantity: i64 = row.get(3).map_err(sql)?;
        let created: String = row.get(4).map_err(sql)?;
        if operation_type != "Приход" || quantity <= 0 {
            return Err(error(
                "STOCK_OPERATION",
                "Неизвестный OperationType или неположительный Quantity",
            ));
        }
        let item = items.get_mut(&item_id).ok_or_else(|| {
            error(
                "STOCK_OPERATION_OWNER",
                "Операция ссылается на отсутствующую позицию",
            )
        })?;
        item.quantity = item
            .quantity
            .checked_add(quantity)
            .ok_or_else(|| error("STOCK_QUANTITY_OVERFLOW", "Переполнение остатка"))?;
        if item.quantity < 0 {
            return Err(error("STOCK_NEGATIVE_QUANTITY", "Отрицательный остаток"));
        }
        item.operations = item
            .operations
            .checked_add(1)
            .ok_or_else(|| error("STOCK_COUNTER", "Operation counter overflow"))?;
        operation_batch.push(NewOperation {
            source_operation_id: operation_id,
            source_item_id: item_id,
            operation_type,
            quantity,
            created_at_raw: created,
        });
        if operation_batch.len() == BATCH {
            flush_operations(storage, snapshot, &mut operation_batch)?;
        }
    }
    flush_operations(storage, snapshot, &mut operation_batch)?;
    drop(operation_rows);
    drop(operation_statement);
    connection.close().map_err(|(_, value)| sql(value))?;
    drop(temporary);
    if source.current()? != before {
        return Err(error(
            "STOCK_UNSTABLE",
            "Файл изменился во время чтения — повторите импорт",
        ));
    }
    let (after_hash, _) = source.hash()?;
    if after_hash != source_hash {
        return Err(error("STOCK_UNSTABLE", "SHA-256 изменился во время чтения"));
    }
    drop(source);
    check_sidecars(&path)?;
    let reopened = SourceFile::open(&path)?;
    if reopened.identity != before {
        return Err(error(
            "STOCK_REPLACED",
            "Путь указывает на другой файл после чтения",
        ));
    }
    drop(reopened);
    let quantities = items
        .into_iter()
        .map(|(source_id, item)| (source_id, item.quantity, item.operations))
        .collect();
    let counters = format!(
        "{{\"items\":{},\"source_numbers\":{},\"numbers\":{},\"operations\":{}}}",
        counts.0, counts.1, stored_numbers, counts.2
    );
    let warnings = format!(
        "[{{\"code\":\"DUPLICATE_NUMBERS\",\"count\":{duplicates}}},{{\"code\":\"UNUSUAL_NUMBER_CHARACTERS\",\"count\":{unusual}}},{{\"code\":\"NORMALIZATION_RECALCULATED\",\"version\":\"parts-number-v1\"}}]"
    );
    storage.stock_finish(
        snapshot,
        quantities,
        (counts.0, stored_numbers, counts.2),
        path.to_string_lossy().into_owned(),
        counters,
        warnings,
    )?;
    guard.armed = false;
    storage.stock_summary()
}

pub fn refresh(storage: &Storage) -> Result<String, StorageError> {
    let state = storage.stock_source_state()?;
    let selected = state
        .path
        .ok_or_else(|| error("STOCK_NOT_CONFIGURED", "Выберите локальный sklad.db"))?;
    let path = canonical_local_path(Path::new(&selected))?;
    check_sidecars(&path)?;
    let source = SourceFile::open(&path)?;
    if state.has_snapshot
        && state.identity.as_deref() == Some(source.identity.text().as_str())
        && path.to_string_lossy() == selected
    {
        return storage.stock_summary();
    }
    drop(source);
    import(storage, &path, None)
}

pub fn search_with_refresh(
    storage: &Storage,
    batch: &crate::input::Batch,
    number_type: crate::input::NumberType,
) -> Result<crate::db::StockSearchResult, StorageError> {
    search_with_refresh_mode(storage, batch, number_type, false)
}

pub fn search_with_refresh_mode(
    storage: &Storage,
    batch: &crate::input::Batch,
    number_type: crate::input::NumberType,
    include_analogs: bool,
) -> Result<crate::db::StockSearchResult, StorageError> {
    let state = storage.stock_source_state()?;
    let mut warning = None;
    if state.path.is_some() {
        if let Err(value) = refresh(storage) {
            if !state.has_snapshot {
                return Err(value);
            }
            warning = Some(format!(
                "Новое чтение не выполнено: {value}; показан прежний снимок"
            ));
        }
    } else if !state.has_snapshot {
        return Err(error(
            "STOCK_NOT_CONFIGURED",
            "Выберите sklad.db через кнопку «Склад»",
        ));
    }
    let mut result = if include_analogs {
        storage.stock_search_mode(batch, number_type, true)?
    } else {
        storage.stock_search(batch, number_type)?
    };
    result.warning = warning;
    Ok(result)
}

pub fn r1_self_test(reference: &Path, root: &Path) -> Result<String, StorageError> {
    let directory = crate::db::DataDirectory::create(root)?;
    let storage = Storage::open(directory)?;
    let before = SourceFile::open(reference)?;
    let before_identity = before.identity.clone();
    drop(before);
    import(&storage, reference, None)?;
    let batch = crate::input::parse("Toyota 17801-F0060\nToyota17801F0060;2\n\n---")
        .map_err(|value| error("R1_T03_INPUT", &value))?;
    let result = search_with_refresh(&storage, &batch, crate::input::NumberType::Auto)?;
    if result.rows.len() != 6 || result.valid_groups != 2 || result.matched_groups != 2 {
        return Err(error(
            "R1_T03_GROUPS",
            "Duplicate groups or stock matches were merged",
        ));
    }
    let first_group_qty = result
        .rows
        .iter()
        .filter(|row| row.source_line == 1)
        .map(|row| row.requested_qty)
        .collect::<Vec<_>>();
    let second_group_qty = result
        .rows
        .iter()
        .filter(|row| row.source_line == 2)
        .map(|row| row.requested_qty)
        .collect::<Vec<_>>();
    if first_group_qty != [1, 1, 1] || second_group_qty != [2, 2, 2] {
        return Err(error(
            "R1_T03_QUANTITY",
            "Group quantities were not retained",
        ));
    }
    let normalized =
        crate::numbers::normalize("JDJA-8ADFF").map_err(|value| error("R1_T03_INPUT", &value))?;
    let automatic = storage.stock_lookup(&normalized, None)?;
    if automatic.is_empty() {
        return Err(error("R1_T03_AUTO", "The reference AUTO match is absent"));
    }
    let selected_type = automatic[0].number_type.clone();
    let filtered = storage.stock_lookup(&normalized, Some(&selected_type))?;
    if filtered.len()
        != automatic
            .iter()
            .filter(|offer| offer.number_type == selected_type)
            .count()
    {
        return Err(error(
            "R1_T03_TYPE",
            "Explicit number type filtering failed",
        ));
    }
    let mut row = result
        .rows
        .into_iter()
        .next()
        .ok_or_else(|| error("R1_T03_ROW", "No stock row"))?;
    if row.offer.price_basis() != "PER_UNIT"
        || row.offer.order_unit() != "ITEM"
        || row.offer.package_item_qty() != 1
        || row.offer.supplier_order_eligible()
    {
        return Err(error(
            "R1_T03_MODEL",
            "The stock commercial contract is invalid",
        ));
    }
    row.offer
        .set_manual_price(12_345)
        .map_err(|value| error("R1_T03_PRICE", &value))?;
    if row.offer.price_label() != "123.45 RUB" || row.offer.margin_label() != "Маржа неизвестна"
    {
        return Err(error("R1_T03_PRICE", "Manual price was not retained"));
    }
    let saved_groups: i64 = storage
        .reader()
        .query_row("SELECT count(*) FROM search_requests", [], |row| row.get(0))
        .map_err(|value| StorageError::sqlite("R1_T03_HISTORY", value))?;
    if saved_groups != 2 {
        return Err(error(
            "R1_T03_HISTORY",
            "Valid source groups were not persisted independently",
        ));
    }
    let after = SourceFile::open(reference)?;
    if after.identity != before_identity {
        return Err(error(
            "R1_T03_READONLY",
            "The reference source identity changed",
        ));
    }
    Ok("{\"status\":\"PASS\",\"reference_items\":7,\"duplicate_groups\":2,\"result_rows\":6,\"requested_quantities\":[1,2],\"auto_match\":true,\"explicit_type_filter\":true,\"search_requests_saved\":2,\"stock_contract\":\"PER_UNIT/ITEM\",\"manual_price\":true,\"supplier_order_eligible\":false,\"source_unchanged\":true}".to_string())
}

fn flush_items(
    storage: &Storage,
    snapshot: [u8; 16],
    batch: &mut Vec<NewItem>,
    items: &mut HashMap<i64, ItemState>,
) -> Result<(), StorageError> {
    if batch.is_empty() {
        return Ok(());
    }
    for (source_id, id) in storage.stock_add_items(snapshot, std::mem::take(batch))? {
        if items
            .insert(
                source_id,
                ItemState {
                    id,
                    quantity: 0,
                    operations: 0,
                },
            )
            .is_some()
        {
            return Err(error("STOCK_ITEM_ID", "Дублирующийся Items.Id"));
        }
    }
    *batch = Vec::with_capacity(BATCH);
    Ok(())
}

fn flush_numbers(
    storage: &Storage,
    _snapshot: [u8; 16],
    batch: &mut Vec<NewNumber>,
) -> Result<(), StorageError> {
    if !batch.is_empty() {
        storage.stock_add_numbers(std::mem::take(batch))?;
        *batch = Vec::with_capacity(BATCH);
    }
    Ok(())
}

fn flush_operations(
    storage: &Storage,
    snapshot: [u8; 16],
    batch: &mut Vec<NewOperation>,
) -> Result<(), StorageError> {
    if !batch.is_empty() {
        storage.stock_add_operations(snapshot, std::mem::take(batch))?;
        *batch = Vec::with_capacity(BATCH);
    }
    Ok(())
}

fn canonical_local_path(path: &Path) -> Result<PathBuf, StorageError> {
    if !path.is_absolute() || path.to_string_lossy().starts_with("\\\\") {
        return Err(error(
            "STOCK_PATH",
            "Требуется явно выбранный локальный абсолютный путь",
        ));
    }
    let canonical = fs::canonicalize(path)
        .map_err(|value| error("STOCK_PATH", &format!("{value}; выберите другой sklad.db")))?;
    let text = canonical.to_string_lossy();
    let text = text.strip_prefix("\\\\?\\").unwrap_or(&text);
    if text.starts_with("\\\\") || text.as_bytes().get(1).is_none_or(|value| *value != b':') {
        return Err(error("STOCK_REMOTE", "Сетевой путь к sklad.db запрещён"));
    }
    let root = format!("{}\\", &text[..2]);
    match unsafe { GetDriveTypeW(wide(&root).as_ptr()) } {
        2 => Err(error(
            "STOCK_REMOVABLE",
            "Съёмный диск для sklad.db не поддерживается",
        )),
        4 => Err(error("STOCK_REMOTE", "Сетевой диск для sklad.db запрещён")),
        3 => Ok(PathBuf::from(text)),
        _ => Err(error(
            "STOCK_PATH",
            "Не удалось подтвердить локальный fixed диск",
        )),
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn check_sidecars(path: &Path) -> Result<(), StorageError> {
    for suffix in ["-wal", "-shm"] {
        match fs::symlink_metadata(sidecar(path, suffix)) {
            Ok(_) => {
                return Err(error(
                    "STOCK_LIVE_WAL",
                    "Live WAL/SHM требует новой версии контракта",
                ));
            }
            Err(value) if value.kind() == std::io::ErrorKind::NotFound => {}
            Err(value) => return Err(error("STOCK_SIDECAR", &value.to_string())),
        }
    }
    Ok(())
}

fn sqlite_uri(path: &Path) -> Result<String, StorageError> {
    let text = path
        .to_str()
        .ok_or_else(|| error("STOCK_PATH", "Путь sklad.db не является Unicode"))?;
    let text = text.strip_prefix("\\\\?\\").unwrap_or(text);
    let text = text.replace('\\', "/");
    let mut result = String::from("file:");
    for byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'/' | b':' | b'.' | b'_' | b'-' | b'~')
        {
            result.push(*byte as char);
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result.push_str("?mode=ro&immutable=1");
    Ok(result)
}

fn validate_schema(connection: &Connection) -> Result<(), StorageError> {
    let user_version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(sql)?;
    let application_id: i64 = connection
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .map_err(sql)?;
    let journal_mode: String = connection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .map_err(sql)?;
    let version = (user_version, application_id, journal_mode);
    if version.0 != 0 || version.1 != 0 || version.2 != "delete" {
        return Err(error(
            "STOCK_JOURNAL_VERSION",
            "user_version/application_id/journal_mode отличаются от контракта",
        ));
    }
    let quick: String = connection
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(sql)?;
    if quick != "ok" {
        return Err(error("STOCK_INTEGRITY", "quick_check отклонил файл"));
    }
    if connection
        .prepare("PRAGMA foreign_key_check")
        .map_err(sql)?
        .query([])
        .map_err(sql)?
        .next()
        .map_err(sql)?
        .is_some()
    {
        return Err(error(
            "STOCK_FOREIGN_KEY",
            "foreign_key_check обнаружил нарушение",
        ));
    }
    let migrations = connection
        .prepare(
            "SELECT MigrationId, ProductVersion FROM __EFMigrationsHistory ORDER BY MigrationId",
        )
        .map_err(sql)?;
    let mut statement = migrations;
    let mut rows = statement.query([]).map_err(sql)?;
    let expected = [
        ("20261101110457_InitialCreate", "8.0.22"),
        ("20261101122728_AddPhysicalParameters", "8.0.22"),
        ("20261101161028_OptimizeSearchIndexes", "8.0.22"),
    ];
    for pair in expected {
        let row = rows
            .next()
            .map_err(sql)?
            .ok_or_else(|| error("STOCK_MIGRATION", "Отсутствует EF-миграция"))?;
        let actual: (String, String) = (row.get(0).map_err(sql)?, row.get(1).map_err(sql)?);
        if actual.0 != pair.0 || actual.1 != pair.1 {
            return Err(error("STOCK_MIGRATION", "Неизвестный набор EF-миграций"));
        }
    }
    if rows.next().map_err(sql)?.is_some() {
        return Err(error("STOCK_MIGRATION", "Дополнительная EF-миграция"));
    }
    drop(rows);
    drop(statement);
    let mut objects_statement = connection
        .prepare("SELECT type, name, COALESCE(sql, '') FROM sqlite_master ORDER BY name")
        .map_err(sql)?;
    let mut objects = objects_statement.query([]).map_err(sql)?;
    let mut names = Vec::new();
    while let Some(row) = objects.next().map_err(sql)? {
        let object_type: String = row.get(0).map_err(sql)?;
        let name: String = row.get(1).map_err(sql)?;
        let ddl: String = row.get(2).map_err(sql)?;
        if name == "sqlite_autoindex___EFMigrationsHistory_1" {
            if object_type != "index" || !ddl.is_empty() {
                return Err(error("STOCK_SCHEMA", "Неверный PK индекс миграций"));
            }
        } else {
            let expected_ddl = expected_ddl(&name).ok_or_else(|| {
                error(
                    "STOCK_SCHEMA_OBJECT",
                    &format!("Неизвестный объект схемы {name}"),
                )
            })?;
            let actual: String = ddl.chars().filter(|value| !value.is_whitespace()).collect();
            if actual
                != expected_ddl
                    .chars()
                    .filter(|value| !value.is_whitespace())
                    .collect::<String>()
            {
                return Err(error(
                    "STOCK_SCHEMA_DDL",
                    &format!("DDL объекта {name} отличается от контракта"),
                ));
            }
        }
        names.push(name);
    }
    if names.len() != 11 {
        return Err(error(
            "STOCK_SCHEMA_COUNT",
            "Набор объектов схемы отличается от контракта",
        ));
    }
    drop(objects);
    drop(objects_statement);
    for (table, columns) in [
        (
            "Items",
            vec![
                ("Id", "INTEGER", 1, 1),
                ("Code", "TEXT", 1, 0),
                ("Name", "TEXT", 1, 0),
                ("Manufacturer", "TEXT", 0, 0),
                ("Unit", "TEXT", 1, 0),
                ("CarApplicability", "TEXT", 0, 0),
                ("Comment", "TEXT", 0, 0),
                ("Diameter", "TEXT", 0, 0),
                ("Thickness", "TEXT", 0, 0),
                ("Width", "TEXT", 0, 0),
            ],
        ),
        (
            "PartNumbers",
            vec![
                ("Id", "INTEGER", 1, 1),
                ("ItemId", "INTEGER", 1, 0),
                ("NumberType", "TEXT", 1, 0),
                ("NumberRaw", "TEXT", 1, 0),
                ("NumberNormalized", "TEXT", 1, 0),
                ("Comment", "TEXT", 0, 0),
            ],
        ),
        (
            "Operations",
            vec![
                ("Id", "INTEGER", 1, 1),
                ("OperationType", "TEXT", 1, 0),
                ("ItemId", "INTEGER", 1, 0),
                ("Quantity", "INTEGER", 1, 0),
                ("CreatedAt", "TEXT", 1, 0),
                ("Comment", "TEXT", 0, 0),
            ],
        ),
        (
            "__EFMigrationsHistory",
            vec![
                ("MigrationId", "TEXT", 1, 1),
                ("ProductVersion", "TEXT", 1, 0),
            ],
        ),
    ] {
        let mut statement = connection
            .prepare(&format!("PRAGMA table_info(\"{table}\")"))
            .map_err(sql)?;
        let mut rows = statement.query([]).map_err(sql)?;
        for (cid, (name, kind, not_null, pk)) in columns.iter().enumerate() {
            let row = rows
                .next()
                .map_err(sql)?
                .ok_or_else(|| error("STOCK_COLUMN", "Отсутствует обязательный столбец"))?;
            let actual: (i64, String, String, i64, Option<String>, i64) = (
                row.get(0).map_err(sql)?,
                row.get(1).map_err(sql)?,
                row.get(2).map_err(sql)?,
                row.get(3).map_err(sql)?,
                row.get(4).map_err(sql)?,
                row.get(5).map_err(sql)?,
            );
            if actual
                != (
                    cid as i64,
                    (*name).to_string(),
                    (*kind).to_string(),
                    *not_null,
                    None,
                    *pk,
                )
            {
                return Err(error(
                    "STOCK_COLUMN",
                    &format!("Столбец {table}.{name} отличается от контракта"),
                ));
            }
        }
        if rows.next().map_err(sql)?.is_some() {
            return Err(error("STOCK_COLUMN", "Дополнительный столбец"));
        }
    }
    for table in ["PartNumbers", "Operations"] {
        let foreign: (i64, i64, String, String, String, String, String, String) = connection
            .query_row(
                &format!("PRAGMA foreign_key_list(\"{table}\")"),
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .map_err(sql)?;
        if foreign
            != (
                0,
                0,
                "Items".to_string(),
                "ItemId".to_string(),
                "Id".to_string(),
                "NO ACTION".to_string(),
                "CASCADE".to_string(),
                "NONE".to_string(),
            )
        {
            return Err(error("STOCK_FOREIGN_SCHEMA", "FK отличается от контракта"));
        }
    }
    Ok(())
}

fn expected_ddl(name: &str) -> Option<&'static str> {
    match name {
        "Items" => Some(
            r#"CREATE TABLE "Items" ("Id" INTEGER NOT NULL CONSTRAINT "PK_Items" PRIMARY KEY AUTOINCREMENT, "Code" TEXT NOT NULL, "Name" TEXT NOT NULL, "Manufacturer" TEXT NULL, "Unit" TEXT NOT NULL, "CarApplicability" TEXT NULL, "Comment" TEXT NULL, "Diameter" TEXT NULL, "Thickness" TEXT NULL, "Width" TEXT NULL)"#,
        ),
        "PartNumbers" => Some(
            r#"CREATE TABLE "PartNumbers" ("Id" INTEGER NOT NULL CONSTRAINT "PK_PartNumbers" PRIMARY KEY AUTOINCREMENT, "ItemId" INTEGER NOT NULL, "NumberType" TEXT NOT NULL, "NumberRaw" TEXT NOT NULL, "NumberNormalized" TEXT NOT NULL, "Comment" TEXT NULL, CONSTRAINT "FK_PartNumbers_Items_ItemId" FOREIGN KEY ("ItemId") REFERENCES "Items" ("Id") ON DELETE CASCADE)"#,
        ),
        "Operations" => Some(
            r#"CREATE TABLE "Operations" ("Id" INTEGER NOT NULL CONSTRAINT "PK_Operations" PRIMARY KEY AUTOINCREMENT, "OperationType" TEXT NOT NULL, "ItemId" INTEGER NOT NULL, "Quantity" INTEGER NOT NULL, "CreatedAt" TEXT NOT NULL, "Comment" TEXT NULL, CONSTRAINT "FK_Operations_Items_ItemId" FOREIGN KEY ("ItemId") REFERENCES "Items" ("Id") ON DELETE CASCADE)"#,
        ),
        "__EFMigrationsHistory" => Some(
            r#"CREATE TABLE "__EFMigrationsHistory" ("MigrationId" TEXT NOT NULL CONSTRAINT "PK___EFMigrationsHistory" PRIMARY KEY, "ProductVersion" TEXT NOT NULL)"#,
        ),
        "IX_Items_Code" => Some(r#"CREATE UNIQUE INDEX "IX_Items_Code" ON "Items" ("Code")"#),
        "IX_Operations_ItemId" => {
            Some(r#"CREATE INDEX "IX_Operations_ItemId" ON "Operations" ("ItemId")"#)
        }
        "IX_PartNumbers_ItemId" => {
            Some(r#"CREATE INDEX "IX_PartNumbers_ItemId" ON "PartNumbers" ("ItemId")"#)
        }
        "IX_PartNumbers_NumberNormalized" => Some(
            r#"CREATE INDEX "IX_PartNumbers_NumberNormalized" ON "PartNumbers" ("NumberNormalized")"#,
        ),
        "IX_PartNumbers_NumberType_NumberNormalized" => Some(
            r#"CREATE INDEX "IX_PartNumbers_NumberType_NumberNormalized" ON "PartNumbers" ("NumberType", "NumberNormalized")"#,
        ),
        "sqlite_sequence" => Some("CREATE TABLE sqlite_sequence(name,seq)"),
        _ => None,
    }
}

fn metadata_json(values: &[Option<String>]) -> String {
    let names = [
        "car_applicability",
        "comment",
        "diameter",
        "thickness",
        "width",
    ];
    let fields = names
        .iter()
        .zip(values)
        .map(|(name, value)| {
            format!(
                "\"{name}\":{}",
                value.as_ref().map_or_else(
                    || "null".to_string(),
                    |value| format!("\"{}\"", json_escape(value))
                )
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{fields}}}")
}

fn json_escape(value: &str) -> String {
    value
        .chars()
        .flat_map(|character| match character {
            '\"' => "\\\"".chars().collect::<Vec<_>>(),
            '\\' => "\\\\".chars().collect(),
            value if value.is_control() => format!("\\u{:04x}", value as u32).chars().collect(),
            value => vec![value],
        })
        .collect()
}

fn sql(value: rusqlite::Error) -> StorageError {
    error("STOCK_SQLITE", &value.to_string())
}

fn error(code: &'static str, message: &str) -> StorageError {
    StorageError {
        code,
        message: message.to_string(),
    }
}
