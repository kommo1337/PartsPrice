use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::params;

use crate::db::{Storage, StorageError, new_uuid, utc_millis};
use crate::pdf::{ClientDocument, ClientGroup, ClientLine};
use crate::sha256;
use crate::win32::{MoveFileExW, wide};

const MAX_KOP: i64 = 99_999_999_999;

#[derive(Clone)]
pub struct StoredDocument {
    pub version_id: [u8; 16],
    pub document: ClientDocument,
}

#[derive(Clone, Debug)]
pub struct ExportReceipt {
    pub path: PathBuf,
    pub sha256: [u8; 32],
    pub size_bytes: u64,
}

fn uuid(bytes: Vec<u8>, code: &'static str) -> Result<[u8; 16], StorageError> {
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| StorageError::new(code, "Invalid UUID in stored proposal"))
}

pub fn load(storage: &Storage, version_id: [u8; 16]) -> Result<StoredDocument, StorageError> {
    let header = storage.reader().query_row(
        "SELECT p.id, v.id, p.proposal_number, v.version_number, v.issued_utc, COALESCE(v.valid_until_utc,p.valid_until_utc), v.contact_name, v.contact_value, v.comment, v.total_kop, v.selected_groups, v.group_count FROM proposal_versions v JOIN proposals p ON p.id=v.proposal_id WHERE v.id=?1 AND v.issued_utc IS NOT NULL",
        [version_id.as_slice()],
        |row| Ok((
            row.get::<_,Vec<u8>>(0)?, row.get::<_,Vec<u8>>(1)?, row.get::<_,String>(2)?,
            row.get::<_,i64>(3)?, row.get::<_,i64>(4)?, row.get::<_,Option<i64>>(5)?,
            row.get::<_,Option<String>>(6)?, row.get::<_,Option<String>>(7)?,
            row.get::<_,Option<String>>(8)?, row.get::<_,i64>(9)?,
            row.get::<_,i64>(10)?, row.get::<_,i64>(11)?,
        )),
    ).map_err(|error| StorageError::sqlite("CLIENT_VERSION", error))?;
    let valid_until = header.5.ok_or_else(|| {
        StorageError::new("CLIENT_VALIDITY", "Issued version has no validity boundary")
    })?;
    let version = u32::try_from(header.3)
        .map_err(|_| StorageError::new("CLIENT_VERSION", "Version number exceeds u32"))?;
    let mut statement = storage
        .reader()
        .prepare(
            "SELECT id, raw, requested_qty FROM proposal_groups WHERE version_id=?1 ORDER BY rowid",
        )
        .map_err(|error| StorageError::sqlite("CLIENT_GROUPS", error))?;
    let rows = statement
        .query_map([version_id.as_slice()], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|error| StorageError::sqlite("CLIENT_GROUPS", error))?;
    let mut groups = Vec::new();
    let expected_total = header.9;
    let expected_selected = header.10;
    let expected_count = header.11;
    for row in rows {
        let (row_id, raw, requested_qty) =
            row.map_err(|error| StorageError::sqlite("CLIENT_GROUPS", error))?;
        let mut line_statement = storage.reader().prepare(
            "SELECT name, brand, offered_raw, match_type, provenance, analog_provenance, is_primary, requested_qty, order_qty, actual_items, order_unit, package_item_qty, price_kop, total_kop, delivery_unit, delivery_min, delivery_max, delivery_raw FROM proposal_lines WHERE group_id=?1 ORDER BY rowid",
        ).map_err(|error| StorageError::sqlite("CLIENT_LINES", error))?;
        let line_rows = line_statement
            .query_map([row_id.as_slice()], |row| {
                Ok(ClientLine {
                    name: row.get(0)?,
                    brand: row.get(1)?,
                    number: row.get(2)?,
                    match_type: row.get(3)?,
                    provenance: match row.get::<_, Option<String>>(5)? {
                        Some(analog) => format!("{}; {analog}", row.get::<_, String>(4)?),
                        None => row.get::<_, String>(4)?,
                    },
                    primary: row.get(6)?,
                    requested_qty: row.get(7)?,
                    order_qty: row.get(8)?,
                    offered_qty: row.get(9)?,
                    order_unit: row.get(10)?,
                    package_item_qty: row.get(11)?,
                    price_kop: row.get(12)?,
                    total_kop: row.get(13)?,
                    delivery: delivery_label(
                        row.get(14)?,
                        row.get(15)?,
                        row.get(16)?,
                        row.get(17)?,
                    ),
                })
            })
            .map_err(|error| StorageError::sqlite("CLIENT_LINES", error))?;
        let mut lines = Vec::new();
        for line in line_rows {
            lines.push(line.map_err(|error| StorageError::sqlite("CLIENT_LINES", error))?);
        }
        groups.push(ClientGroup {
            raw,
            requested_qty,
            lines,
        });
    }
    let organization = storage.setting("organization_details")?;
    let document = ClientDocument {
        organization,
        number: header.2,
        version,
        issued_utc: header.4,
        valid_until_utc: valid_until,
        client_name: header.6,
        client_contact: header.7,
        groups,
        comment: header.8,
    };
    let (total, selected, count) =
        summary(&document).map_err(|message| StorageError::new("CLIENT_SNAPSHOT", message))?;
    if total != expected_total
        || selected as i64 != expected_selected
        || count as i64 != expected_count
    {
        return Err(StorageError::new(
            "CLIENT_SNAPSHOT",
            "Stored totals differ from the selected commercial lines",
        ));
    }
    Ok(StoredDocument {
        version_id: uuid(header.1, "CLIENT_VERSION_ID")?,
        document,
    })
}

