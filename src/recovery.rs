use rusqlite::{OptionalExtension, Transaction, params};

use crate::db::{Storage, StorageError, new_uuid, utc_millis};
use crate::input::NumberType;
use crate::offers::{
    Availability, AvailabilityStatus, Delivery, DeliveryUnit, Group, MatchType, Offer, PriceBasis,
    PriceOrigin, SourceType, StockIssueState,
};
use crate::proposals::Draft;

const MAGIC: &[u8; 8] = b"PPDRAFT1";
const CURRENT_ID: [u8; 16] = *b"PartsPriceDraft1";
const MAX_PAYLOAD: usize = 16 * 1024 * 1024;
const MAX_TEXT: usize = 1024 * 1024;

#[derive(Clone)]
pub struct Snapshot {
    pub editor: String,
    pub draft: Draft,
}

pub struct Pending {
    pub snapshot: Snapshot,
    pub autosave_utc: i64,
}

fn invalid() -> StorageError {
    StorageError::new(
        "DRAFT_PAYLOAD",
        "Recovery payload is malformed or unsupported",
    )
}

fn put_bytes(output: &mut Vec<u8>, value: &[u8]) -> Result<(), StorageError> {
    let length = u32::try_from(value.len()).map_err(|_| invalid())?;
    if value.len() > MAX_TEXT
        || output.len().saturating_add(value.len()).saturating_add(4) > MAX_PAYLOAD
    {
        return Err(StorageError::new(
            "DRAFT_LIMIT",
            "Recovery payload exceeds its limit",
        ));
    }
    output.extend_from_slice(&length.to_le_bytes());
    output.extend_from_slice(value);
    Ok(())
}

fn put_text(output: &mut Vec<u8>, value: &str) -> Result<(), StorageError> {
    put_bytes(output, value.as_bytes())
}

fn put_optional_text(output: &mut Vec<u8>, value: &Option<String>) -> Result<(), StorageError> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        put_text(output, value)?;
    }
    Ok(())
}

fn put_id(output: &mut Vec<u8>, value: &[u8; 16]) {
    output.extend_from_slice(value);
}

fn put_optional_id(output: &mut Vec<u8>, value: &Option<[u8; 16]>) {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        put_id(output, value);
    }
}

fn put_i64(output: &mut Vec<u8>, value: i64) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn put_optional_i64(output: &mut Vec<u8>, value: Option<i64>) {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        put_i64(output, value);
    }
}

struct Reader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], StorageError> {
        let end = self.position.checked_add(length).ok_or_else(invalid)?;
        let result = self.data.get(self.position..end).ok_or_else(invalid)?;
        self.position = end;
        Ok(result)
    }
    fn byte(&mut self) -> Result<u8, StorageError> {
        Ok(self.take(1)?[0])
    }
    fn boolean(&mut self) -> Result<bool, StorageError> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid()),
        }
    }
    fn i64(&mut self) -> Result<i64, StorageError> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| invalid())?,
        ))
    }
    fn id(&mut self) -> Result<[u8; 16], StorageError> {
        self.take(16)?.try_into().map_err(|_| invalid())
    }
    fn optional_id(&mut self) -> Result<Option<[u8; 16]>, StorageError> {
        if self.boolean()? {
            Ok(Some(self.id()?))
        } else {
            Ok(None)
        }
    }
    fn optional_i64(&mut self) -> Result<Option<i64>, StorageError> {
        if self.boolean()? {
            Ok(Some(self.i64()?))
        } else {
            Ok(None)
        }
    }
    fn text(&mut self) -> Result<String, StorageError> {
        let length = u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| invalid())?) as usize;
        if length > MAX_TEXT {
            return Err(invalid());
        }
        String::from_utf8(self.take(length)?.to_vec()).map_err(|_| invalid())
    }
    fn optional_text(&mut self) -> Result<Option<String>, StorageError> {
        if self.boolean()? {
            Ok(Some(self.text()?))
        } else {
            Ok(None)
        }
    }
    fn count(&mut self, maximum: usize) -> Result<usize, StorageError> {
        let count = u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| invalid())?) as usize;
        if count > maximum {
            Err(invalid())
        } else {
            Ok(count)
        }
    }
}

