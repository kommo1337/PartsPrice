use rusqlite::params;

use crate::db::{Storage, StorageError, utc_millis};

#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub from_utc: Option<i64>,
    pub to_utc: Option<i64>,
    pub client: Option<String>,
    pub state: Option<String>,
    pub normalized: Option<String>,
    pub supplier: Option<String>,
    pub page_size: i64,
}

impl Filter {
    pub fn validate(&mut self) -> Result<(), StorageError> {
        if self.page_size == 0 {
            self.page_size = 100;
        }
        if !matches!(self.page_size, 50 | 100 | 200) {
            return Err(StorageError::new(
                "HISTORY_PAGE_SIZE",
                "History page must contain 50, 100 or 200 headers",
            ));
        }
        if self
            .from_utc
            .zip(self.to_utc)
            .is_some_and(|(from, to)| from > to)
        {
            return Err(StorageError::new(
                "HISTORY_DATE_RANGE",
                "History date range is reversed",
            ));
        }
        if self
            .state
            .as_deref()
            .is_some_and(|state| crate::proposals::ProposalState::parse(state).is_none())
        {
            return Err(StorageError::new("HISTORY_STATE", "Unknown proposal state"));
        }
        for value in [&self.client, &self.normalized, &self.supplier] {
            if value
                .as_ref()
                .is_some_and(|value| value.len() > 256 || value.chars().any(char::is_control))
            {
                return Err(StorageError::new(
                    "HISTORY_FILTER_LIMIT",
                    "History filter is too long or contains controls",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub created_utc: i64,
    pub id: [u8; 16],
}

#[derive(Clone, Debug)]
pub struct Header {
    pub id: [u8; 16],
    pub active_version_id: Option<[u8; 16]>,
    pub number: String,
    pub state: String,
    pub created_utc: i64,
    pub updated_utc: i64,
    pub client_name: Option<String>,
    pub version_number: Option<i64>,
    pub total_kop: Option<i64>,
    pub selected_groups: Option<i64>,
    pub group_count: Option<i64>,
}

pub struct Page {
    pub rows: Vec<Header>,
    pub next: Option<Cursor>,
}

fn id(bytes: Vec<u8>) -> Result<[u8; 16], StorageError> {
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| StorageError::new("HISTORY_UUID", "Invalid proposal UUID"))
}

pub fn page(
    storage: &Storage,
    mut filter: Filter,
    cursor: Option<Cursor>,
) -> Result<Page, StorageError> {
    filter.validate()?;
    let limit = filter.page_size + 1;
    let cursor_id = cursor.map(|value| value.id.to_vec());
    let cursor_created = cursor.map(|value| value.created_utc);
    let mut sql = String::from(
        "SELECT p.id, p.active_version_id, p.proposal_number, p.state, p.created_utc, p.updated_utc, p.client_name, v.version_number, v.total_kop, v.selected_groups, v.group_count FROM proposals p",
    );
    if filter.normalized.is_some() {
        sql.push_str(" JOIN (SELECT p2.id AS id FROM proposal_groups g JOIN proposals p2 ON p2.active_version_id=g.version_id WHERE g.normalized=?5 GROUP BY p2.id) nf ON nf.id=p.id");
    }
    if filter.supplier.is_some() {
        sql.push_str(" JOIN (SELECT v2.proposal_id AS id FROM proposal_lines l JOIN proposal_groups g ON g.id=l.group_id JOIN proposal_versions v2 ON v2.id=g.version_id WHERE l.supplier=?6 GROUP BY v2.proposal_id) sf ON sf.id=p.id");
    }
    sql.push_str(" LEFT JOIN proposal_versions v ON v.id=p.active_version_id WHERE (?1 IS NULL OR p.created_utc>=?1) AND (?2 IS NULL OR p.created_utc<?2) AND (?3 IS NULL OR p.client_name=?3) AND (?4 IS NULL OR p.state=?4) AND (?5 IS NULL OR ?5 IS NOT NULL) AND (?6 IS NULL OR ?6 IS NOT NULL) AND (?7 IS NULL OR p.created_utc<?7 OR (p.created_utc=?7 AND p.id<?8)) ORDER BY p.created_utc DESC, p.id DESC LIMIT ?9");
    let mut statement = storage
        .reader()
        .prepare(&sql)
        .map_err(|error| StorageError::sqlite("HISTORY_PAGE", error))?;
    let rows = statement
        .query_map(
            params![
                filter.from_utc,
                filter.to_utc,
                filter.client,
                filter.state,
                filter.normalized,
                filter.supplier,
                cursor_created,
                cursor_id,
                limit,
            ],
            |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, Option<Vec<u8>>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                    row.get::<_, Option<i64>>(9)?,
                    row.get::<_, Option<i64>>(10)?,
                ))
            },
        )
        .map_err(|error| StorageError::sqlite("HISTORY_PAGE", error))?;
    let mut result = Vec::new();
    for row in rows {
        let row = row.map_err(|error| StorageError::sqlite("HISTORY_PAGE", error))?;
        result.push(Header {
            id: id(row.0)?,
            active_version_id: row.1.map(id).transpose()?,
            number: row.2,
            state: row.3,
            created_utc: row.4,
            updated_utc: row.5,
            client_name: row.6,
            version_number: row.7,
            total_kop: row.8,
            selected_groups: row.9,
            group_count: row.10,
        });
    }
    let has_more = result.len() as i64 > filter.page_size;
    if has_more {
        result.pop();
    }
    let next = if has_more {
        result.last().map(|row| Cursor {
            created_utc: row.created_utc,
            id: row.id,
        })
    } else {
        None
    };
    Ok(Page { rows: result, next })
}

pub fn delete(
    storage: &Storage,
    proposal_id: [u8; 16],
    confirmed: bool,
) -> Result<(), StorageError> {
    if !confirmed {
        return Err(StorageError::new(
            "HISTORY_DELETE_CONFIRM",
            "Explicit confirmation is required",
        ));
    }
    let now = utc_millis()?;
    storage.transact(move |transaction| {
        let orders: i64 = transaction.query_row(
            "SELECT count(*) FROM supplier_orders o JOIN proposal_versions v ON v.id=o.source_version_id WHERE v.proposal_id=?1",
            [proposal_id.as_slice()],
            |row| row.get(0),
        ).map_err(|error| StorageError::sqlite("HISTORY_DELETE_ORDERS", error))?;
        if orders != 0 {
            return Err(StorageError::new("HISTORY_DELETE_ORDERS", "A proposal with supplier orders cannot be deleted"));
        }
        transaction.execute("INSERT INTO history_deletions(proposal_id, created_utc) VALUES(?1, ?2)", params![proposal_id.as_slice(), now])
            .map_err(|error| StorageError::sqlite("HISTORY_DELETE_AUTH", error))?;
        let result = (|| {
            transaction.execute("DELETE FROM drafts WHERE proposal_id=?1", [proposal_id.as_slice()])?;
            transaction.execute("DELETE FROM proposal_events WHERE proposal_id=?1", [proposal_id.as_slice()])?;
            transaction.execute("DELETE FROM export_records WHERE version_id IN (SELECT id FROM proposal_versions WHERE proposal_id=?1)", [proposal_id.as_slice()])?;
            transaction.execute("DELETE FROM proposal_lines WHERE group_id IN (SELECT g.id FROM proposal_groups g JOIN proposal_versions v ON v.id=g.version_id WHERE v.proposal_id=?1)", [proposal_id.as_slice()])?;
            transaction.execute("DELETE FROM proposal_groups WHERE version_id IN (SELECT id FROM proposal_versions WHERE proposal_id=?1)", [proposal_id.as_slice()])?;
            transaction.execute("UPDATE proposals SET active_version_id=NULL WHERE id=?1", [proposal_id.as_slice()])?;
            transaction.execute("DELETE FROM proposal_versions WHERE proposal_id=?1", [proposal_id.as_slice()])?;
            let changed = transaction.execute("DELETE FROM proposals WHERE id=?1", [proposal_id.as_slice()])?;
            if changed != 1 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            Ok(())
        })();
        let auth = transaction.execute("DELETE FROM history_deletions WHERE proposal_id=?1", [proposal_id.as_slice()]);
        result.and(auth.map(|_| ())).map_err(|error| StorageError::sqlite("HISTORY_DELETE", error))?;
        Ok(())
    })
}

pub const BACKUP_BOUNDARY: &str = "Backup содержит только partsprice.db: настройки, историю и DPAPI-ciphertext. sklad.db, внешние PDF/текст и logs/errors*.log в него не входят; восстановление не возвращает эти файлы.";