fn delivery_label(
    unit: String,
    minimum: Option<i64>,
    maximum: Option<i64>,
    raw: Option<String>,
) -> String {
    let unit_label = match unit.as_str() {
        "HOURS" => "ч.",
        "CALENDAR_DAYS" => "календарных дн.",
        "BUSINESS_DAYS" => "рабочих дн.",
        _ => "Не указан",
    };
    let mut text = match (minimum, maximum) {
        (Some(minimum), Some(maximum)) if unit != "UNKNOWN" => {
            format!("{minimum}…{maximum} {unit_label}")
        }
        _ => "Не указан".to_string(),
    };
    if let Some(raw) = raw.filter(|value| !value.is_empty()) {
        text.push_str(&format!("; исходный текст: {raw}"));
    }
    text
}

pub fn summary(document: &ClientDocument) -> Result<(i64, usize, usize), String> {
    let mut total = 0i128;
    let mut selected = 0usize;
    for group in &document.groups {
        let primary: Vec<_> = group.lines.iter().filter(|line| line.primary).collect();
        if primary.len() > 1 {
            return Err("CLIENT_PRIMARY_NOT_UNIQUE".to_string());
        }
        if let Some(line) = primary.first() {
            let value = line.total_kop.ok_or("CLIENT_PRIMARY_TOTAL_MISSING")?;
            total = total
                .checked_add(i128::from(value))
                .ok_or("CLIENT_TOTAL_OVERFLOW")?;
            selected += 1;
        }
    }
    if total > i128::from(MAX_KOP) {
        return Err("CLIENT_TOTAL_RANGE".to_string());
    }
    Ok((total as i64, selected, document.groups.len()))
}

