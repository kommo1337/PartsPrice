use std::collections::HashMap;

use rusqlite::{Transaction, params};

use crate::db::{DiagnosticLog, LogEvent, Storage, StorageError, new_uuid, utc_millis};
use crate::offers::{
    DeliveryUnit, Group, Offer, PriceBasis, PriceOrigin, SourceType, StockIssueState,
};
use crate::pricing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalState {
    Draft,
    Issued,
    OptionSelected,
    PartiallyOrdered,
    Ordered,
    Closed,
    Cancelled,
}

impl ProposalState {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "DRAFT" => Some(Self::Draft),
            "ISSUED" => Some(Self::Issued),
            "OPTION_SELECTED" => Some(Self::OptionSelected),
            "PARTIALLY_ORDERED" => Some(Self::PartiallyOrdered),
            "ORDERED" => Some(Self::Ordered),
            "CLOSED" => Some(Self::Closed),
            "CANCELLED" => Some(Self::Cancelled),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "DRAFT",
            Self::Issued => "ISSUED",
            Self::OptionSelected => "OPTION_SELECTED",
            Self::PartiallyOrdered => "PARTIALLY_ORDERED",
            Self::Ordered => "ORDERED",
            Self::Closed => "CLOSED",
            Self::Cancelled => "CANCELLED",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Draft {
    pub proposal_id: Option<[u8; 16]>,
    pub version_id: Option<[u8; 16]>,
    pub proposal_number: String,
    pub version_number: i64,
    pub client_name: Option<String>,
    pub client_contact: Option<String>,
    pub comment: Option<String>,
    pub validity_hours: i64,
    pub groups: Vec<Group>,
    pub offers: Vec<Offer>,
}

impl Draft {
    pub fn new(groups: Vec<Group>, offers: Vec<Offer>) -> Self {
        Self {
            proposal_id: None,
            version_id: None,
            proposal_number: String::new(),
            version_number: 1,
            client_name: None,
            client_contact: None,
            comment: None,
            validity_hours: 24,
            groups,
            offers,
        }
    }

