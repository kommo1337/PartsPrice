use std::path::Path;

use rusqlite::params;

use crate::analogs::{self, NewAnalogLink};
use crate::db::{Storage, StorageError};
use crate::input::{self, NumberType};
use crate::offers::{
    self, Availability, AvailabilityStatus, Delivery, DeliveryUnit, Group, MatchType, Offer,
    PriceBasis, PriceOrigin, SourceType, StockIssueState,
};
use crate::pricing::{self, PriceRule, RuleLevel};
use crate::proposals::{self, Draft, ProposalState};

pub fn run(reference: &Path, root: &Path) -> Result<String, StorageError> {
    let directory = crate::db::DataDirectory::create(root)?;
    let storage = Storage::open(directory)?;
    crate::stock::import(&storage, reference, None)?;

    analogs::create(
        &storage,
        link(
            "OPERATOR-A",
            "Toyota 17801-F0060",
            "operator catalog A-B",
            "REPLACEMENT",
        ),
    )?;
    analogs::create(
        &storage,
        link(
            "Toyota 17801-F0060",
            "JDJA-8ADFF",
            "operator catalog B-C",
            "REPLACEMENT",
        ),
    )?;
    let batch = input::parse("OPERATOR-A").map_err(|message| error("TEST_INPUT", &message))?;
    let direct = storage.stock_search_mode(&batch, NumberType::Oem, true)?;
    require(
        direct.rows.len() == 3 && direct.matched_groups == 1,
        "DIRECT_ANALOG_SEARCH",
        "A must have exactly the three direct B stock rows",
    )?;
    require(
        direct.rows.iter().all(|row| {
            row.match_type == "DIRECT_ANALOG"
                && row
                    .analog_provenance
                    .as_deref()
                    .is_some_and(|value| value.contains("operator catalog A-B"))
        }),
        "DIRECT_ANALOG_PROVENANCE",
        "Direct provenance is absent",
    )?;
    require(
        direct
            .rows
            .iter()
            .all(|row| row.offer.raw_number != "JDJA-8ADFF"),
        "NO_TRANSITIVE_ANALOG",
        "C appeared in the A search",
    )?;
    let links = analogs::list(&storage)?;
    require(
        links.len() == 2
            && links
                .iter()
                .all(|link| link.provenance == "OPERATOR" && !link.basis.is_empty()),
        "ANALOG_PROVENANCE",
        "Operator provenance was not retained",
    )?;
    require(
        !links
            .iter()
            .any(|link| link.source_raw == "Toyota 17801-F0060" && link.target_raw == "OPERATOR-A"),
        "NO_AUTOMATIC_REVERSE",
        "A reverse link was created",
    )?;
    let pairs = analogs::local_stock_pairs(&[
        ("1", "x", "OEM"),
        ("1", "x", "OEM"),
        ("2", "x", "OEM"),
        ("3", "x", "ANALOG"),
    ]);
    require(
        pairs.len() == 2 && pairs.iter().all(|pair| pair.1 == 2),
        "LOCAL_STOCK_PAIRS",
        "Self/different-type stock links were created",
    )?;

    analogs::create(
        &storage,
        link(
            "OPERATOR-A",
            "Toyota 17801-F0060",
            "conflicting catalog",
            "CONTRADICTED_TYPE",
        ),
    )?;
    let conflicts = analogs::list(&storage)?;
    require(
        conflicts.iter().filter(|link| link.conflict).count() >= 2,
        "ANALOG_CONFLICT",
        "Conflicting relation types were overwritten or hidden",
    )?;

    let source_id = storage.manual_source_id()?;
    let group_a = group(&batch.lines[0]);
    let provenance = analogs::operator_provenance(
        &storage,
        &group_a.normalized,
        NumberType::Oem,
        &crate::numbers::normalize("Toyota 17801-F0060")
            .map_err(|message| error("TEST_NUMBER", &message))?,
        "OEM",
        None,
    )?;
    let mismatched = Offer::manual(
        &group_a,
        source_id,
        "Mismatch supplier".to_string(),
        None,
        "UNRELATED-NUMBER".to_string(),
        "OEM".to_string(),
        "Mismatch".to_string(),
        MatchType::Exact,
        100,
        PriceBasis::PerUnit,
        1,
        Availability::stock(1),
        Delivery::unknown(),
        1,
        1,
        None,
        1,
        None,
        None,
        None,
    );
    require(
        mismatched.is_err(),
        "MATCH_NUMBER_MISMATCH",
        "Manual EXACT accepted a different normalized number",
    )?;
    let mut manual = manual_offer(
        &group_a,
        source_id,
        "Toyota 17801-F0060",
        10_000,
        PriceBasis::PerUnit,
        1,
        "5",
        1,
        1,
        Some("OFFER-1"),
    )?;
    manual.match_type = MatchType::DirectAnalog;
    manual.analog_provenance = Some(provenance);
    require(
        manual
            .analog_provenance
            .as_deref()
            .is_some_and(|value| value.contains("OPERATOR")),
        "MANUAL_ANALOG_PROVENANCE",
        "Manual analog lost its operator basis",
    )?;
    let mut online = manual.clone();
    online.source_type = SourceType::OnlineApi;
    require(
        !manual.api_order_eligible() && online.api_order_eligible(),
        "MANUAL_ORDER_BOUNDARY",
        "Manual source acquired API order eligibility",
    )?;
    online.source_type = SourceType::OnlineHtml;
    require(
        !online.api_order_eligible(),
        "HTML_ORDER_BOUNDARY",
        "HTML source acquired API order eligibility",
    )?;
    online.source_type = SourceType::OnlineApi;
    online.currency = "USD".to_string();
    require(
        !online.api_order_eligible(),
        "CURRENCY_ORDER_BOUNDARY",
        "Non-RUB row retained API eligibility",
    )?;
    online.currency = "RUB".to_string();
    online.minimum_order_qty = -1;
    require(
        !online.api_order_eligible(),
        "MOQ_ORDER_BOUNDARY",
        "Negative MOQ retained API eligibility",
    )?;
    online.minimum_order_qty = 1;
    online.order_step_qty = 0;
    require(
        !online.api_order_eligible(),
        "STEP_ORDER_BOUNDARY",
        "Zero step retained API eligibility",
    )?;
    require(
        analogs::operator_provenance(
            &storage,
            &group_a.normalized,
            NumberType::Oem,
            &crate::numbers::normalize("JDJA-8ADFF")
                .map_err(|message| error("TEST_NUMBER", &message))?,
            "OEM",
            None,
        )
        .is_err(),
        "MANUAL_ANALOG_LINK_REQUIRED",
        "Manual A-C analog was accepted without a direct link",
    )?;

    for (raw, status, exact, lower) in [
        ("0", AvailabilityStatus::OutOfStock, Some(0), None),
        ("5", AvailabilityStatus::InStock, Some(5), None),
        ("мало", AvailabilityStatus::InStock, None, None),
        (">10", AvailabilityStatus::InStock, None, Some(11)),
        ("", AvailabilityStatus::Unknown, None, None),
    ] {
        let availability =
            Availability::parse(raw).map_err(|message| error("AVAILABILITY_TEST", &message))?;
        require(
            availability.status == status
                && availability.exact == exact
                && availability.lower_bound == lower,
            "AVAILABILITY_TEST",
            "Availability mapping differs from DATA-027",
        )?;
    }
    let hours = Delivery::new(
        DeliveryUnit::Hours,
        Some(2),
        Some(4),
        Some("2-4h".to_string()),
    )
    .map_err(|message| error("DELIVERY_TEST", &message))?;
    let days = Delivery::new(
        DeliveryUnit::CalendarDays,
        Some(1),
        Some(1),
        Some("1d".to_string()),
    )
    .map_err(|message| error("DELIVERY_TEST", &message))?;
    let business = Delivery::new(
        DeliveryUnit::BusinessDays,
        Some(1),
        Some(1),
        Some("1bd".to_string()),
    )
    .map_err(|message| error("DELIVERY_TEST", &message))?;
    let unknown = Delivery::unknown();
    require(
        hours.compare(&days) == std::cmp::Ordering::Less
            && days.passes(24, DeliveryUnit::Hours)
            && !business.passes(24, DeliveryUnit::Hours)
            && unknown.compare(&business) == std::cmp::Ordering::Greater
            && !unknown.passes(99, DeliveryUnit::Unknown),
        "DELIVERY_TEST",
        "Delivery comparison/filter is invalid",
    )?;

    let duplicate = manual.clone();
    let mut conflict = manual.clone();
    conflict.minimum_order_qty = 2;
    let mut other_id = manual.clone();
    other_id.supplier_offer_id = Some("OFFER-2".to_string());
    let mut dedup_rows = vec![manual.clone(), duplicate, conflict, other_id];
    offers::dedup(&mut dedup_rows).map_err(|message| error("DEDUP_TEST", &message))?;
    require(
        dedup_rows.len() == 3
            && dedup_rows[0].duplicate_count == 2
            && dedup_rows
                .iter()
                .filter(|offer| offer.duplicate_conflict)
                .count()
                == 2,
        "DEDUP_TEST",
        "Offer ID conflict or independent IDs were merged incorrectly",
    )?;
    let mut identical = vec![manual.clone(), manual.clone()];
    identical[1].supplier_offer_id = None;
    identical[0].supplier_offer_id = None;
    offers::dedup(&mut identical).map_err(|message| error("DEDUP_TEST", &message))?;
    require(
        identical.len() == 1 && identical[0].duplicate_count == 2,
        "DEDUP_IDENTICAL",
        "Identical offers were not counted",
    )?;
    let mut attempts = vec![manual.clone(), manual.clone()];
    attempts[0].supplier_offer_id = None;
    attempts[1].supplier_offer_id = None;
    attempts[1].source_attempt_id = [77; 16];
    offers::dedup(&mut attempts).map_err(|message| error("DEDUP_TEST", &message))?;
    require(
        attempts.len() == 2,
        "DEDUP_ATTEMPT",
        "Different source attempts were merged",
    )?;

    let factory = pricing::load_rules(&storage)?;
    require(
        factory.len() == 1
            && factory[0].level == RuleLevel::Global
            && factory[0].margin_bp == 0
            && factory[0].round_step_kop == 0,
        "FACTORY_RULE",
        "Factory zero markup is absent",
    )?;
    pricing::recalculate(&mut manual, &factory, false)
        .map_err(|message| error("FACTORY_RULE", &message))?;
    require(
        manual.sale_price_kop == Some(10_000) && manual.price_origin == PriceOrigin::Rule,
        "FACTORY_RULE",
        "Factory sale differs from purchase",
    )?;
    let mut non_rub = manual.clone();
    non_rub.currency = "USD".to_string();
    require(
        pricing::recalculate(&mut non_rub, &factory, false).is_err()
            && non_rub.sale_price_kop.is_none(),
        "NON_RUB_RECALC",
        "Non-RUB row entered automatic pricing",
    )?;
    let mut formula = rule(RuleLevel::Global, 0, None, 1_000, 150, 25, 100);
    formula.supplier = None;
    require(
        pricing::calculate(1_000, &formula).map_err(|message| error("FORMULA_TEST", &message))?
            == 1_200,
        "FORMULA_TEST",
        "min/fixed/round formula failed",
    )?;
    formula.margin_bp = 100;
    formula.minimum_kop = 0;
    formula.fixed_kop = 0;
    formula.round_step_kop = 0;
    require(
        pricing::calculate(50, &formula).map_err(|message| error("HALF_UP_TEST", &message))? == 51,
        "HALF_UP_TEST",
        "C=50, M=1% did not produce 51 kop",
    )?;
    let parsed_decimals = (
        pricing::parse_money("123,45"),
        pricing::parse_percent("1,23"),
        pricing::parse_percent("10000.00"),
    );
    require(
        parsed_decimals == (Ok(12_345), Ok(123), Ok(1_000_000)),
        "MONEY_PARSE",
        "Exact decimal parsing failed",
    )?;
    for invalid in ["-1", "1e2", "1.234", "1.2.3", ""] {
        require(
            pricing::parse_money(invalid).is_err(),
            "MONEY_PARSE_REJECT",
            "Invalid money token was accepted",
        )?;
    }
    require(
        pricing::calculate(0, &formula).is_err()
            && pricing::calculate(i64::MAX, &formula).is_err()
            && i128::MAX.checked_add(1).is_none(),
        "MONEY_OVERFLOW",
        "Zero/overflow was not rejected",
    )?;

    let global = rule(RuleLevel::Global, 0, None, 0, 0, 0, 0);
    let mut source = rule(RuleLevel::Source, 0, None, 100, 0, 0, 0);
    source.source_id = Some(source_id);
    let mut supplier = rule(RuleLevel::Supplier, 0, None, 200, 0, 0, 0);
    supplier.supplier = Some(manual.supplier.clone());
    require(
        pricing::resolve_rule(&manual, &[global.clone(), source.clone(), supplier.clone()])
            .map_err(|message| error("RULE_PRIORITY", &message))?
            .level
            == RuleLevel::Supplier,
        "RULE_PRIORITY",
        "Supplier did not take priority",
    )?;
    supplier.from_kop = 20_000;
    require(
        pricing::resolve_rule(&manual, &[global.clone(), source.clone(), supplier.clone()])
            .map_err(|message| error("RULE_FALLBACK", &message))?
            .level
            == RuleLevel::Source,
        "RULE_FALLBACK",
        "Supplier gap did not fall back to source",
    )?;
    source.from_kop = 20_000;
    require(
        pricing::resolve_rule(&manual, &[global.clone(), source.clone(), supplier])
            .map_err(|message| error("RULE_FALLBACK", &message))?
            .level
            == RuleLevel::Global,
        "RULE_FALLBACK",
        "Source gap did not fall back to global",
    )?;
    require(
        pricing::resolve_rule(&manual, &[]).is_err(),
        "NO_RULE",
        "Full rule gap produced zero markup",
    )?;
    require(
        pricing::parse_rule_lines(
            "0;1,00;1,25;0;0;0\n1,00;;0;0;0;0",
            RuleLevel::Global,
            None,
            None,
        )
        .is_ok(),
        "RULE_EDITOR",
        "Valid ranges were rejected",
    )?;
    require(
        pricing::parse_rule_lines("0;;0;0;0;0\n50;;0;0;0;0", RuleLevel::Global, None, None)
            .is_err(),
        "RULE_OVERLAP",
        "Overlapping ranges were accepted",
    )?;

    let package_group = test_group(20, "PACKAGE", 5);
    let mut package = manual_offer(
        &package_group,
        source_id,
        "PACKAGE-B",
        1_000,
        PriceBasis::PerPackage,
        2,
        "100",
        2,
        2,
        None,
    )?;
    pricing::recalculate(&mut package, &factory, false)
        .map_err(|message| error("PACKAGE_PRICE", &message))?;
    let plan =
        pricing::quantity_plan(&package, 5).map_err(|message| error("PACKAGE_PLAN", &message))?;
    require(
        plan.order_qty == 4 && plan.actual_items == 8 && plan.correction_required,
        "PACKAGE_PLAN",
        "MOQ/step/package plan is invalid",
    )?;
    require(
        pricing::apply_quantity_plan(&mut package, 5, false, false).is_err(),
        "PACKAGE_CONFIRM",
        "Package correction was applied without confirmation",
    )?;
    pricing::apply_quantity_plan(&mut package, 5, true, false)
        .map_err(|message| error("PACKAGE_CONFIRM", &message))?;
    require(
        pricing::line_total(&package).map_err(|message| error("PACKAGE_TOTAL", &message))? == 4_000,
        "PACKAGE_TOTAL",
        "Package total is invalid",
    )?;
    let rational_prices = (
        pricing::approximate_unit_price(1_000, 3),
        pricing::compare_unit_price(1_000, 3, 333, 1),
    );
    require(
        rational_prices
            == (
                Ok("≈3.33 RUB/шт.".to_string()),
                Ok(std::cmp::Ordering::Greater),
            ),
        "RATIONAL_PRICE",
        "Rational package comparison failed",
    )?;
    let partial_group = test_group(21, "PARTIAL", 5);
    let mut partial = manual_offer(
        &partial_group,
        source_id,
        "PARTIAL-B",
        100,
        PriceBasis::PerUnit,
        1,
        "2",
        1,
        1,
        None,
    )?;
    let partial_plan =
        pricing::quantity_plan(&partial, 5).map_err(|message| error("PARTIAL_PLAN", &message))?;
    require(
        partial_plan.order_qty == 2 && partial_plan.shortage == Some(3),
        "PARTIAL_PLAN",
        "Partial quantity was not explicit",
    )?;
    require(
        pricing::apply_quantity_plan(&mut partial, 5, true, false).is_err(),
        "PARTIAL_CONFIRM",
        "Partial offer was accepted without confirmation",
    )?;
    pricing::apply_quantity_plan(&mut partial, 5, true, true)
        .map_err(|message| error("PARTIAL_CONFIRM", &message))?;
    let mut unknown_basis = partial.clone();
    unknown_basis.basis = PriceBasis::Unknown;
    require(
        pricing::quantity_plan(&unknown_basis, 1).is_err()
            && pricing::recalculate(&mut unknown_basis, &factory, false).is_err(),
        "UNKNOWN_BASIS",
        "Unknown basis entered automatic calculation",
    )?;

    package
        .set_manual_price(1_234)
        .map_err(|message| error("MANUAL_PRICE", &message))?;
    pricing::recalculate(&mut package, std::slice::from_ref(&global), false)
        .map_err(|message| error("MANUAL_PRICE", &message))?;
    require(
        package.sale_price_kop == Some(1_234),
        "MANUAL_PRICE",
        "Manual price changed without explicit command",
    )?;
    pricing::recalculate(&mut package, &[global], true)
        .map_err(|message| error("MANUAL_PRICE_RECALC", &message))?;
    require(
        package.price_origin == PriceOrigin::Rule && package.sale_price_kop == Some(1_000),
        "MANUAL_PRICE_RECALC",
        "Explicit supplier manual recalculation failed",
    )?;

    let g1 = test_group(30, "G1", 2);
    let g2 = test_group(31, "G2", 1);
    let g3 = test_group(32, "G3", 1);
    let mut rows = Vec::new();
    for (group, numbers) in [(&g1, vec!["A1", "A2", "A3"]), (&g2, vec!["B1", "B2"])] {
        for (index, number) in numbers.iter().enumerate() {
            rows.push(manual_offer(
                group,
                source_id,
                number,
                if group.id == g1.id {
                    1_000 - index as i64 * 100
                } else {
                    2_000 + index as i64 * 100
                },
                PriceBasis::PerUnit,
                1,
                "20",
                1,
                1,
                None,
            )?);
        }
    }
    pricing::recalculate_all(&mut rows, &factory, false);
    for (index, group) in [(0, &g1), (3, &g2)] {
        rows[index].primary = true;
        pricing::apply_quantity_plan(&mut rows[index], group.requested_qty, false, false)
            .map_err(|message| error("PRIMARY_PLAN", &message))?;
    }
    let total =
        pricing::checked_total(rows.iter()).map_err(|message| error("PROPOSAL_TOTAL", &message))?;
    require(
        total == (4_000, 2) && rows[2].sale_price_kop < rows[0].sale_price_kop && !rows[2].primary,
        "PROPOSAL_TOTAL",
        "Alternatives were summed or late cheaper row changed primary",
    )?;
    let mut draft = Draft::new(vec![g1.clone(), g2.clone(), g3.clone()], rows);
    draft.client_name = Some("PERSONAL_MARKER".to_string());
    let summary =
        proposals::summary(&draft).map_err(|message| error("PROPOSAL_SUMMARY", &message))?;
    require(
        summary.total_kop == 4_000
            && summary.selected_groups == 2
            && summary.group_count == 3
            && summary.warning.is_some(),
        "INCOMPLETE_TOTAL",
        "Incomplete proposal warning is absent",
    )?;
    proposals::save(&storage, &mut draft)?;
    let proposal_id = draft.proposal_id.unwrap_or_default();
    require(
        proposals::state(&storage, proposal_id)? == ProposalState::Draft
            && proposals::transition(&storage, proposal_id, ProposalState::Ordered).is_err(),
        "DRAFT_STATE",
        "Draft became issued or forbidden transition passed",
    )?;
    let issued_summary = proposals::issue(&storage, &mut draft, false)?;
    require(
        issued_summary.total_kop == 4_000,
        "ISSUE_TOTAL",
        "Issue changed selected total",
    )?;
    let v1 = draft.version_id.unwrap_or_default();
    let snapshot_v1: String = storage
        .reader()
        .query_row(
            "SELECT commercial_snapshot_json FROM proposal_versions WHERE id=?1",
            [v1.as_slice()],
            |row| row.get(0),
        )
        .map_err(|value| StorageError::sqlite("TEST_SNAPSHOT", value))?;
    let validity: (i64, i64) = storage
        .reader()
        .query_row(
            "SELECT issued_utc, valid_until_utc FROM proposal_versions WHERE id=?1",
            [v1.as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|value| StorageError::sqlite("TEST_VALIDITY", value))?;
    require(
        validity.1 - validity.0 == 86_400_000,
        "VALIDITY_DEFAULT",
        "Default validity is not 24 hours",
    )?;
    require(
        proposals::is_expired(Some(10), 10)
            && !proposals::is_expired(Some(11), 10)
            && !proposals::is_expired(None, i64::MAX),
        "EXPIRY_BOUNDARY",
        "Expiry boundary is invalid",
    )?;
    let export_id = crate::db::new_uuid()?;
    storage.transact(move |transaction| {
        transaction.execute("INSERT INTO export_records(id, version_id, path, sha256, created_utc) VALUES(?1, ?2, 'fixture.pdf', ?3, 1)", params![export_id.as_slice(), v1.as_slice(), [7u8; 32].as_slice()]).map_err(|value| StorageError::sqlite("TEST_EXPORT", value))?;
        Ok(())
    })?;

    let replacement = pricing::parse_rule_lines("0;;10;0;0;0", RuleLevel::Global, None, None)
        .map_err(|message| error("RULE_REPLACE", &message))?;
    pricing::replace_rules(&storage, RuleLevel::Global, None, None, replacement)?;
    let unchanged: String = storage
        .reader()
        .query_row(
            "SELECT commercial_snapshot_json FROM proposal_versions WHERE id=?1",
            [v1.as_slice()],
            |row| row.get(0),
        )
        .map_err(|value| StorageError::sqlite("TEST_SNAPSHOT", value))?;
    require(
        unchanged == snapshot_v1,
        "ISSUED_RULE_IMMUTABLE",
        "Rule change rewrote issued v1",
    )?;
    let mut next = proposals::create_next_version(&storage, &draft)?;
    let active_before: Vec<u8> = storage
        .reader()
        .query_row(
            "SELECT active_version_id FROM proposals WHERE id=?1",
            [proposal_id.as_slice()],
            |row| row.get(0),
        )
        .map_err(|value| StorageError::sqlite("TEST_ACTIVE", value))?;
    require(
        active_before == v1 && next.version_number == 2,
        "NEXT_DRAFT_ACTIVE",
        "New draft replaced active v1 before issue",
    )?;
    next.offers[0]
        .set_manual_price(2_222)
        .map_err(|message| error("NEXT_MANUAL", &message))?;
    proposals::issue(&storage, &mut next, false)?;
    let versions = proposals::versions(&storage, proposal_id)?;
    require(
        versions.len() == 2
            && versions[0].superseded_by == Some(versions[1].id)
            && versions[1].active,
        "VERSION_SUPERSEDE",
        "v1/v2 supersession is invalid",
    )?;
    let after_v2: String = storage
        .reader()
        .query_row(
            "SELECT commercial_snapshot_json FROM proposal_versions WHERE id=?1",
            [v1.as_slice()],
            |row| row.get(0),
        )
        .map_err(|value| StorageError::sqlite("TEST_SNAPSHOT", value))?;
    require(
        after_v2 == snapshot_v1,
        "VERSION_IMMUTABLE",
        "Issuing v2 changed v1",
    )?;
    let immutable_attempt = storage.transact(move |transaction| {
        transaction
            .execute(
                "UPDATE proposal_versions SET commercial_snapshot_json='{}' WHERE id=?1",
                [v1.as_slice()],
            )
            .map_err(|value| StorageError::sqlite("EXPECTED_IMMUTABLE", value))?;
        Ok(())
    });
    require(
        immutable_attempt.is_err(),
        "VERSION_TRIGGER",
        "Direct update of issued v1 passed",
    )?;
    let export_attempt = storage.transact(move |transaction| {
        transaction
            .execute(
                "UPDATE export_records SET sha256=?2 WHERE version_id=?1",
                params![v1.as_slice(), [8u8; 32].as_slice()],
            )
            .map_err(|value| StorageError::sqlite("EXPECTED_EXPORT_IMMUTABLE", value))?;
        Ok(())
    });
    require(
        export_attempt.is_err(),
        "EXPORT_IMMUTABLE",
        "Export hash record was mutable",
    )?;
    proposals::transition(&storage, proposal_id, ProposalState::OptionSelected)?;

    let stock_row = direct.rows[0].clone();
    let mut stock_offer = Offer::from_stock(&stock_row, direct.search_id)
        .map_err(|message| error("STOCK_OFFER", &message))?;
    stock_offer.in_proposal = true;
    stock_offer.primary = true;
    stock_offer
        .set_manual_price(0)
        .map_err(|message| error("STOCK_ZERO", &message))?;
    pricing::apply_quantity_plan(&mut stock_offer, 1, false, false)
        .map_err(|message| error("STOCK_PLAN", &message))?;
    require(
        !stock_offer.api_order_eligible()
            && pricing::margin_label(&stock_offer) == "Маржа неизвестна",
        "STOCK_COMMERCIAL",
        "Stock entered supplier order or acquired margin",
    )?;
    let mut stock_manual = stock_offer.clone();
    pricing::recalculate(&mut stock_manual, &pricing::load_rules(&storage)?, true)
        .map_err(|message| error("STOCK_MANUAL_RECALC", &message))?;
    require(
        stock_manual.sale_price_kop == Some(0) && stock_manual.price_origin == PriceOrigin::Manual,
        "STOCK_MANUAL_RECALC",
        "Supplier recalculation changed stock MANUAL",
    )?;
    let mut stock_draft = Draft::new(vec![group_a.clone()], vec![stock_offer]);
    require(
        proposals::issue(&storage, &mut stock_draft, false).is_err(),
        "STOCK_ZERO_CONFIRM",
        "Zero stock sale was issued without document confirmation",
    )?;
    proposals::issue(&storage, &mut stock_draft, true)?;
    let stock_proposal = stock_draft.proposal_id.unwrap_or_default();
    require(
        proposals::state(&storage, stock_proposal)? == ProposalState::Issued
            && proposals::transition(&storage, stock_proposal, ProposalState::Closed).is_err(),
        "STOCK_STATE",
        "Stock-only proposal became ordered or closed before stock issue",
    )?;
    proposals::mark_stock_issued(&storage, stock_proposal, group_a.id)?;
    proposals::transition(&storage, stock_proposal, ProposalState::Closed)?;

    let mixed_stock_row = direct.rows[1].clone();
    let mut mixed_stock = Offer::from_stock(&mixed_stock_row, direct.search_id)
        .map_err(|message| error("MIXED_STOCK", &message))?;
    mixed_stock.in_proposal = true;
    mixed_stock.primary = true;
    mixed_stock
        .set_manual_price(12_345)
        .map_err(|message| error("MIXED_STOCK", &message))?;
    pricing::apply_quantity_plan(&mut mixed_stock, 1, false, false)
        .map_err(|message| error("MIXED_STOCK", &message))?;
    let manual_group = test_group(40, "MIXED-MANUAL", 1);
    let mut mixed_manual = manual_offer(
        &manual_group,
        source_id,
        "MIXED-B",
        500,
        PriceBasis::PerUnit,
        1,
        "5",
        1,
        1,
        None,
    )?;
    mixed_manual.primary = true;
    pricing::recalculate(&mut mixed_manual, &pricing::load_rules(&storage)?, false)
        .map_err(|message| error("MIXED_MANUAL", &message))?;
    pricing::apply_quantity_plan(&mut mixed_manual, 1, false, false)
        .map_err(|message| error("MIXED_MANUAL", &message))?;
    let mut mixed = Draft::new(vec![group_a, manual_group], vec![mixed_stock, mixed_manual]);
    proposals::issue(&storage, &mut mixed, false)?;
    let mixed_id = mixed.proposal_id.unwrap_or_default();
    require(
        proposals::transition(&storage, mixed_id, ProposalState::Closed).is_err(),
        "MIXED_CLOSE_GUARD",
        "Mixed proposal closed with pending stock work",
    )?;
    proposals::mark_stock_issued(&storage, mixed_id, mixed_stock_row.group_id)?;
    proposals::transition(&storage, mixed_id, ProposalState::Closed)?;

    let quick: String = storage
        .reader()
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|value| StorageError::sqlite("TEST_QUICK", value))?;
    let fk = storage
        .reader()
        .prepare("PRAGMA foreign_key_check")
        .map_err(|value| StorageError::sqlite("TEST_FK", value))?
        .query([])
        .map_err(|value| StorageError::sqlite("TEST_FK", value))?
        .next()
        .map_err(|value| StorageError::sqlite("TEST_FK", value))?
        .is_some();
    require(
        quick == "ok" && !fk,
        "SQLITE_INTEGRITY",
        "Commercial self-test left inconsistent SQLite",
    )?;
    let log =
        std::fs::read_to_string(storage.directory.logs.join("errors.log")).unwrap_or_default();
    require(
        log.contains("PROPOSAL_TRANSITION_REJECTED") && !log.contains("PERSONAL_MARKER"),
        "STATE_LOG",
        "Rejected transition was not logged safely",
    )?;

    Ok("{\"status\":\"PASS\",\"schema\":4,\"direct_analog_rows\":3,\"transitive_blocked\":true,\"reverse_blocked\":true,\"provenance_conflicts\":true,\"availability\":true,\"delivery\":true,\"dedup\":true,\"factory_zero_markup\":true,\"integer_formula\":true,\"non_rub_rejected\":true,\"match_mismatch_rejected\":true,\"expiry_boundary\":true,\"stock_manual_recalc_preserved\":true,\"rule_priority_fallback\":true,\"package_moq_partial\":true,\"selected_total_kop\":4000,\"incomplete_warning\":true,\"version_immutability\":true,\"export_immutability\":true,\"stock_zero_confirmation\":true,\"stock_axis\":true,\"mixed_close_guard\":true,\"quick_check\":\"ok\",\"foreign_key_violations\":0}".to_string())
}