fn encode(snapshot: &Snapshot) -> Result<Vec<u8>, StorageError> {
    if snapshot.draft.groups.len() > 100 || snapshot.draft.offers.len() > 5000 {
        return Err(StorageError::new(
            "DRAFT_LIMIT",
            "Too many groups or offers in recovery payload",
        ));
    }
    let mut output = Vec::new();
    output.extend_from_slice(MAGIC);
    put_text(&mut output, &snapshot.editor)?;
    put_optional_id(&mut output, &snapshot.draft.proposal_id);
    put_optional_id(&mut output, &snapshot.draft.version_id);
    put_text(&mut output, &snapshot.draft.proposal_number)?;
    put_i64(&mut output, snapshot.draft.version_number);
    put_optional_text(&mut output, &snapshot.draft.client_name)?;
    put_optional_text(&mut output, &snapshot.draft.client_contact)?;
    put_optional_text(&mut output, &snapshot.draft.comment)?;
    put_i64(&mut output, snapshot.draft.validity_hours);
    output.extend_from_slice(&(snapshot.draft.groups.len() as u32).to_le_bytes());
    for group in &snapshot.draft.groups {
        put_id(&mut output, &group.id);
        put_i64(
            &mut output,
            i64::try_from(group.source_line).map_err(|_| invalid())?,
        );
        put_text(&mut output, &group.raw)?;
        put_text(&mut output, &group.normalized)?;
        put_text(&mut output, group.selected_type.as_str())?;
        put_i64(&mut output, group.requested_qty);
        put_text(&mut output, group.stock_issue_state.as_str())?;
    }
    output.extend_from_slice(&(snapshot.draft.offers.len() as u32).to_le_bytes());
    for offer in &snapshot.draft.offers {
        put_id(&mut output, &offer.id);
        put_id(&mut output, &offer.group_id);
        put_optional_id(&mut output, &offer.search_id);
        put_id(&mut output, &offer.source_attempt_id);
        put_optional_id(&mut output, &offer.source_id);
        put_text(&mut output, offer.source_type.as_str())?;
        put_text(&mut output, &offer.supplier)?;
        put_optional_text(&mut output, &offer.warehouse)?;
        put_optional_text(&mut output, &offer.supplier_offer_id)?;
        put_optional_text(&mut output, &offer.external_url)?;
        put_optional_text(&mut output, &offer.warehouse_id)?;
        put_optional_text(&mut output, &offer.brand)?;
        put_text(&mut output, &offer.offered_raw)?;
        put_text(&mut output, &offer.offered_normalized)?;
        put_text(&mut output, &offer.offered_type)?;
        put_text(&mut output, &offer.name)?;
        put_text(&mut output, offer.match_type.as_str())?;
        put_optional_i64(&mut output, offer.purchase_kop);
        put_text(&mut output, &offer.currency)?;
        put_text(&mut output, offer.basis.as_str())?;
        put_i64(&mut output, offer.package_item_qty);
        put_text(&mut output, offer.availability.status.as_str())?;
        put_optional_i64(&mut output, offer.availability.exact);
        put_optional_i64(&mut output, offer.availability.lower_bound);
        put_optional_text(&mut output, &offer.availability.raw)?;
        put_text(&mut output, offer.delivery.unit.as_str())?;
        put_optional_i64(&mut output, offer.delivery.min);
        put_optional_i64(&mut output, offer.delivery.max);
        put_optional_text(&mut output, &offer.delivery.raw)?;
        output.push(u8::from(offer.delivery.incomplete));
        put_i64(&mut output, offer.minimum_order_qty);
        put_i64(&mut output, offer.order_step_qty);
        output.push(u8::from(offer.default_step_semantics));
        put_optional_i64(&mut output, offer.maximum_qty);
        put_i64(&mut output, offer.observed_utc);
        put_optional_i64(&mut output, offer.expires_utc);
        put_optional_text(&mut output, &offer.observed_raw)?;
        put_optional_text(&mut output, &offer.analog_provenance)?;
        put_optional_text(&mut output, &offer.comment)?;
        put_optional_text(&mut output, &offer.diagnostic)?;
        put_i64(&mut output, i64::from(offer.duplicate_count));
        output.push(u8::from(offer.duplicate_conflict));
        put_optional_i64(&mut output, offer.sale_price_kop);
        put_text(&mut output, offer.price_origin.as_str())?;
        put_text(&mut output, &offer.rule_snapshot_json)?;
        put_i64(&mut output, offer.order_qty);
        put_i64(&mut output, offer.offered_qty);
        put_i64(&mut output, offer.actual_items);
        output.push(u8::from(offer.partial_confirmed));
        output.push(u8::from(offer.quantity_confirmed));
        output.push(u8::from(offer.in_proposal));
        output.push(u8::from(offer.primary));
    }
    Ok(output)
}

