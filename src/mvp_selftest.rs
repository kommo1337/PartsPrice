use std::path::Path;

use rusqlite::params;

use crate::client;
use crate::db::{
    DataDirectory, DiagnosticLog, InstanceGuard, LogEvent, Storage, StorageError, new_uuid,
};
use crate::history;
use crate::input::{self, NumberType};
use crate::offers::{Availability, Delivery, Group, MatchType, Offer, PriceBasis};
use crate::pricing;
use crate::proposals::{self, Draft};
use crate::recovery;
use crate::security::{self, SecretBuffer};

const SECRET_MARKER: &str = "PP-SYNTHETIC-SECRET-9F27C541";
const NAME_MARKER: &str = "PERSONAL_NAME_MARKER_71";
const CONTACT_MARKER: &str = "PERSONAL_CONTACT_MARKER_71";
type ExportRow = (Vec<u8>, Vec<u8>, String);
type CommercialRow = (Vec<u8>, String, Option<i64>, Option<i64>, i64, i64, String);

fn require(condition: bool, code: &'static str, message: &str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(StorageError::new(code, message))
    }
}

fn groups() -> Result<Vec<Group>, StorageError> {
    let batch = input::parse("CLIENT-A;2\nCLIENT-B;1\nCLIENT-C;1")
        .map_err(|error| StorageError::new("MVP_INPUT", error))?;
    Ok(batch
        .lines
        .iter()
        .map(|line| Group {
            id: line.group_id,
            source_line: line.source_line,
            raw: line.raw.clone(),
            normalized: line.normalized.clone(),
            selected_type: NumberType::Auto,
            requested_qty: line.quantity,
            stock_issue_state: crate::offers::StockIssueState::None,
        })
        .collect())
}

fn offer(
    group: &Group,
    source: [u8; 16],
    purchase: i64,
    name: &str,
) -> Result<Offer, StorageError> {
    let mut offer = Offer::manual(
        group,
        source,
        "AUTO Supplier".to_string(),
        Some("Бренд Unicode".to_string()),
        group.raw.clone(),
        "OEM".to_string(),
        name.to_string(),
        MatchType::NumberMatchUnknownType,
        purchase,
        PriceBasis::PerUnit,
        1,
        Availability::stock(20),
        Delivery::unknown(),
        1,
        1,
        Some("Тестовый склад".to_string()),
        1_781_400_000_000,
        Some("https://example.invalid/internal?attempt=HIDDEN".to_string()),
        Some("Клиентский комментарий".to_string()),
        Some("SERVICE-OFFER-ID-HIDDEN".to_string()),
    )
    .map_err(|error| StorageError::new("MVP_OFFER", error))?;
    offer.analog_provenance = Some("OPERATOR: проверяемое основание".to_string());
    offer.rule_snapshot_json = "{\"id\":\"INTERNAL-RULE-HIDDEN\"}".to_string();
    pricing::recalculate(&mut offer, &[], false).ok();
    if offer.sale_price_kop.is_none() {
        offer.sale_price_kop = Some(purchase);
        offer.price_origin = crate::offers::PriceOrigin::Rule;
    }
    Ok(offer)
}

fn select(offer: &mut Offer, requested: i64) -> Result<(), StorageError> {
    pricing::apply_quantity_plan(offer, requested, true, true)
        .map_err(|error| StorageError::new("MVP_QUANTITY", error))?;
    offer.primary = true;
    offer.in_proposal = true;
    Ok(())
}

fn contains(path: &Path, marker: &[u8]) -> Result<bool, StorageError> {
    if !path.exists() {
        return Ok(false);
    }
    let bytes = std::fs::read(path)
        .map_err(|error| StorageError::new("EVIDENCE_READ", error.to_string()))?;
    Ok(bytes.windows(marker.len()).any(|window| window == marker))
}

fn export_rows(storage: &Storage) -> Result<Vec<ExportRow>, StorageError> {
    let mut statement = storage
        .reader()
        .prepare(
            "SELECT version_id, sha256, path FROM export_records ORDER BY hex(version_id), path",
        )
        .map_err(|error| StorageError::sqlite("MVP_EXPORT_READ", error))?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|error| StorageError::sqlite("MVP_EXPORT_READ", error))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| StorageError::sqlite("MVP_EXPORT_READ", error))
}