    pub fn is_issued(&self, storage: &Storage) -> Result<bool, StorageError> {
        let Some(id) = self.version_id else {
            return Ok(false);
        };
        let issued: Option<i64> = storage
            .reader()
            .query_row(
                "SELECT issued_utc FROM proposal_versions WHERE id=?1",
                [id.as_slice()],
                |row| row.get(0),
            )
            .map_err(|error| StorageError::sqlite("PROPOSAL_VERSION_STATE", error))?;
        Ok(issued.is_some())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub total_kop: i64,
    pub selected_groups: usize,
    pub group_count: usize,
    pub warning: Option<String>,
}

pub fn summary(draft: &Draft) -> Result<Summary, String> {
    let mut primary_counts = HashMap::<[u8; 16], usize>::new();
    for offer in &draft.offers {
        if offer.primary {
            *primary_counts.entry(offer.group_id).or_default() += 1;
        }
    }
    if primary_counts.values().any(|count| *count > 1) {
        return Err("PRIMARY_NOT_UNIQUE".to_string());
    }
    let (total_kop, selected_groups) = pricing::checked_total(draft.offers.iter())?;
    let group_count = draft.groups.len();
    let warning = (selected_groups < group_count).then(|| {
        format!("Выбрано {selected_groups} из {group_count}; итог не является полной стоимостью всех запрошенных запчастей")
    });
    Ok(Summary {
        total_kop,
        selected_groups,
        group_count,
        warning,
    })
}

pub fn save(storage: &Storage, draft: &mut Draft) -> Result<(), StorageError> {
    if !(1..=720).contains(&draft.validity_hours) {
        return Err(error(
            "VALIDITY_RANGE",
            "Срок действия — от 1 часа до 30 суток",
        ));
    }
    validate_group_owners(draft).map_err(|message| error("PROPOSAL_GROUPS", &message))?;
    let totals = summary(draft).map_err(|message| error("PROPOSAL_TOTAL", &message))?;
    let new_proposal = draft.proposal_id.is_none();
    let proposal_id = match draft.proposal_id {
        Some(id) => id,
        None => new_uuid()?,
    };
    let version_id = match draft.version_id {
        Some(id) => id,
        None => new_uuid()?,
    };
    if !new_proposal && draft.version_id.is_none() {
        return Err(error(
            "PROPOSAL_VERSION_MISSING",
            "Отсутствует версия предложения",
        ));
    }
    if draft.version_id.is_some() && draft.is_issued(storage)? {
        return Err(error(
            "ISSUED_IMMUTABLE",
            "Создайте следующую версию для редактирования",
        ));
    }
    let created = utc_millis()?;
    let number = if draft.proposal_number.is_empty() {
        format!("PP-{created}-{}", &crate::sha256::hex(&proposal_id)[..8])
    } else {
        draft.proposal_number.clone()
    };
    let version_number = draft.version_number;
    let snapshot = draft.clone();
    let snapshot_json = commercial_snapshot(&snapshot, &totals);
    let saved_number = number.clone();
    storage.transact(move |transaction| {
        if new_proposal {
            transaction.execute(
                "INSERT INTO proposals(id, proposal_number, active_version_id, state, created_utc, updated_utc, client_name, client_contact, comment) VALUES(?1, ?2, NULL, 'DRAFT', ?3, ?3, ?4, ?5, ?6)",
                params![proposal_id.as_slice(), saved_number, created, snapshot.client_name, snapshot.client_contact, snapshot.comment],
            ).map_err(|value| StorageError::sqlite("PROPOSAL_CREATE", value))?;
            transaction.execute(
                "INSERT INTO proposal_versions(id, proposal_id, version_number, commercial_snapshot_json, contact_name, contact_value, validity_hours, comment, total_kop, selected_groups, group_count, incomplete_warning) VALUES(?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![version_id.as_slice(), proposal_id.as_slice(), snapshot_json, snapshot.client_name, snapshot.client_contact, snapshot.validity_hours, snapshot.comment, totals.total_kop, totals.selected_groups as i64, totals.group_count as i64, totals.warning],
            ).map_err(|value| StorageError::sqlite("PROPOSAL_VERSION_CREATE", value))?;
        } else {
            let issued: Option<i64> = transaction.query_row(
                "SELECT issued_utc FROM proposal_versions WHERE id=?1 AND proposal_id=?2 AND version_number=?3",
                params![version_id.as_slice(), proposal_id.as_slice(), version_number],
                |row| row.get(0),
            ).map_err(|value| StorageError::sqlite("PROPOSAL_VERSION_UPDATE", value))?;
            if issued.is_some() {
                return Err(error("ISSUED_IMMUTABLE", "Выданная версия неизменяема"));
            }
            transaction.execute(
                "DELETE FROM proposal_lines WHERE group_id IN (SELECT id FROM proposal_groups WHERE version_id=?1)",
                [version_id.as_slice()],
            ).map_err(|value| StorageError::sqlite("PROPOSAL_DRAFT_REPLACE", value))?;
            transaction.execute(
                "DELETE FROM proposal_groups WHERE version_id=?1",
                [version_id.as_slice()],
            ).map_err(|value| StorageError::sqlite("PROPOSAL_DRAFT_REPLACE", value))?;
            transaction.execute(
                "UPDATE proposal_versions SET commercial_snapshot_json=?2, contact_name=?3, contact_value=?4, validity_hours=?5, comment=?6, total_kop=?7, selected_groups=?8, group_count=?9, incomplete_warning=?10 WHERE id=?1 AND issued_utc IS NULL",
                params![version_id.as_slice(), snapshot_json, snapshot.client_name, snapshot.client_contact, snapshot.validity_hours, snapshot.comment, totals.total_kop, totals.selected_groups as i64, totals.group_count as i64, totals.warning],
            ).map_err(|value| StorageError::sqlite("PROPOSAL_VERSION_UPDATE", value))?;
            transaction.execute(
                "UPDATE proposals SET updated_utc=?2 WHERE id=?1",
                params![proposal_id.as_slice(), created],
            ).map_err(|value| StorageError::sqlite("PROPOSAL_UPDATE", value))?;
        }
        write_groups(transaction, version_id, &snapshot.groups, &snapshot.offers)?;
        Ok(())
    })?;
    draft.proposal_id = Some(proposal_id);
    draft.version_id = Some(version_id);
    draft.proposal_number = number;
    Ok(())
}

pub fn create_next_version(storage: &Storage, draft: &Draft) -> Result<Draft, StorageError> {
    let proposal_id = draft
        .proposal_id
        .ok_or_else(|| error("PROPOSAL_MISSING", "Сначала сохраните предложение"))?;
    let active_id = draft
        .version_id
        .ok_or_else(|| error("VERSION_MISSING", "Нет активной версии"))?;
    let (issued, state, active): (Option<i64>, String, Vec<u8>) = storage.reader().query_row(
        "SELECT v.issued_utc, p.state, p.active_version_id FROM proposal_versions v JOIN proposals p ON p.id=v.proposal_id WHERE v.id=?1 AND p.id=?2",
        params![active_id.as_slice(), proposal_id.as_slice()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).map_err(|value| StorageError::sqlite("PROPOSAL_NEXT_VERSION", value))?;
    if issued.is_none() || active != active_id || state != ProposalState::Issued.as_str() {
        return Err(error(
            "NEXT_VERSION_NOT_ALLOWED",
            "Новая версия создаётся из активной выданной версии в состоянии ISSUED",
        ));
    }
    let mut next = draft.clone();
    next.version_id = Some(new_uuid()?);
    next.version_number = next
        .version_number
        .checked_add(1)
        .ok_or_else(|| error("VERSION_OVERFLOW", "Переполнение номера версии"))?;
    let included: Vec<_> = draft
        .offers
        .iter()
        .map(|offer| (offer.in_proposal || offer.primary, offer.primary))
        .collect();
    for (offer, (included, primary)) in next.offers.iter_mut().zip(included) {
        offer.id = new_uuid()?;
        offer.primary = primary;
        offer.in_proposal = included;
    }
    for group in &mut next.groups {
        group.stock_issue_state = StockIssueState::None;
    }
    let totals = summary(&next).map_err(|message| error("PROPOSAL_TOTAL", &message))?;
    let snapshot_json = commercial_snapshot(&next, &totals);
    let stored = next.clone();
    storage.transact(move |transaction| {
        let maximum: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(version_number), 0) FROM proposal_versions WHERE proposal_id=?1",
            [proposal_id.as_slice()],
            |row| row.get(0),
        ).map_err(|value| StorageError::sqlite("PROPOSAL_NEXT_VERSION", value))?;
        if maximum + 1 != stored.version_number {
            return Err(error("VERSION_SEQUENCE", "Нарушена последовательность версий"));
        }
        transaction.execute(
            "INSERT INTO proposal_versions(id, proposal_id, version_number, commercial_snapshot_json, contact_name, contact_value, validity_hours, comment, total_kop, selected_groups, group_count, incomplete_warning) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![stored.version_id.as_ref().map(|id| id.as_slice()), proposal_id.as_slice(), stored.version_number, snapshot_json, stored.client_name, stored.client_contact, stored.validity_hours, stored.comment, totals.total_kop, totals.selected_groups as i64, totals.group_count as i64, totals.warning],
        ).map_err(|value| StorageError::sqlite("PROPOSAL_NEXT_VERSION", value))?;
        write_groups(transaction, stored.version_id.unwrap_or_default(), &stored.groups, &stored.offers)?;
        transaction.execute("UPDATE proposals SET updated_utc=?2 WHERE id=?1", params![proposal_id.as_slice(), utc_millis()?])
            .map_err(|value| StorageError::sqlite("PROPOSAL_NEXT_VERSION", value))?;
        Ok(())
    })?;
    Ok(next)
}

pub fn issue(
    storage: &Storage,
    draft: &mut Draft,
    zero_sale_confirmed: bool,
) -> Result<Summary, StorageError> {
    save(storage, draft)?;
    let totals = validate_issue(draft, zero_sale_confirmed)
        .map_err(|message| error("ISSUE_VALIDATION", &message))?;
    let proposal_id = draft.proposal_id.unwrap_or_default();
    let version_id = draft.version_id.unwrap_or_default();
    let issued = utc_millis()?;
    let valid_until =
        i64::try_from(i128::from(issued) + i128::from(draft.validity_hours) * 3_600_000)
            .map_err(|_| error("VALIDITY_RANGE", "Срок действия вне UTC milliseconds"))?;
    let snapshot_json = commercial_snapshot(draft, &totals);
    let snapshot = draft.clone();
    let totals_result = totals.clone();
    storage.transact(move |transaction| {
        let (previous, state): (Option<Vec<u8>>, String) = transaction.query_row(
            "SELECT active_version_id, state FROM proposals WHERE id=?1",
            [proposal_id.as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(|value| StorageError::sqlite("PROPOSAL_ISSUE", value))?;
        if previous.is_none() && state != "DRAFT" || previous.is_some() && state != "ISSUED" {
            return Err(error("PROPOSAL_STATE", "Выдача из текущего состояния запрещена"));
        }
        let changed = transaction.execute(
            "UPDATE proposal_groups SET stock_issue_state='PENDING' WHERE version_id=?1 AND stock_flag=1",
            [version_id.as_slice()],
        ).map_err(|value| StorageError::sqlite("PROPOSAL_STOCK_PENDING", value))?;
        if changed == 0 && snapshot.offers.iter().any(|offer| offer.primary && offer.source_type == SourceType::OwnStock) {
            return Err(error("PROPOSAL_STOCK_PENDING", "Складская группа не найдена"));
        }
        let changed = transaction.execute(
            "UPDATE proposal_versions SET issued_utc=?2, valid_until_utc=?3, commercial_snapshot_json=?4, total_kop=?5, selected_groups=?6, group_count=?7, incomplete_warning=?8 WHERE id=?1 AND issued_utc IS NULL",
            params![version_id.as_slice(), issued, valid_until, snapshot_json, totals.total_kop, totals.selected_groups as i64, totals.group_count as i64, totals.warning],
        ).map_err(|value| StorageError::sqlite("PROPOSAL_ISSUE_VERSION", value))?;
        if changed != 1 {
            return Err(error("PROPOSAL_ISSUE_VERSION", "Версия уже выдана или отсутствует"));
        }
        if let Some(previous) = previous {
            let changed = transaction.execute(
                "UPDATE proposal_versions SET superseded_by=?2 WHERE id=?1 AND issued_utc IS NOT NULL AND superseded_by IS NULL",
                params![previous.as_slice(), version_id.as_slice()],
            ).map_err(|value| StorageError::sqlite("PROPOSAL_SUPERSEDE", value))?;
            if changed != 1 {
                return Err(error("PROPOSAL_SUPERSEDE", "Прежняя активная версия не может быть заменена"));
            }
        }
        transaction.execute(
            "UPDATE proposals SET active_version_id=?2, state='ISSUED', updated_utc=?3, client_name=?4, client_contact=?5, valid_until_utc=?6, comment=?7 WHERE id=?1",
            params![proposal_id.as_slice(), version_id.as_slice(), issued, snapshot.client_name, snapshot.client_contact, valid_until, snapshot.comment],
        ).map_err(|value| StorageError::sqlite("PROPOSAL_ISSUE_ACTIVATE", value))?;
        Ok(())
    })?;
    Ok(totals_result)
}

fn validate_issue(draft: &Draft, zero_sale_confirmed: bool) -> Result<Summary, String> {
    let totals = summary(draft)?;
    if totals.group_count == 0 || totals.selected_groups == 0 {
        return Err("Нужны хотя бы одна группа и один основной вариант".to_string());
    }
    for offer in draft.offers.iter().filter(|offer| offer.primary) {
        let group = draft
            .groups
            .iter()
            .find(|group| group.id == offer.group_id)
            .ok_or_else(|| "Основной вариант вне исходной группы".to_string())?;
        if offer.basis == PriceBasis::Unknown
            || offer.price_origin == PriceOrigin::None
            || offer.sale_price_kop.is_none()
            || offer.currency != "RUB"
            || offer.duplicate_conflict
        {
            return Err("Основной вариант имеет неизвестную/невалидную цену или basis".to_string());
        }
        let plan = pricing::quantity_plan(offer, group.requested_qty)?;
        if !offer.quantity_confirmed
            || offer.order_qty != plan.order_qty
            || offer.actual_items != plan.actual_items
            || plan.shortage.is_some() && !offer.partial_confirmed
        {
            return Err("Подтвердите количество, коррекцию и частичное предложение".to_string());
        }
        if offer.sale_price_kop == Some(0)
            && (offer.source_type != SourceType::OwnStock
                || offer.price_origin != PriceOrigin::Manual
                || offer.purchase_kop.is_some()
                || !zero_sale_confirmed)
        {
            return Err("Нулевая продажная цена допустима только как явная ручная цена склада с подтверждением документа".to_string());
        }
        pricing::line_total(offer)?;
    }
    Ok(totals)
}

pub fn transition(
    storage: &Storage,
    proposal_id: [u8; 16],
    target: ProposalState,
) -> Result<(), StorageError> {
    let current_text: String = match storage.reader().query_row(
        "SELECT state FROM proposals WHERE id=?1",
        [proposal_id.as_slice()],
        |row| row.get(0),
    ) {
        Ok(value) => value,
        Err(value) => return Err(StorageError::sqlite("PROPOSAL_STATE_READ", value)),
    };
    let current = ProposalState::parse(&current_text)
        .ok_or_else(|| error("PROPOSAL_STATE", "Неизвестное состояние"))?;
    let allowed = matches!(
        (current, target),
        (
            ProposalState::Draft,
            ProposalState::Issued | ProposalState::Cancelled
        ) | (
            ProposalState::Issued,
            ProposalState::OptionSelected | ProposalState::Closed | ProposalState::Cancelled
        ) | (
            ProposalState::OptionSelected,
            ProposalState::PartiallyOrdered
                | ProposalState::Ordered
                | ProposalState::Closed
                | ProposalState::Cancelled
        ) | (
            ProposalState::PartiallyOrdered,
            ProposalState::Ordered | ProposalState::Closed | ProposalState::Cancelled
        ) | (ProposalState::Ordered, ProposalState::Closed)
    );
    if !allowed {
        let result = Err(error(
            "PROPOSAL_TRANSITION_REJECTED",
            &format!("Переход {current_text} → {} запрещён", target.as_str()),
        ));
        if let Ok(mut log) = DiagnosticLog::open(&storage.directory) {
            let _ = log.append(LogEvent::ProposalTransitionRejected);
        }
        return result;
    }
    if target == ProposalState::Closed {
        let pending: i64 = storage.reader().query_row(
            "SELECT count(*) FROM proposal_groups g JOIN proposals p ON p.active_version_id=g.version_id WHERE p.id=?1 AND g.stock_flag=1 AND g.stock_issue_state<>'ISSUED_BY_OPERATOR'",
            [proposal_id.as_slice()],
            |row| row.get(0),
        ).map_err(|value| StorageError::sqlite("PROPOSAL_CLOSE_STOCK", value))?;
        if pending != 0 {
            return Err(error(
                "PROPOSAL_STOCK_WORK_PENDING",
                "Сначала явно отметьте выдачу всех основных складских групп",
            ));
        }
    }
    let now = utc_millis()?;
    storage.transact(move |transaction| {
        let changed = transaction
            .execute(
                "UPDATE proposals SET state=?2, updated_utc=?3 WHERE id=?1 AND state=?4",
                params![proposal_id.as_slice(), target.as_str(), now, current_text],
            )
            .map_err(|value| StorageError::sqlite("PROPOSAL_TRANSITION", value))?;
        if changed != 1 {
            return Err(error(
                "PROPOSAL_TRANSITION_CONFLICT",
                "Состояние изменилось; переход не применён",
            ));
        }
        Ok(())
    })
}

pub fn mark_stock_issued(
    storage: &Storage,
    proposal_id: [u8; 16],
    group_id: [u8; 16],
) -> Result<(), StorageError> {
    storage.transact(move |transaction| {
        let changed = transaction.execute(
            "UPDATE proposal_groups SET stock_issue_state='ISSUED_BY_OPERATOR' WHERE request_group_id=?2 AND stock_flag=1 AND stock_issue_state='PENDING' AND version_id IN (SELECT active_version_id FROM proposals WHERE id=?1 AND state IN ('ISSUED','OPTION_SELECTED'))",
            params![proposal_id.as_slice(), group_id.as_slice()],
        ).map_err(|value| StorageError::sqlite("STOCK_ISSUE_MARK", value))?;
        if changed != 1 {
            return Err(error("STOCK_ISSUE_MARK", "Складская группа не ожидает выдачи; остаток не изменён"));
        }
        transaction.execute("UPDATE proposals SET updated_utc=?2 WHERE id=?1", params![proposal_id.as_slice(), utc_millis()?])
            .map_err(|value| StorageError::sqlite("STOCK_ISSUE_MARK", value))?;
        Ok(())
    })
}

#[derive(Clone, Debug)]
pub struct VersionView {
    pub id: [u8; 16],
    pub version_number: i64,
    pub issued_utc: Option<i64>,
    pub superseded_by: Option<[u8; 16]>,
    pub active: bool,
    pub valid_until_utc: Option<i64>,
    pub total_kop: i64,
    pub selected_groups: i64,
    pub group_count: i64,
    pub expired: bool,
}

pub fn is_expired(valid_until_utc: Option<i64>, now_utc: i64) -> bool {
    valid_until_utc.is_some_and(|until| until <= now_utc)
}

pub fn versions(
    storage: &Storage,
    proposal_id: [u8; 16],
) -> Result<Vec<VersionView>, StorageError> {
    let now = utc_millis()?;
    let mut statement = storage.reader().prepare(
        "SELECT v.id, v.version_number, v.issued_utc, v.superseded_by, p.active_version_id=v.id, v.valid_until_utc, v.total_kop, v.selected_groups, v.group_count FROM proposal_versions v JOIN proposals p ON p.id=v.proposal_id WHERE p.id=?1 ORDER BY v.version_number",
    ).map_err(|value| StorageError::sqlite("PROPOSAL_VERSIONS", value))?;
    let rows = statement
        .query_map([proposal_id.as_slice()], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<Vec<u8>>>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, Option<i64>>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, i64>(8)?,
            ))
        })
        .map_err(|value| StorageError::sqlite("PROPOSAL_VERSIONS", value))?;
    let mut result = Vec::new();
    for row in rows {
        let value = row.map_err(|value| StorageError::sqlite("PROPOSAL_VERSIONS", value))?;
        result.push(VersionView {
            id: value
                .0
                .as_slice()
                .try_into()
                .map_err(|_| error("VERSION_ID", "Неверный UUID"))?,
            version_number: value.1,
            issued_utc: value.2,
            superseded_by: value
                .3
                .as_deref()
                .map(TryInto::try_into)
                .transpose()
                .map_err(|_| error("VERSION_ID", "Неверный UUID superseded_by"))?,
            active: value.4,
            valid_until_utc: value.5,
            total_kop: value.6,
            selected_groups: value.7,
            group_count: value.8,
            expired: is_expired(value.5, now),
        });
    }
    Ok(result)
}