fn decode(data: &[u8]) -> Result<Snapshot, StorageError> {
    if data.len() > MAX_PAYLOAD || !data.starts_with(MAGIC) {
        return Err(invalid());
    }
    let mut reader = Reader {
        data,
        position: MAGIC.len(),
    };
    let editor = reader.text()?;
    let proposal_id = reader.optional_id()?;
    let version_id = reader.optional_id()?;
    let proposal_number = reader.text()?;
    let version_number = reader.i64()?;
    let client_name = reader.optional_text()?;
    let client_contact = reader.optional_text()?;
    let comment = reader.optional_text()?;
    let validity_hours = reader.i64()?;
    let group_count = reader.count(100)?;
    let mut groups = Vec::with_capacity(group_count);
    for _ in 0..group_count {
        let id = reader.id()?;
        let source_line = usize::try_from(reader.i64()?).map_err(|_| invalid())?;
        let raw = reader.text()?;
        let normalized = reader.text()?;
        let selected_type = NumberType::parse(&reader.text()?).ok_or_else(invalid)?;
        let requested_qty = reader.i64()?;
        let stock_issue_state = StockIssueState::parse(&reader.text()?).ok_or_else(invalid)?;
        groups.push(Group {
            id,
            source_line,
            raw,
            normalized,
            selected_type,
            requested_qty,
            stock_issue_state,
        });
    }
    let draft = Draft {
        proposal_id,
        version_id,
        proposal_number,
        version_number,
        client_name,
        client_contact,
        comment,
        validity_hours,
        groups,
        offers: Vec::new(),
    };
    decode_offers(reader, editor, draft)
}

fn decode_offers(
    mut reader: Reader<'_>,
    editor: String,
    mut draft: Draft,
) -> Result<Snapshot, StorageError> {
    let offer_count = reader.count(5000)?;
    draft.offers.reserve(offer_count);
    for _ in 0..offer_count {
        let id = reader.id()?;
        let group_id = reader.id()?;
        let search_id = reader.optional_id()?;
        let source_attempt_id = reader.id()?;
        let source_id = reader.optional_id()?;
        let source_type = SourceType::parse(&reader.text()?).ok_or_else(invalid)?;
        let supplier = reader.text()?;
        let warehouse = reader.optional_text()?;
        let supplier_offer_id = reader.optional_text()?;
        let external_url = reader.optional_text()?;
        let warehouse_id = reader.optional_text()?;
        let brand = reader.optional_text()?;
        let offered_raw = reader.text()?;
        let offered_normalized = reader.text()?;
        let offered_type = reader.text()?;
        let name = reader.text()?;
        let match_type = MatchType::parse(&reader.text()?).ok_or_else(invalid)?;
        let purchase_kop = reader.optional_i64()?;
        let currency = reader.text()?;
        let basis = PriceBasis::parse(&reader.text()?).ok_or_else(invalid)?;
        let package_item_qty = reader.i64()?;
        let status = AvailabilityStatus::parse(&reader.text()?).ok_or_else(invalid)?;
        let exact = reader.optional_i64()?;
        let lower_bound = reader.optional_i64()?;
        let availability_raw = reader.optional_text()?;
        let delivery_unit = DeliveryUnit::parse(&reader.text()?).ok_or_else(invalid)?;
        let delivery_min = reader.optional_i64()?;
        let delivery_max = reader.optional_i64()?;
        let delivery_raw = reader.optional_text()?;
        let incomplete = reader.boolean()?;
        let minimum_order_qty = reader.i64()?;
        let order_step_qty = reader.i64()?;
        let default_step_semantics = reader.boolean()?;
        let maximum_qty = reader.optional_i64()?;
        let observed_utc = reader.i64()?;
        let expires_utc = reader.optional_i64()?;
        let observed_raw = reader.optional_text()?;
        let analog_provenance = reader.optional_text()?;
        let comment = reader.optional_text()?;
        let diagnostic = reader.optional_text()?;
        let duplicate_count = u32::try_from(reader.i64()?).map_err(|_| invalid())?;
        let duplicate_conflict = reader.boolean()?;
        let sale_price_kop = reader.optional_i64()?;
        let price_origin = PriceOrigin::parse(&reader.text()?).ok_or_else(invalid)?;
        let rule_snapshot_json = reader.text()?;
        let order_qty = reader.i64()?;
        let offered_qty = reader.i64()?;
        let actual_items = reader.i64()?;
        let partial_confirmed = reader.boolean()?;
        let quantity_confirmed = reader.boolean()?;
        let in_proposal = reader.boolean()?;
        let primary = reader.boolean()?;
        draft.offers.push(Offer {
            id,
            group_id,
            search_id,
            source_attempt_id,
            source_id,
            source_type,
            supplier,
            warehouse,
            supplier_offer_id,
            external_url,
            warehouse_id,
            brand,
            offered_raw,
            offered_normalized,
            offered_type,
            name,
            match_type,
            purchase_kop,
            currency,
            basis,
            package_item_qty,
            availability: Availability {
                status,
                exact,
                lower_bound,
                raw: availability_raw,
            },
            delivery: Delivery {
                unit: delivery_unit,
                min: delivery_min,
                max: delivery_max,
                raw: delivery_raw,
                incomplete,
            },
            minimum_order_qty,
            order_step_qty,
            default_step_semantics,
            maximum_qty,
            observed_utc,
            expires_utc,
            observed_raw,
            analog_provenance,
            comment,
            diagnostic,
            duplicate_count,
            duplicate_conflict,
            sale_price_kop,
            price_origin,
            rule_snapshot_json,
            order_qty,
            offered_qty,
            actual_items,
            partial_confirmed,
            quantity_confirmed,
            in_proposal,
            primary,
        });
    }
    if reader.position != reader.data.len() || !(1..=720).contains(&draft.validity_hours) {
        return Err(invalid());
    }
    crate::proposals::summary(&draft).map_err(|_| invalid())?;
    Ok(Snapshot { editor, draft })
}