fn commercial_rows(
    storage: &Storage,
    proposal: [u8; 16],
) -> Result<Vec<CommercialRow>, StorageError> {
    let mut statement = storage.reader().prepare("SELECT l.id, v.commercial_snapshot_json, l.price_kop, l.total_kop, l.requested_qty, l.order_qty, l.purchase_snapshot_json FROM proposal_lines l JOIN proposal_groups g ON g.id=l.group_id JOIN proposal_versions v ON v.id=g.version_id WHERE v.proposal_id=?1 ORDER BY hex(l.id)")
        .map_err(|error| StorageError::sqlite("MVP_COMMERCIAL_READ", error))?;
    let rows = statement
        .query_map([proposal.as_slice()], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .map_err(|error| StorageError::sqlite("MVP_COMMERCIAL_READ", error))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| StorageError::sqlite("MVP_COMMERCIAL_READ", error))
}

fn path_json(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

pub fn run(reference: &Path, root: &Path) -> Result<String, StorageError> {
    let directory = DataDirectory::create(root)?;
    let mut storage = Storage::open(directory.clone())?;
    crate::stock::import(&storage, reference, None)?;

    for kind in ["PASSWORD", "TOKEN", "COOKIE", "API_KEY"] {
        let profile = format!("AUTO-{kind}");
        storage.transact({
            let profile = profile.clone();
            move |transaction| {
                transaction.execute("INSERT INTO sources(id, source_type, supplier, state, credentials_profile) VALUES(?1, 'ONLINE_API', 'UNVERIFIED AUTO SOURCE', 'NOT_CONFIGURED', ?2)", params![new_uuid()?.as_slice(), profile])
                    .map_err(|error| StorageError::sqlite("MVP_SECRET_SOURCE", error))?;
                Ok(())
            }
        })?;
        security::save_secret(
            &storage,
            profile.clone(),
            kind.to_string(),
            SecretBuffer::new(SECRET_MARKER.as_bytes().to_vec())?,
        )?;
        let plaintext = security::read_secret(&storage, &profile)?;
        require(
            plaintext.as_bytes() == SECRET_MARKER.as_bytes(),
            "DPAPI_ROUNDTRIP",
            "DPAPI plaintext differs after round-trip",
        )?;
    }
    let redacted = security::redact(&format!(
        "https://example.invalid/?token={SECRET_MARKER}&part=A1\nAuthorization: Bearer {SECRET_MARKER}\nCookie: session={SECRET_MARKER}\npassword={SECRET_MARKER}"
    ));
    require(
        !redacted.contains(SECRET_MARKER) && redacted.contains("[REDACTED]"),
        "REDACTION",
        "Secret survived redaction",
    )?;

    let mut draft = Draft::new(groups()?, Vec::new());
    draft.client_name = Some(NAME_MARKER.to_string());
    draft.client_contact = Some(CONTACT_MARKER.to_string());
    draft.comment = Some("Unicode комментарий; условия клиенту".to_string());
    let source = storage.manual_source_id()?;
    let mut a1 = offer(
        &draft.groups[0],
        source,
        10_000,
        "Фильтр масляный Oil filter — длинное наименование с Unicode и переносом слов без обрезания",
    )?;
    select(&mut a1, 2)?;
    let a2 = offer(
        &draft.groups[0],
        source,
        9_000,
        "Альтернатива / Alternative with a long brand and part description",
    )?;
    let mut b1 = offer(
        &draft.groups[1],
        source,
        20_000,
        "Вторая основная деталь / Second primary part",
    )?;
    select(&mut b1, 1)?;
    draft.offers = vec![a1, a2, b1];
    proposals::save(&storage, &mut draft)?;
    let proposal = draft.proposal_id.unwrap_or_default();
    let version1 = draft.version_id.unwrap_or_default();

    let snapshot1 = recovery::Snapshot {
        editor: "CLIENT-A;2\nCLIENT-B;1\nCLIENT-C;1".to_string(),
        draft: draft.clone(),
    };
    let autosave1 = recovery::save(&storage, &snapshot1)?;
    let mut changed = draft.clone();
    changed.client_contact = Some("NOT-COMMITTED-CRASH-MARKER".to_string());
    changed.offers[0]
        .set_manual_price(55_555)
        .map_err(|error| StorageError::new("MVP_MANUAL", error))?;
    let pending = recovery::pending(&storage)?
        .ok_or_else(|| StorageError::new("DRAFT_RECOVERY", "Committed snapshot is absent"))?;
    require(
        pending.autosave_utc == autosave1
            && pending.snapshot.draft.client_contact.as_deref() == Some(CONTACT_MARKER)
            && pending.snapshot.draft.offers[0].sale_price_kop == Some(10_000),
        "DRAFT_BEFORE_DEBOUNCE",
        "Uncommitted crash state replaced the durable snapshot",
    )?;
    let snapshot2 = recovery::Snapshot {
        editor: "CLIENT-A;3\nCLIENT-B;1\nCLIENT-C;1".to_string(),
        draft: changed,
    };
    let autosave2 = recovery::save(&storage, &snapshot2)?;
    let pending = recovery::pending(&storage)?.ok_or_else(|| {
        StorageError::new("DRAFT_RECOVERY", "Second committed snapshot is absent")
    })?;
    require(
        pending.autosave_utc >= autosave1
            && pending.snapshot.editor.starts_with("CLIENT-A;3")
            && pending.snapshot.draft.offers[0].sale_price_kop == Some(55_555)
            && pending.snapshot.draft.offers[0].primary
            && pending.snapshot.draft.offers.len() == 3,
        "DRAFT_AFTER_DEBOUNCE",
        "Last committed recovery fields differ",
    )?;
    let original_payload: Vec<u8> = storage
        .reader()
        .query_row(
            "SELECT payload FROM drafts WHERE id=?1",
            [b"PartsPriceDraft1".as_slice()],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("DRAFT_TEST_READ", error))?;
    storage.transact(|transaction| {
        transaction
            .execute("UPDATE drafts SET payload=?1", [vec![0u8; 32]])
            .map_err(|error| StorageError::sqlite("DRAFT_MALFORMED_SETUP", error))?;
        Ok(())
    })?;
    require(
        recovery::pending(&storage).is_err(),
        "DRAFT_MALFORMED",
        "Malformed recovery payload was accepted",
    )?;
    storage.transact(move |transaction| {
        transaction
            .execute("UPDATE drafts SET payload=?1", [original_payload])
            .map_err(|error| StorageError::sqlite("DRAFT_TEST_RESTORE", error))?;
        Ok(())
    })?;
    require(
        recovery::pending(&storage)?.is_some(),
        "DRAFT_TEST_RESTORE",
        "Valid recovery payload was not restored",
    )?;

    for index in 0..25 {
        recovery::record_recent(&storage, format!("RECENT-{index:02};1"))?;
    }
    let recent = recovery::recent(&storage)?;
    require(
        recent.len() == 20
            && recent[0].1 == "RECENT-24;1"
            && recent[19].1 == "RECENT-05;1"
            && recent.iter().all(|(_, raw)| !raw.contains(CONTACT_MARKER)),
        "RECENT_LIMIT",
        "Recent rotation/contact boundary failed",
    )?;
    let search_batch = input::parse("Toyota 17801-F0060;1")
        .map_err(|error| StorageError::new("MVP_SEARCH_INPUT", error))?;
    let first_search = storage
        .stock_search(&search_batch, NumberType::Auto)?
        .search_id;
    let second_search = storage
        .stock_search(&search_batch, NumberType::Auto)?
        .search_id;
    require(
        first_search != second_search,
        "RECENT_NEW_SEARCH",
        "Explicit repeat reused search_id",
    )?;

    let issued = proposals::issue(&storage, &mut draft, false)?;
    require(
        issued.selected_groups == 2
            && issued.group_count == 3
            && issued.total_kop == 40_000
            && issued.warning.is_some(),
        "CLIENT_TOTAL",
        "Incomplete selected total differs",
    )?;
    let stored1 = client::load(&storage, version1)?;
    let safe_text =
        client::text(&stored1.document).map_err(|error| StorageError::new("CLIENT_TEXT", error))?;
    for expected in [
        "CLIENT-A",
        "CLIENT-B",
        "CLIENT-C",
        "Выбрано 2 из 3",
        "Итого по выбранным вариантам: 400.00 RUB",
        "не является полной стоимостью",
        "Наличие и цену необходимо подтвердить",
        "UTC",
        "NUMBER_MATCH_UNKNOWN_TYPE",
    ] {
        require(
            safe_text.contains(expected),
            "CLIENT_TEXT_CONTENT",
            &format!("Client text lacks {expected}"),
        )?;
    }
    for forbidden in [
        SECRET_MARKER,
        "INTERNAL-RULE-HIDDEN",
        "SERVICE-OFFER-ID-HIDDEN",
        "example.invalid",
        "purchase_kop",
        "margin_bp",
        "**",
        "```",
        "<html",
    ] {
        require(
            !safe_text.contains(forbidden),
            "CLIENT_TEXT_LEAK",
            &format!("Forbidden client field {forbidden}"),
        )?;
    }
    let pdf1_path = directory.exports.join("client-v1.pdf");
    let receipt1 = crate::pdf::publish(&stored1.document, &pdf1_path)
        .map_err(|error| StorageError::new("CLIENT_PDF", error))?;
    client::register(
        &storage,
        version1,
        &client::ExportReceipt {
            path: receipt1.path.clone(),
            sha256: receipt1.sha256,
            size_bytes: receipt1.size_bytes,
        },
    )?;
    let text1_path = directory.exports.join("client-v1.txt");
    let text_receipt = client::publish_text(&safe_text, &text1_path)
        .map_err(|error| StorageError::new("CLIENT_TEXT_WRITE", error))?;
    client::register(&storage, version1, &text_receipt)?;
    let pdf1_bytes = std::fs::read(&pdf1_path)
        .map_err(|error| StorageError::new("CLIENT_PDF_READ", error.to_string()))?;
    let exports_before = export_rows(&storage)?;

    let mut next = proposals::create_next_version(&storage, &draft)?;
    require(
        next.version_number == 2
            && proposals::versions(&storage, proposal)?
                .iter()
                .find(|version| version.id == version1)
                .is_some_and(|version| version.active),
        "VERSION_DRAFT_ACTIVE",
        "New draft replaced active v1",
    )?;
    next.offers[0]
        .set_manual_price(11_000)
        .map_err(|error| StorageError::new("MVP_MANUAL", error))?;
    let issued2 = proposals::issue(&storage, &mut next, false)?;
    require(
        issued2.total_kop == 42_000,
        "VERSION_TOTAL",
        "v2 total differs",
    )?;
    let version2 = next.version_id.unwrap_or_default();
    let stored2 = client::load(&storage, version2)?;
    let pdf2_path = directory.exports.join("client-v2.pdf");
    let receipt2 = crate::pdf::publish(&stored2.document, &pdf2_path)
        .map_err(|error| StorageError::new("CLIENT_PDF_V2", error))?;
    client::register(
        &storage,
        version2,
        &client::ExportReceipt {
            path: receipt2.path.clone(),
            sha256: receipt2.sha256,
            size_bytes: receipt2.size_bytes,
        },
    )?;
    let versions = proposals::versions(&storage, proposal)?;
    let exports_after_v2 = export_rows(&storage)?;
    require(
        versions
            .iter()
            .find(|version| version.id == version1)
            .is_some_and(|version| version.superseded_by == Some(version2))
            && std::fs::read(&pdf1_path)
                .map_err(|error| StorageError::new("CLIENT_PDF_READ", error.to_string()))?
                == pdf1_bytes
            && exports_before
                .iter()
                .all(|row| exports_after_v2.contains(row)),
        "VERSION_EXPORT_IMMUTABLE",
        "v1/export changed after v2",
    )?;
    let before_collision = std::fs::read(&pdf2_path)
        .map_err(|error| StorageError::new("CLIENT_PDF_READ", error.to_string()))?;
    require(
        crate::pdf::publish(&stored2.document, &pdf2_path).is_err()
            && std::fs::read(&pdf2_path)
                .map_err(|error| StorageError::new("CLIENT_PDF_READ", error.to_string()))?
                == before_collision,
        "PDF_NO_REPLACE",
        "Existing PDF was overwritten",
    )?;
    let text_before = std::fs::read(&text1_path)
        .map_err(|error| StorageError::new("CLIENT_TEXT_READ", error.to_string()))?;
    require(
        client::publish_text(&safe_text, &text1_path).is_err()
            && std::fs::read(&text1_path)
                .map_err(|error| StorageError::new("CLIENT_TEXT_READ", error.to_string()))?
                == text_before,
        "TEXT_NO_REPLACE",
        "Existing text was overwritten",
    )?;

    let mut long_document = stored1.document.clone();
    let template = long_document.groups[0].clone();
    long_document.groups = (0..30).map(|index| {
        let mut group = template.clone();
        group.raw = format!("LONG-UNICODE-{index:02}-ОЧЕНЬ-ДЛИННЫЙ-ИСХОДНЫЙ-НОМЕР-ABCDEFGHIJKLMNOPQRSTUVWXYZ");
        for line in &mut group.lines {
            line.name = format!("{}; строка {index}; дополнительный текст для многостраничной проверки Layout Unicode", line.name);
            line.number = format!("{}-LONG-{index:02}", line.number);
        }
        group
    }).collect();
    let long_path = directory.exports.join("layout-long.pdf");
    let long_receipt = crate::pdf::publish(&long_document, &long_path)
        .map_err(|error| StorageError::new("CLIENT_LAYOUT_PDF", error))?;
    require(
        long_receipt.pages >= 3,
        "CLIENT_LAYOUT_PAGES",
        "Full client model did not produce a multipage PDF",
    )?;

    let hist_ids: Vec<[u8; 16]> = (0..235).map(|_| new_uuid()).collect::<Result<_, _>>()?;
    storage.transact(move |transaction| {
        for (index, id) in hist_ids.into_iter().enumerate() {
            transaction.execute("INSERT INTO proposals(id, proposal_number, active_version_id, state, created_utc, updated_utc, client_name) VALUES(?1, ?2, NULL, ?3, ?4, ?4, ?5)", params![id.as_slice(), format!("HIST-{index:03}"), if index % 2 == 0 { "ISSUED" } else { "DRAFT" }, index as i64 + 1, if index % 2 == 0 { "History Client" } else { "Other Client" }])
                .map_err(|error| StorageError::sqlite("HISTORY_FIXTURE", error))?;
        }
        Ok(())
    })?;
    let filter = history::Filter {
        page_size: 100,
        ..Default::default()
    };
    let first = history::page(&storage, filter.clone(), None)?;
    let second = history::page(&storage, filter.clone(), first.next)?;
    let third = history::page(&storage, filter, second.next)?;
    require(
        first.rows.len() == 100
            && second.rows.len() == 100
            && third.rows.len() == 36
            && third.next.is_none(),
        "HISTORY_PAGINATION",
        "Keyset pages differ from 100/100/36",
    )?;
    require(
        history::page(
            &storage,
            history::Filter {
                page_size: 50,
                ..Default::default()
            },
            None,
        )?
        .rows
        .len()
            == 50
            && history::page(
                &storage,
                history::Filter {
                    page_size: 200,
                    ..Default::default()
                },
                None,
            )?
            .rows
            .len()
                == 200
            && history::page(
                &storage,
                history::Filter {
                    page_size: 1,
                    ..Default::default()
                },
                None,
            )
            .is_err(),
        "HISTORY_PAGE_SIZE",
        "Page size bounds failed",
    )?;
    let date = history::page(
        &storage,
        history::Filter {
            from_utc: Some(100),
            to_utc: Some(200),
            page_size: 200,
            ..Default::default()
        },
        None,
    )?;
    require(
        date.rows.len() == 100,
        "HISTORY_DATE_FILTER",
        "Date filter differs",
    )?;
    let client_filter = history::page(
        &storage,
        history::Filter {
            client: Some("History Client".to_string()),
            page_size: 200,
            ..Default::default()
        },
        None,
    )?;
    require(
        client_filter.rows.len() == 118,
        "HISTORY_CLIENT_FILTER",
        "Client filter differs",
    )?;
    let normalized = crate::numbers::normalize("CLIENT-A")
        .map_err(|error| StorageError::new("MVP_NUMBER", error))?;
    require(
        history::page(
            &storage,
            history::Filter {
                normalized: Some(normalized),
                page_size: 100,
                ..Default::default()
            },
            None,
        )?
        .rows
        .len()
            == 1
            && history::page(
                &storage,
                history::Filter {
                    supplier: Some("AUTO Supplier".to_string()),
                    page_size: 100,
                    ..Default::default()
                },
                None,
            )?
            .rows
            .len()
                == 1
            && history::page(
                &storage,
                history::Filter {
                    state: Some("ISSUED".to_string()),
                    page_size: 200,
                    ..Default::default()
                },
                None,
            )?
            .rows
            .len()
                == 119,
        "HISTORY_NUMBER_SUPPLIER_STATE",
        "Number/supplier/state filters differ",
    )?;
    require(
        client::load(&storage, version2)?.document.groups.len() == 3,
        "HISTORY_SELECTED_VERSION",
        "Selected version did not load its positions",
    )?;

    let commercial_before = commercial_rows(&storage, proposal)?;
    let export_hashes_before = export_rows(&storage)?;
    let ui_snapshot = storage.backup()?;
    std::fs::copy(&ui_snapshot, directory.exports.join("ui-with-contacts.db"))
        .map_err(|error| StorageError::new("UI_FIXTURE_COPY", error.to_string()))?;
    security::anonymize(&storage, proposal)?;
    let contacts: i64 = storage.reader().query_row("SELECT (SELECT count(*) FROM proposals WHERE id=?1 AND (client_name IS NOT NULL OR client_contact IS NOT NULL)) + (SELECT count(*) FROM proposal_versions WHERE proposal_id=?1 AND (contact_name IS NOT NULL OR contact_value IS NOT NULL)) + (SELECT count(*) FROM drafts WHERE proposal_id=?1 AND (contact_name IS NOT NULL OR contact_value IS NOT NULL))", [proposal.as_slice()], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("ANONYMIZE_CHECK", error))?;
    require(
        contacts == 0
            && commercial_rows(&storage, proposal)? == commercial_before
            && export_rows(&storage)? == export_hashes_before
            && std::fs::read(&pdf1_path)
                .map_err(|error| StorageError::new("CLIENT_PDF_READ", error.to_string()))?
                == pdf1_bytes,
        "ANONYMIZE_IMMUTABILITY",
        "Anonymization changed commercial/export/PDF data",
    )?;
    let anonymized_text = client::text(&client::load(&storage, version1)?.document)
        .map_err(|error| StorageError::new("CLIENT_TEXT", error))?;
    require(
        !anonymized_text.contains(NAME_MARKER) && !anonymized_text.contains(CONTACT_MARKER),
        "ANONYMIZE_NEW_VIEW",
        "New client view retained contacts",
    )?;
    let events: i64 = storage.reader().query_row("SELECT count(*) FROM proposal_events WHERE proposal_id=?1 AND event_type='CONTACT_ANONYMIZED'", [proposal.as_slice()], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("ANONYMIZE_EVENT_CHECK", error))?;
    require(
        events == 1,
        "ANONYMIZE_EVENT",
        "Anonymization event is absent",
    )?;

    let delete_id: Vec<u8> = storage
        .reader()
        .query_row(
            "SELECT id FROM proposals WHERE proposal_number='HIST-000'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("HISTORY_DELETE_FIXTURE", error))?;
    let delete_id: [u8; 16] = delete_id
        .as_slice()
        .try_into()
        .map_err(|_| StorageError::new("HISTORY_DELETE_FIXTURE", "Invalid UUID"))?;
    require(
        history::delete(&storage, delete_id, false).is_err(),
        "HISTORY_DELETE_CONFIRM",
        "History deletion lacked confirmation",
    )?;
    history::delete(&storage, delete_id, true)?;
    let deleted: i64 = storage
        .reader()
        .query_row(
            "SELECT count(*) FROM proposals WHERE id=?1",
            [delete_id.as_slice()],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("HISTORY_DELETE_CHECK", error))?;
    require(deleted == 0, "HISTORY_DELETE", "Selected history remained")?;
    if let Ok(mut log) = DiagnosticLog::open(&directory) {
        let _ = log.append(LogEvent::HistoryDeleted);
    }

    let clean_backup = storage.backup()?;
    for marker in [NAME_MARKER, CONTACT_MARKER, SECRET_MARKER] {
        require(
            !contains(&clean_backup, marker.as_bytes())?,
            "BACKUP_PLAINTEXT",
            &format!("New backup contains {marker}"),
        )?;
    }
    for path in [
        directory.logs.join("errors.log"),
        directory.logs.join("errors.prev.log"),
    ] {
        for marker in [NAME_MARKER, CONTACT_MARKER, SECRET_MARKER] {
            require(
                !contains(&path, marker.as_bytes())?,
                "LOG_PLAINTEXT",
                "Logs contain a secret/contact marker",
            )?;
        }
    }
    let diagnostic = security::diagnostic_preview(&storage)?;
    require(
        ![NAME_MARKER, CONTACT_MARKER, SECRET_MARKER]
            .iter()
            .any(|marker| diagnostic.contains(marker))
            && !diagnostic.contains("sklad.db"),
        "DIAGNOSTIC_REDACTION",
        "Diagnostic preview leaked data",
    )?;
    let diagnostic_path = directory.exports.join("diagnostic.txt");
    client::publish_text(&diagnostic, &diagnostic_path)
        .map_err(|error| StorageError::new("DIAGNOSTIC_WRITE", error))?;
    require(
        !contains(&diagnostic_path, SECRET_MARKER.as_bytes())?,
        "DIAGNOSTIC_FILE",
        "Diagnostic file contains a secret",
    )?;

    let before_full = storage.backup_paths()?;
    let before_hashes = before_full
        .iter()
        .map(|path| {
            std::fs::read(path).map(|bytes| crate::sha256::hex(&crate::sha256::digest(&bytes)))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| StorageError::new("BACKUP_HASH", error.to_string()))?;
    require(
        storage
            .backup_with_available(Some(0))
            .is_err_and(|error| error.code == "BACKUP_INSUFFICIENT_SPACE"),
        "BACKUP_DISK_FULL",
        "Injected disk full was accepted",
    )?;
    let after_full = storage.backup_paths()?;
    let after_hashes = after_full
        .iter()
        .map(|path| {
            std::fs::read(path).map(|bytes| crate::sha256::hex(&crate::sha256::digest(&bytes)))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| StorageError::new("BACKUP_HASH", error.to_string()))?;
    require(
        before_full == after_full && before_hashes == after_hashes,
        "BACKUP_DISK_FULL_PRESERVE",
        "Disk full changed previous backups",
    )?;
    for index in 0..7 {
        storage.save_setting(
            "organization_details",
            format!("Организация Unicode {index}"),
        )?;
        storage.backup()?;
    }
    require(
        storage.backup_paths()?.len() == 5,
        "BACKUP_ROTATION",
        "Backup rotation differs from five",
    )?;
    require(
        storage.backup_if_changed()?.is_none(),
        "BACKUP_UNCHANGED",
        "Unchanged DB created a backup",
    )?;
    storage.save_setting(
        "organization_details",
        "Организация перед восстановлением".to_string(),
    )?;
    let restore_point = storage.backup()?;
    storage.save_setting("organization_details", "AFTER-RESTORE".to_string())?;
    require(
        InstanceGuard::acquire(&directory).is_err(),
        "RESTORE_SECOND_INSTANCE",
        "Second instance acquired mutex",
    )?;
    let invalid_backup = directory.backups.join("invalid-copy.db");
    std::fs::write(&invalid_backup, b"not a sqlite backup")
        .map_err(|error| StorageError::new("BACKUP_INVALID_SETUP", error.to_string()))?;
    require(
        storage.restore(&invalid_backup).is_err()
            && storage.setting("organization_details")?.as_deref() == Some("AFTER-RESTORE"),
        "RESTORE_INVALID",
        "Invalid backup changed the working DB/connections",
    )?;
    storage.restore(&restore_point)?;
    require(
        storage.setting("organization_details")?.as_deref()
            == Some("Организация перед восстановлением"),
        "RESTORE_VALID",
        "Verified backup did not restore settings",
    )?;
    require(
        security::mark_unavailable_secrets(&storage)? == 0,
        "RESTORE_DPAPI_SAME_USER",
        "Same-user DPAPI secrets require reentry after restore",
    )?;

    let profile = "AUTO-API_KEY";
    storage.transact(|transaction| {
        transaction.execute("UPDATE protected_secrets SET ciphertext=zeroblob(64) WHERE profile_id='AUTO-API_KEY'", []).map_err(|error| StorageError::sqlite("DPAPI_FAILURE_SETUP", error))?;
        Ok(())
    })?;
    require(
        security::secret_requires_reentry(&storage, profile),
        "DPAPI_FAILURE",
        "Invalid ciphertext decrypted",
    )?;
    require(
        security::mark_unavailable_secrets(&storage)? == 1,
        "DPAPI_REENTRY_STATE",
        "Failed decrypt did not request reentry",
    )?;
    let reentry: String = storage
        .reader()
        .query_row(
            "SELECT state FROM sources WHERE credentials_profile='AUTO-API_KEY'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("DPAPI_REENTRY_READ", error))?;
    require(
        reentry == "Требуется повторный ввод доступа"
            && !history::page(
                &storage,
                history::Filter {
                    page_size: 50,
                    ..Default::default()
                },
                None,
            )?
            .rows
            .is_empty(),
        "DPAPI_HISTORY_AVAILABLE",
        "History was lost after decrypt failure",
    )?;

    let quick: String = storage
        .reader()
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("MVP_QUICK_CHECK", error))?;
    let tables: i64 = storage
        .reader()
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("MVP_TABLES", error))?;
    require(
        quick == "ok" && tables == 26,
        "MVP_SCHEMA",
        "Schema/integrity differs",
    )?;
    let schema: i64 = storage
        .reader()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("MVP_SCHEMA", error))?;
    require(schema == 5, "MVP_SCHEMA", "Schema is not 5")?;
    require(
        crate::http::network_operations() == 0,
        "MVP_NETWORK",
        "Offline MVP scenario invoked network transport",
    )?;
    let _ = autosave2;

    Ok(format!(
        "{{\"status\":\"PASS\",\"schema\":5,\"tables\":26,\"client_pdf\":\"{}\",\"client_pdf_v2\":\"{}\",\"client_text\":\"{}\",\"layout_pdf\":\"{}\",\"layout_pages\":{},\"diagnostic\":\"{}\",\"recovery_roundtrip\":true,\"recent_limit\":20,\"history_pages\":[100,100,36],\"history_filters\":[\"date\",\"number\",\"client\",\"state\",\"supplier\"],\"backup_rotation\":5,\"disk_full_preserved\":true,\"restore\":true,\"dpapi_roundtrip\":4,\"dpapi_reentry_on_invalid_ciphertext\":true,\"anonymized_commercial_immutable\":true,\"pdf_no_replace\":true,\"network_calls\":{},\"second_user\":\"NOT_RUN\",\"second_pc\":\"NOT_RUN\",\"benchmark\":\"NOT_RUN\"}}",
        path_json(&pdf1_path),
        path_json(&pdf2_path),
        path_json(&text1_path),
        path_json(&long_path),
        long_receipt.pages,
        path_json(&diagnostic_path),
        crate::http::network_operations()
    ))
}