fn link(source: &str, target: &str, basis: &str, relation: &str) -> NewAnalogLink {
    NewAnalogLink {
        source_raw: source.to_string(),
        source_type: "OEM".to_string(),
        source_brand: None,
        target_raw: target.to_string(),
        target_type: "OEM".to_string(),
        target_brand: None,
        relation_type: relation.to_string(),
        basis: basis.to_string(),
        observed_utc: 1_700_000_000_000,
    }
}

fn group(line: &input::RequestLine) -> Group {
    Group {
        id: line.group_id,
        source_line: line.source_line,
        raw: line.raw.clone(),
        normalized: line.normalized.clone(),
        selected_type: NumberType::Oem,
        requested_qty: line.quantity,
        stock_issue_state: StockIssueState::None,
    }
}

fn test_group(line: usize, raw: &str, quantity: i64) -> Group {
    Group {
        id: crate::db::new_uuid().unwrap_or([line as u8; 16]),
        source_line: line,
        raw: raw.to_string(),
        normalized: raw.to_lowercase(),
        selected_type: NumberType::Oem,
        requested_qty: quantity,
        stock_issue_state: StockIssueState::None,
    }
}

#[allow(clippy::too_many_arguments)]
fn manual_offer(
    group: &Group,
    source: [u8; 16],
    number: &str,
    price: i64,
    basis: PriceBasis,
    package: i64,
    availability: &str,
    moq: i64,
    step: i64,
    offer_id: Option<&str>,
) -> Result<Offer, StorageError> {
    let normalized =
        crate::numbers::normalize(number).map_err(|message| error("TEST_NUMBER", &message))?;
    let match_type = if normalized == group.normalized {
        if group.selected_type == NumberType::Auto {
            MatchType::NumberMatchUnknownType
        } else {
            MatchType::Exact
        }
    } else {
        MatchType::SourceReplacementUnknown
    };
    Offer::manual(
        group,
        source,
        "Тестовый ручной поставщик".to_string(),
        Some("Brand".to_string()),
        number.to_string(),
        "OEM".to_string(),
        format!("Деталь {number}"),
        match_type,
        price,
        basis,
        package,
        Availability::parse(availability)
            .map_err(|message| error("TEST_AVAILABILITY", &message))?,
        Delivery::new(
            DeliveryUnit::Hours,
            Some(1),
            Some(2),
            Some("1-2h".to_string()),
        )
        .map_err(|message| error("TEST_DELIVERY", &message))?,
        moq,
        step,
        Some("Manual warehouse".to_string()),
        1_700_000_000_000,
        None,
        Some("test fixture".to_string()),
        offer_id.map(str::to_string),
    )
    .map_err(|message| error("TEST_MANUAL", &message))
}

fn rule(
    level: RuleLevel,
    from: i64,
    to: Option<i64>,
    margin: i64,
    minimum: i64,
    fixed: i64,
    round: i64,
) -> PriceRule {
    PriceRule {
        id: [1; 16],
        level,
        source_id: None,
        supplier: None,
        from_kop: from,
        to_kop: to,
        margin_bp: margin,
        minimum_kop: minimum,
        fixed_kop: fixed,
        round_step_kop: round,
    }
}

fn require(condition: bool, code: &'static str, message: &str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(error(code, message))
    }
}

fn error(code: &'static str, message: &str) -> StorageError {
    StorageError {
        code,
        message: message.to_string(),
    }
}