fn json_text(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '\"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            value if value.is_control() => output.push_str(&format!("\\u{:04x}", value as u32)),
            value => output.push(value),
        }
    }
    output.push('\"');
    output
}

pub fn save(storage: &Storage, snapshot: &Snapshot) -> Result<i64, StorageError> {
    let payload = encode(snapshot)?;
    let autosave = utc_millis()?;
    let editor = snapshot.editor.clone();
    let draft = snapshot.draft.clone();
    let raw_lines = format!(
        "[{}]",
        editor.lines().map(json_text).collect::<Vec<_>>().join(",")
    );
    let quantities = format!(
        "[{}]",
        draft
            .groups
            .iter()
            .map(|group| group.requested_qty.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    let manual = format!(
        "[{}]",
        draft
            .offers
            .iter()
            .filter(|offer| offer.source_type == SourceType::Manual)
            .map(|offer| json_text(&crate::sha256::hex(&offer.id)))
            .collect::<Vec<_>>()
            .join(",")
    );
    let primary = format!(
        "[{}]",
        draft
            .offers
            .iter()
            .filter(|offer| offer.primary)
            .map(|offer| json_text(&crate::sha256::hex(&offer.id)))
            .collect::<Vec<_>>()
            .join(",")
    );
    let prices = format!(
        "[{}]",
        draft
            .offers
            .iter()
            .filter(|offer| offer.price_origin == PriceOrigin::Manual)
            .map(|offer| format!(
                "{{\"id\":{},\"price_kop\":{}}}",
                json_text(&crate::sha256::hex(&offer.id)),
                offer.sale_price_kop.unwrap_or(0)
            ))
            .collect::<Vec<_>>()
            .join(",")
    );
    storage.transact(move |transaction| {
        transaction.execute(
            "INSERT INTO drafts(id, version, raw_lines_json, quantities_json, manual_offers_json, main_selections_json, manual_prices_json, contact_name, contact_value, comment, autosave_utc, proposal_id, version_id, proposal_number, version_number, validity_hours, payload) VALUES(?1, 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16) ON CONFLICT(id) DO UPDATE SET version=drafts.version+1, raw_lines_json=excluded.raw_lines_json, quantities_json=excluded.quantities_json, manual_offers_json=excluded.manual_offers_json, main_selections_json=excluded.main_selections_json, manual_prices_json=excluded.manual_prices_json, contact_name=excluded.contact_name, contact_value=excluded.contact_value, comment=excluded.comment, autosave_utc=excluded.autosave_utc, proposal_id=excluded.proposal_id, version_id=excluded.version_id, proposal_number=excluded.proposal_number, version_number=excluded.version_number, validity_hours=excluded.validity_hours, payload=excluded.payload",
            params![CURRENT_ID.as_slice(), raw_lines, quantities, manual, primary, prices, draft.client_name, draft.client_contact, draft.comment, autosave, draft.proposal_id.as_ref().map(|id| id.as_slice()), draft.version_id.as_ref().map(|id| id.as_slice()), draft.proposal_number, draft.version_number, draft.validity_hours, payload],
        ).map_err(|error| StorageError::sqlite("DRAFT_AUTOSAVE", error))?;
        Ok(())
    })?;
    Ok(autosave)
}

pub fn pending(storage: &Storage) -> Result<Option<Pending>, StorageError> {
    let row = storage
        .reader()
        .query_row(
            "SELECT payload, autosave_utc FROM drafts WHERE id=?1",
            [CURRENT_ID.as_slice()],
            |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|error| StorageError::sqlite("DRAFT_RECOVERY_READ", error))?;
    row.map(|(payload, autosave_utc)| {
        decode(&payload).map(|snapshot| Pending {
            snapshot,
            autosave_utc,
        })
    })
    .transpose()
}

pub fn discard(storage: &Storage) -> Result<(), StorageError> {
    storage.transact(|transaction| {
        transaction
            .execute("DELETE FROM drafts WHERE id=?1", [CURRENT_ID.as_slice()])
            .map_err(|error| StorageError::sqlite("DRAFT_DISCARD", error))?;
        Ok(())
    })
}

pub fn clear_contacts(
    transaction: &Transaction,
    proposal_id: [u8; 16],
) -> Result<(), StorageError> {
    let payloads = {
        let mut statement = transaction
            .prepare("SELECT id, payload FROM drafts WHERE proposal_id=?1")
            .map_err(|error| StorageError::sqlite("DRAFT_ANONYMIZE_READ", error))?;
        let rows = statement
            .query_map([proposal_id.as_slice()], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|error| StorageError::sqlite("DRAFT_ANONYMIZE_READ", error))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| StorageError::sqlite("DRAFT_ANONYMIZE_READ", error))?
    };
    for (id, payload) in payloads {
        let mut snapshot = decode(&payload)?;
        snapshot.draft.client_name = None;
        snapshot.draft.client_contact = None;
        let payload = encode(&snapshot)?;
        transaction
            .execute(
                "UPDATE drafts SET payload=?2, contact_name=NULL, contact_value=NULL WHERE id=?1",
                params![id, payload],
            )
            .map_err(|error| StorageError::sqlite("DRAFT_ANONYMIZE", error))?;
    }
    Ok(())
}

pub fn record_recent(storage: &Storage, raw_request: String) -> Result<(), StorageError> {
    if raw_request.is_empty() || raw_request.len() > 104_000 {
        return Err(StorageError::new(
            "RECENT_REQUEST_LIMIT",
            "Recent request is empty or too large",
        ));
    }
    let id = new_uuid()?;
    let created = utc_millis()?;
    storage.transact(move |transaction| {
        transaction.execute("INSERT INTO recent_requests(id, raw_request, created_utc) VALUES(?1, ?2, ?3)", params![id.as_slice(), raw_request, created])
            .map_err(|error| StorageError::sqlite("RECENT_REQUEST_SAVE", error))?;
        transaction.execute("DELETE FROM recent_requests WHERE id NOT IN (SELECT id FROM recent_requests ORDER BY created_utc DESC, id DESC LIMIT 20)", [])
            .map_err(|error| StorageError::sqlite("RECENT_REQUEST_ROTATE", error))?;
        Ok(())
    })
}

pub fn recent(storage: &Storage) -> Result<Vec<(i64, String)>, StorageError> {
    let mut statement = storage.reader().prepare("SELECT created_utc, raw_request FROM recent_requests ORDER BY created_utc DESC, id DESC LIMIT 20")
        .map_err(|error| StorageError::sqlite("RECENT_REQUEST_LIST", error))?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|error| StorageError::sqlite("RECENT_REQUEST_LIST", error))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| StorageError::sqlite("RECENT_REQUEST_LIST", error))
}
