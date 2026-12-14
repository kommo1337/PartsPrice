use rusqlite::params;

use crate::db::{Storage, StorageError};
use crate::input::NumberType;
use crate::numbers;

#[derive(Clone, Debug)]
pub struct NewAnalogLink {
    pub source_raw: String,
    pub source_type: String,
    pub source_brand: Option<String>,
    pub target_raw: String,
    pub target_type: String,
    pub target_brand: Option<String>,
    pub relation_type: String,
    pub basis: String,
    pub observed_utc: i64,
}

#[derive(Clone, Debug)]
pub struct AnalogLink {
    pub id: [u8; 16],
    pub source_raw: String,
    pub source_normalized: String,
    pub source_type: String,
    pub source_brand: Option<String>,
    pub target_raw: String,
    pub target_normalized: String,
    pub target_type: String,
    pub target_brand: Option<String>,
    pub relation_type: String,
    pub observed_utc: i64,
    pub provenance: String,
    pub basis: String,
    pub conflict: bool,
}

pub fn create(storage: &Storage, mut input: NewAnalogLink) -> Result<[u8; 16], StorageError> {
    validate_type(&input.source_type)?;
    validate_type(&input.target_type)?;
    let source_normalized = normalize(&input.source_raw)?;
    let target_normalized = normalize(&input.target_raw)?;
    input.source_brand = clean_optional(input.source_brand)?;
    input.target_brand = clean_optional(input.target_brand)?;
    input.relation_type = if input.relation_type.trim().is_empty() {
        "UNKNOWN".to_string()
    } else {
        input.relation_type.trim().to_string()
    };
    if input.relation_type.chars().count() > 128
        || input.relation_type.chars().any(char::is_control)
    {
        return Err(error("ANALOG_RELATION_TYPE", "Недопустимый тип связи"));
    }
    input.basis = input.basis.trim().to_string();
    if input.basis.is_empty()
        || input.basis.chars().count() > 4096
        || input.basis.chars().any(char::is_control)
    {
        return Err(error(
            "ANALOG_BASIS",
            "Основание обязательно, без управляющих символов, до 4096 символов",
        ));
    }
    if source_normalized == target_normalized
        && input.source_type == input.target_type
        && input.source_brand == input.target_brand
    {
        return Err(error(
            "ANALOG_SELF_LINK",
            "Позиция не может быть аналогом самой себе",
        ));
    }
    let id = crate::db::new_uuid()?;
    let source_id = storage.manual_source_id()?;
    storage.transact(move |transaction| {
        transaction.execute(
            "INSERT INTO analog_links(id, source_raw, source_normalized, source_number_type, source_brand, target_raw, target_normalized, target_number_type, target_brand, direction, relation_type, source_id, relation_id, observed_utc, reversible, provenance, basis, normalization_version) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'FROM_TO', ?10, ?11, NULL, ?12, 0, 'OPERATOR', ?13, 'parts-number-v1')",
            params![
                id.as_slice(), input.source_raw, source_normalized, input.source_type,
                input.source_brand, input.target_raw, target_normalized, input.target_type,
                input.target_brand, input.relation_type, source_id.as_slice(), input.observed_utc,
                input.basis
            ],
        ).map_err(|value| StorageError::sqlite("ANALOG_INSERT", value))?;
        Ok(())
    })?;
    Ok(id)
}