pub fn text(document: &ClientDocument) -> Result<String, String> {
    let (total, selected, count) = summary(document)?;
    if selected == 0 {
        return Err("CLIENT_SELECTION_REQUIRED".to_string());
    }
    let mut output = format!(
        "Предложение {} / версия {}\nВыдано: {}\nДействительно до: {}\n",
        document.number,
        document.version,
        crate::pdf::local_time(document.issued_utc)?,
        crate::pdf::local_time(document.valid_until_utc)?,
    );
    if let Some(organization) = &document.organization {
        output.push_str(&format!("Организация: {organization}\n"));
    }
    if let Some(name) = &document.client_name {
        output.push_str(&format!("Клиент: {name}\n"));
    }
    if let Some(contact) = &document.client_contact {
        output.push_str(&format!("Контакт: {contact}\n"));
    }
    for (index, group) in document.groups.iter().enumerate() {
        output.push_str(&format!(
            "\nГруппа {}: {}; запрошено {} шт.\n",
            index + 1,
            group.raw,
            group.requested_qty
        ));
        if group.lines.is_empty() {
            output.push_str("Варианты не выбраны.\n");
        }
        for line in &group.lines {
            let unit = if line.order_unit == "PACKAGE" {
                "упак."
            } else {
                "шт."
            };
            let price = line
                .price_kop
                .map(crate::pricing::format_money)
                .transpose()?
                .unwrap_or_else(|| "Не указана".to_string());
            let line_total = line
                .total_kop
                .map(crate::pricing::format_money)
                .transpose()?
                .unwrap_or_else(|| "Не указана".to_string());
            output.push_str(&format!(
                "{}; бренд: {}; номер: {}\nСовпадение: {}; источник: {}\nОсновной: {}; запрошено: {} шт.; заказ: {} {}; фактически: {} шт.; упаковка: {} шт.\nСрок: {}; цена: {} RUB; сумма: {} RUB\n",
                line.name,
                line.brand.as_deref().unwrap_or("Не указан"),
                line.number,
                line.match_type,
                line.provenance,
                if line.primary { "да" } else { "нет" },
                line.requested_qty,
                line.order_qty,
                unit,
                line.offered_qty,
                line.package_item_qty,
                line.delivery,
                price,
                line_total,
            ));
        }
    }
    output.push_str(&format!(
        "\nИтого по выбранным вариантам: {} RUB\nВыбрано {selected} из {count} групп\n",
        crate::pricing::format_money(total)?
    ));
    if selected < count {
        output
            .push_str("Внимание: итог не является полной стоимостью всех запрошенных запчастей.\n");
    }
    if let Some(comment) = &document.comment {
        output.push_str(&format!("Комментарий: {comment}\n"));
    }
    output.push_str("Наличие и цену необходимо подтвердить перед заказом.\n");
    Ok(output)
}

pub fn publish_text(text: &str, destination: &Path) -> Result<ExportReceipt, String> {
    publish_bytes(text.as_bytes(), destination, "TEXT")
}

fn publish_bytes(bytes: &[u8], destination: &Path, code: &str) -> Result<ExportReceipt, String> {
    if destination.as_os_str().is_empty() || !destination.is_absolute() {
        return Err(format!("{code}_PATH: требуется абсолютный путь"));
    }
    let parent = destination
        .parent()
        .filter(|path| path.is_dir())
        .ok_or_else(|| format!("{code}_DIRECTORY"))?;
    let stamp = utc_millis().map_err(|error| error.to_string())?;
    let mut pending = None;
    for sequence in 0..100u32 {
        let path = parent.join(format!(
            ".partsprice-{stamp}-{}-{sequence}.tmp",
            std::process::id()
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                pending = Some((path, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("{code}_TEMP: {error}")),
        }
    }
    let (temporary, mut file) = pending.ok_or_else(|| format!("{code}_TEMP_COLLISION"))?;
    let result = (|| {
        file.write_all(bytes)
            .map_err(|error| format!("{code}_WRITE: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("{code}_SYNC: {error}"))?;
        drop(file);
        if unsafe {
            MoveFileExW(
                wide(&temporary.to_string_lossy()).as_ptr(),
                wide(&destination.to_string_lossy()).as_ptr(),
                8,
            )
        } == 0
        {
            return Err(format!(
                "{code}_PUBLISH: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(ExportReceipt {
            path: destination.to_path_buf(),
            sha256: sha256::digest(bytes),
            size_bytes: bytes.len() as u64,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn register(
    storage: &Storage,
    version_id: [u8; 16],
    receipt: &ExportReceipt,
) -> Result<(), StorageError> {
    let id = new_uuid()?;
    let path = receipt.path.to_string_lossy().into_owned();
    let hash = receipt.sha256;
    let created = utc_millis()?;
    storage.transact(move |transaction| {
        let issued: i64 = transaction.query_row(
            "SELECT count(*) FROM proposal_versions WHERE id=?1 AND issued_utc IS NOT NULL",
            [version_id.as_slice()],
            |row| row.get(0),
        ).map_err(|error| StorageError::sqlite("EXPORT_VERSION", error))?;
        if issued != 1 {
            return Err(StorageError::new("EXPORT_VERSION", "Only an issued version can be registered"));
        }
        transaction.execute(
            "INSERT INTO export_records(id, version_id, path, sha256, created_utc) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![id.as_slice(), version_id.as_slice(), path, hash.as_slice(), created],
        ).map_err(|error| StorageError::sqlite("EXPORT_REGISTER", error))?;
        Ok(())
    })
}