pub fn state(storage: &Storage, proposal_id: [u8; 16]) -> Result<ProposalState, StorageError> {
    let value: String = storage
        .reader()
        .query_row(
            "SELECT state FROM proposals WHERE id=?1",
            [proposal_id.as_slice()],
            |row| row.get(0),
        )
        .map_err(|value| StorageError::sqlite("PROPOSAL_STATE_READ", value))?;
    ProposalState::parse(&value).ok_or_else(|| error("PROPOSAL_STATE", "Неизвестное состояние"))
}

fn validate_group_owners(draft: &Draft) -> Result<(), String> {
    let mut ids = HashMap::new();
    for group in &draft.groups {
        if ids.insert(group.id, ()).is_some() || !(1..=9_999).contains(&group.requested_qty) {
            return Err("Дубликат группы или недопустимое количество".to_string());
        }
    }
    if draft
        .offers
        .iter()
        .any(|offer| !ids.contains_key(&offer.group_id))
    {
        return Err("Предложение ссылается на отсутствующую группу".to_string());
    }
    Ok(())
}

fn write_groups(
    transaction: &Transaction,
    version_id: [u8; 16],
    groups: &[Group],
    offers: &[Offer],
) -> Result<(), StorageError> {
    let mut row_ids = HashMap::new();
    let group_by_id: HashMap<_, _> = groups.iter().map(|group| (group.id, group)).collect();
    for group in groups {
        let row_id = new_uuid()?;
        let stock = offers.iter().any(|offer| {
            offer.group_id == group.id && offer.primary && offer.source_type == SourceType::OwnStock
        });
        transaction.execute(
            "INSERT INTO proposal_groups(id, version_id, request_group_id, raw, normalized, requested_qty, stock_flag, stock_issue_state) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, 'NONE')",
            params![row_id.as_slice(), version_id.as_slice(), group.id.as_slice(), group.raw, group.normalized, group.requested_qty, stock],
        ).map_err(|value| StorageError::sqlite("PROPOSAL_GROUP_WRITE", value))?;
        row_ids.insert(group.id, row_id);
    }
    for offer in offers
        .iter()
        .filter(|offer| offer.in_proposal || offer.primary)
    {
        let group = group_by_id
            .get(&offer.group_id)
            .ok_or_else(|| error("PROPOSAL_LINE_GROUP", "Группа строки отсутствует"))?;
        let row_id = row_ids
            .get(&offer.group_id)
            .ok_or_else(|| error("PROPOSAL_LINE_GROUP", "ID группы строки отсутствует"))?;
        let total = if offer.sale_price_kop.is_some() && offer.order_qty > 0 {
            Some(
                pricing::line_total(offer)
                    .map_err(|message| error("PROPOSAL_LINE_TOTAL", &message))?,
            )
        } else {
            None
        };
        let missing = missing_fields(offer);
        let purchase = format!(
            "{{\"purchase_kop\":{},\"currency\":\"{}\"}}",
            offer
                .purchase_kop
                .map_or_else(|| "null".to_string(), |value| value.to_string()),
            offer.currency
        );
        transaction.execute(
            "INSERT INTO proposal_lines(id, group_id, is_primary, is_alternative, requested_qty, offered_qty, order_qty, actual_items, order_unit, package_item_qty, price_kop, total_kop, currency, price_basis, price_origin, delivery_unit, delivery_min, delivery_max, delivery_raw, incomplete, search_id, request_group_id, source_id, source_type, supplier, warehouse, supplier_offer_id, external_url, warehouse_id, requested_raw, requested_normalized, requested_type, search_mode, brand, offered_raw, offered_normalized, offered_type, name, match_type, availability_status, exact_qty, lower_bound_qty, availability_raw, minimum_order_qty, order_step_qty, step_semantics, maximum_qty, observed_utc, expires_utc, observed_raw, provenance, analog_provenance, missing_fields_json, diagnostic, purchase_snapshot_json, rule_snapshot_json, source_attempt_id, duplicate_count, duplicate_conflict, quantity_confirmed, partial_confirmed, comment) VALUES(:id, :group_id, :primary, :alternative, :requested, :offered, :ordered, :actual, :unit, :package, :price, :total, :currency, :basis, :origin, :delivery_unit, :delivery_min, :delivery_max, :delivery_raw, :incomplete, :search, :request_group, :source_id, :source_type, :supplier, :warehouse, :offer_id, :url, :warehouse_id, :requested_raw, :requested_normalized, :requested_type, :search_mode, :brand, :offered_raw, :offered_normalized, :offered_type, :name, :match_type, :availability, :exact, :lower, :availability_raw, :moq, :step, :step_semantics, :maximum, :observed, :expires, :observed_raw, :provenance, :analog, :missing, :diagnostic, :purchase, :rule, :attempt, :duplicates, :conflict, :quantity_confirmed, :partial_confirmed, :comment)",
            rusqlite::named_params!{
                ":id": offer.id.as_slice(), ":group_id": row_id.as_slice(), ":primary": offer.primary,
                ":alternative": !offer.primary, ":requested": group.requested_qty, ":offered": offer.offered_qty,
                ":ordered": offer.order_qty, ":actual": offer.actual_items, ":unit": offer.basis.order_unit(),
                ":package": offer.package_item_qty, ":price": offer.sale_price_kop, ":total": total,
                ":currency": offer.currency.as_str(), ":basis": offer.basis.as_str(), ":origin": offer.price_origin.as_str(),
                ":delivery_unit": offer.delivery.unit.as_str(), ":delivery_min": offer.delivery.min,
                ":delivery_max": offer.delivery.max, ":delivery_raw": offer.delivery.raw.as_deref(),
                ":incomplete": offer.delivery.incomplete, ":search": offer.search_id.as_ref().map(|id| id.as_slice()),
                ":request_group": offer.group_id.as_slice(), ":source_id": offer.source_id.as_ref().map(|id| id.as_slice()),
                ":source_type": offer.source_type.as_str(), ":supplier": offer.supplier.as_str(),
                ":warehouse": offer.warehouse.as_deref(), ":offer_id": offer.supplier_offer_id.as_deref(),
                ":url": offer.external_url.as_deref(), ":warehouse_id": offer.warehouse_id.as_deref(),
                ":requested_raw": group.raw.as_str(), ":requested_normalized": group.normalized.as_str(),
                ":requested_type": group.selected_type.as_str(),
                ":search_mode": if offer.source_type == SourceType::Manual { "MANUAL" } else { "LOCAL" },
                ":brand": offer.brand.as_deref(), ":offered_raw": offer.offered_raw.as_str(),
                ":offered_normalized": offer.offered_normalized.as_str(), ":offered_type": offer.offered_type.as_str(),
                ":name": offer.name.as_str(), ":match_type": offer.match_type.as_str(),
                ":availability": offer.availability.status.as_str(), ":exact": offer.availability.exact,
                ":lower": offer.availability.lower_bound, ":availability_raw": offer.availability.raw.as_deref(),
                ":moq": offer.minimum_order_qty, ":step": offer.order_step_qty,
                ":step_semantics": if offer.default_step_semantics { "DEFAULT" } else { "UNKNOWN" },
                ":maximum": offer.maximum_qty, ":observed": offer.observed_utc, ":expires": offer.expires_utc,
                ":observed_raw": offer.observed_raw.as_deref(), ":provenance": offer.source_type.provenance(),
                ":analog": offer.analog_provenance.as_deref(), ":missing": missing,
                ":diagnostic": offer.diagnostic.as_deref(), ":purchase": purchase,
                ":rule": offer.rule_snapshot_json.as_str(), ":attempt": offer.source_attempt_id.as_slice(),
                ":duplicates": i64::from(offer.duplicate_count), ":conflict": offer.duplicate_conflict,
                ":quantity_confirmed": offer.quantity_confirmed, ":partial_confirmed": offer.partial_confirmed,
                ":comment": offer.comment.as_deref(),
            },
        ).map_err(|value| StorageError::sqlite("PROPOSAL_LINE_WRITE", value))?;
    }
    Ok(())
}