pub fn list(storage: &Storage) -> Result<Vec<AnalogLink>, StorageError> {
    let mut statement = storage.reader().prepare(
        "SELECT id, source_raw, source_normalized, source_number_type, source_brand, target_raw, target_normalized, target_number_type, target_brand, relation_type, observed_utc, provenance, basis, EXISTS(SELECT 1 FROM analog_links other WHERE other.direction='FROM_TO' AND other.source_normalized=analog_links.source_normalized AND other.source_number_type=analog_links.source_number_type AND other.target_normalized=analog_links.target_normalized AND other.target_number_type=analog_links.target_number_type AND (other.relation_type<>analog_links.relation_type OR other.source_brand IS NOT analog_links.source_brand OR other.target_brand IS NOT analog_links.target_brand)) FROM analog_links WHERE provenance='OPERATOR' ORDER BY observed_utc DESC, id LIMIT 5001",
    ).map_err(|value| StorageError::sqlite("ANALOG_LIST", value))?;
    let rows = statement
        .query_map([], |row| {
            let id: Vec<u8> = row.get(0)?;
            Ok((
                id,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, String>(12)?,
                row.get::<_, bool>(13)?,
            ))
        })
        .map_err(|value| StorageError::sqlite("ANALOG_LIST", value))?;
    let mut result = Vec::new();
    for row in rows {
        let value = row.map_err(|value| StorageError::sqlite("ANALOG_LIST", value))?;
        let id: [u8; 16] = value
            .0
            .as_slice()
            .try_into()
            .map_err(|_| error("ANALOG_ID", "Некорректный UUID связи"))?;
        result.push(AnalogLink {
            id,
            source_raw: value.1,
            source_normalized: value.2,
            source_type: value.3,
            source_brand: value.4,
            target_raw: value.5,
            target_normalized: value.6,
            target_type: value.7,
            target_brand: value.8,
            relation_type: value.9,
            observed_utc: value.10,
            provenance: value.11,
            basis: value.12,
            conflict: value.13,
        });
        if result.len() > 5000 {
            return Err(error("ANALOG_LIST_LIMIT", "Превышен предел 5000 связей"));
        }
    }
    Ok(result)
}

pub fn operator_provenance(
    storage: &Storage,
    source_normalized: &str,
    source_type: NumberType,
    target_normalized: &str,
    target_type: &str,
    target_brand: Option<&str>,
) -> Result<String, StorageError> {
    let selected = source_type.filter();
    let mut statement = storage.reader().prepare(
        "SELECT hex(id), relation_type, basis, target_brand FROM analog_links WHERE provenance='OPERATOR' AND direction='FROM_TO' AND normalization_version='parts-number-v1' AND source_normalized=?1 AND (?2 IS NULL OR source_number_type=?2) AND target_normalized=?3 AND target_number_type=?4 ORDER BY observed_utc, id",
    ).map_err(|value| StorageError::sqlite("ANALOG_MANUAL_VALIDATE", value))?;
    let rows = statement
        .query_map(
            params![source_normalized, selected, target_normalized, target_type],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .map_err(|value| StorageError::sqlite("ANALOG_MANUAL_VALIDATE", value))?;
    let mut result = Vec::new();
    for row in rows {
        let (id, relation, basis, brand) =
            row.map_err(|value| StorageError::sqlite("ANALOG_MANUAL_VALIDATE", value))?;
        if target_brand.is_some() && brand.as_deref() != target_brand {
            continue;
        }
        result.push(format!("OPERATOR {id}; тип {relation}; основание: {basis}"));
    }
    if result.is_empty() {
        return Err(error(
            "DIRECT_ANALOG_LINK_REQUIRED",
            "Для DIRECT_ANALOG создайте подходящую направленную связь OPERATOR с основанием",
        ));
    }
    Ok(result.join(" | "))
}

pub fn local_stock_pairs(items: &[(&str, &str, &str)]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for left in 0..items.len() {
        for right in left + 1..items.len() {
            if items[left].0 != items[right].0
                && items[left].1 == items[right].1
                && items[left].2 == items[right].2
            {
                pairs.push((left, right));
            }
        }
    }
    pairs
}

fn validate_type(value: &str) -> Result<(), StorageError> {
    if NumberType::parse(value).is_none_or(|kind| kind == NumberType::Auto) {
        return Err(error(
            "ANALOG_NUMBER_TYPE",
            "Для связи нужен конкретный тип номера",
        ));
    }
    Ok(())
}

fn normalize(value: &str) -> Result<String, StorageError> {
    numbers::normalize(value).map_err(|message| error("ANALOG_NUMBER_INVALID", &message))
}

fn clean_optional(value: Option<String>) -> Result<Option<String>, StorageError> {
    let value = value.and_then(|value| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    });
    if value
        .as_ref()
        .is_some_and(|value| value.chars().count() > 256 || value.chars().any(char::is_control))
    {
        return Err(error("ANALOG_BRAND", "Недопустимый бренд"));
    }
    Ok(value)
}

fn error(code: &'static str, message: &str) -> StorageError {
    StorageError {
        code,
        message: message.to_string(),
    }
}