fn missing_fields(offer: &Offer) -> String {
    let mut fields = Vec::new();
    if offer.purchase_kop.is_none() {
        fields.push("purchase");
    }
    if offer.availability.status == crate::offers::AvailabilityStatus::Unknown {
        fields.push("availability");
    }
    if offer.delivery.unit == DeliveryUnit::Unknown {
        fields.push("delivery");
    }
    if offer.sale_price_kop.is_none() {
        fields.push("sale_price");
    }
    format!(
        "[{}]",
        fields
            .iter()
            .map(|field| format!("\"{field}\""))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn commercial_snapshot(draft: &Draft, totals: &Summary) -> String {
    let mut output = format!(
        "{{\"version\":{},\"validity_hours\":{},\"total_kop\":{},\"selected_groups\":{},\"group_count\":{},\"warning\":{},\"comment\":{},\"groups\":[",
        draft.version_number,
        draft.validity_hours,
        totals.total_kop,
        totals.selected_groups,
        totals.group_count,
        totals
            .warning
            .as_ref()
            .map(|value| format!("\"{}\"", json_escape(value)))
            .unwrap_or_else(|| "null".to_string()),
        draft
            .comment
            .as_ref()
            .map(|value| format!("\"{}\"", json_escape(value)))
            .unwrap_or_else(|| "null".to_string()),
    );
    for (index, group) in draft.groups.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push_str(&format!(
            "{{\"id\":\"{}\",\"raw\":\"{}\",\"normalized\":\"{}\",\"requested_qty\":{},\"lines\":[",
            crate::sha256::hex(&group.id),
            json_escape(&group.raw),
            json_escape(&group.normalized),
            group.requested_qty
        ));
        let mut first = true;
        for offer in draft
            .offers
            .iter()
            .filter(|offer| offer.group_id == group.id && (offer.in_proposal || offer.primary))
        {
            if !first {
                output.push(',');
            }
            first = false;
            output.push_str(&format!("{{\"id\":\"{}\",\"source\":\"{}\",\"supplier\":\"{}\",\"brand\":{},\"number\":\"{}\",\"normalized\":\"{}\",\"type\":\"{}\",\"match\":\"{}\",\"purchase\":{},\"sale\":{},\"origin\":\"{}\",\"basis\":\"{}\",\"package\":{},\"requested\":{},\"offered\":{},\"ordered\":{},\"actual\":{},\"availability\":\"{}\",\"exact\":{},\"delivery\":\"{}\",\"min\":{},\"max\":{},\"moq\":{},\"step\":{},\"observed\":{},\"rule\":{},\"quantity_confirmed\":{},\"partial_confirmed\":{},\"primary\":{}}}",
                crate::sha256::hex(&offer.id), offer.source_type.as_str(), json_escape(&offer.supplier),
                offer.brand.as_ref().map(|value| format!("\"{}\"", json_escape(value))).unwrap_or_else(|| "null".to_string()),
                json_escape(&offer.offered_raw), json_escape(&offer.offered_normalized), json_escape(&offer.offered_type), offer.match_type.as_str(),
                offer.purchase_kop.map_or_else(|| "null".to_string(), |value| value.to_string()),
                offer.sale_price_kop.map_or_else(|| "null".to_string(), |value| value.to_string()), offer.price_origin.as_str(), offer.basis.as_str(), offer.package_item_qty,
                group.requested_qty, offer.offered_qty, offer.order_qty, offer.actual_items, offer.availability.status.as_str(),
                offer.availability.exact.map_or_else(|| "null".to_string(), |value| value.to_string()), offer.delivery.unit.as_str(),
                offer.delivery.min.map_or_else(|| "null".to_string(), |value| value.to_string()), offer.delivery.max.map_or_else(|| "null".to_string(), |value| value.to_string()),
                offer.minimum_order_qty, offer.order_step_qty, offer.observed_utc, offer.rule_snapshot_json,
                offer.quantity_confirmed, offer.partial_confirmed, offer.primary));
        }
        output.push_str("]}");
    }
    output.push_str("]}");
    output
}

fn json_escape(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            value if value.is_control() => output.push_str(&format!("\\u{:04x}", value as u32)),
            value => output.push(value),
        }
    }
    output
}

fn error(code: &'static str, message: &str) -> StorageError {
    StorageError {
        code,
        message: message.to_string(),
    }
}
