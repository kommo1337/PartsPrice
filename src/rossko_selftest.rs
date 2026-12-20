use std::cell::RefCell;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::coordinator::{Cancellation, Completion, NumberQuery};
use crate::db::{DataDirectory, Storage, StorageError};
use crate::input::NumberType;
use crate::offers::{AvailabilityStatus, DeliveryUnit, Group, MatchType, Offer, PriceBasis};
use crate::response::ResponseContext;

fn require(condition: bool, code: &'static str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(StorageError::new(code, "Rossko self-test assertion failed"))
    }
}

fn group(raw: &str) -> Result<Group, StorageError> {
    let batch =
        crate::input::parse(raw).map_err(|error| StorageError::new("ROSSKO_FIXTURE", error))?;
    let line = &batch.lines[0];
    Ok(Group {
        id: line.group_id,
        source_line: line.source_line,
        raw: line.raw.clone(),
        normalized: line.normalized.clone(),
        selected_type: NumberType::Auto,
        requested_qty: 1,
        stock_issue_state: crate::offers::StockIssueState::None,
    })
}

fn checkout(bytes: &[u8]) -> Result<crate::rossko::CheckoutSelection, String> {
    let groups = Vec::new();
    let queries = Vec::new();
    let rules = Vec::new();
    let cancel = Cancellation::new();
    let context = ResponseContext {
        search_id: [0; 16],
        source_attempt_id: [0; 16],
        source_id: [8; 16],
        source_name: "Rossko",
        groups: &groups,
        queries: &queries,
        rules: &rules,
        allowed_url_hosts: &[],
        deadline: Instant::now() + Duration::from_secs(5),
        cancel: &cancel,
    };
    crate::rossko::parse_checkout(bytes, &context)
}

fn parse(
    storage: &Storage,
    bytes: &[u8],
    duplicate_groups: bool,
) -> Result<(Vec<Offer>, Completion), String> {
    let first = group("FB3119").map_err(|error| error.to_string())?;
    let mut groups = vec![first];
    if duplicate_groups {
        groups.push(group("FB3119").map_err(|error| error.to_string())?);
    }
    let mut query = NumberQuery::exact(&groups[0]);
    if duplicate_groups {
        query.group_ids.push(groups[1].id);
    }
    let queries = vec![query];
    let rules = crate::pricing::load_rules(storage).map_err(|error| error.to_string())?;
    let cancel = Cancellation::new();
    let context = ResponseContext {
        search_id: [7; 16],
        source_attempt_id: [9; 16],
        source_id: [8; 16],
        source_name: "Rossko",
        groups: &groups,
        queries: &queries,
        rules: &rules,
        allowed_url_hosts: &[],
        deadline: Instant::now() + Duration::from_secs(5),
        cancel: &cancel,
    };
    let rows = RefCell::new(Vec::new());
    let emit = |batch: Vec<Offer>| rows.borrow_mut().extend(batch);
    let completion = crate::rossko::parse_search(bytes, &context, &queries[0], &emit)?;
    Ok((rows.into_inner(), completion))
}

fn checkout_fixture() -> &'static str {
    r#"<?xml version="1.0"?><soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ros="https://api.rossko.ru/"><soapenv:Body><ros:GetCheckoutDetailsResponse><ros:CheckoutDetailsResult><ros:success>true</ros:success><ros:DeliveryType><ros:delivery><ros:id>000000002</ros:id><ros:name>Курьерская доставка</ros:name></ros:delivery></ros:DeliveryType><ros:DeliveryAddress><ros:address><ros:id>254889</ros:id><ros:city></ros:city><ros:street>hidden</ros:street><ros:Delivery><ros:ids><ros:id>000000002</ros:id></ros:ids></ros:Delivery></ros:address></ros:DeliveryAddress></ros:CheckoutDetailsResult></ros:GetCheckoutDetailsResponse></soapenv:Body></soapenv:Envelope>"#
}

fn search_fixture() -> String {
    r#"<?xml version="1.0"?><soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ros="https://api.rossko.ru/"><soapenv:Body><ros:GetSearchResponse><ros:SearchResult><ros:success>true</ros:success><ros:PartsList><ros:Part><ros:guid>NSII0026235889</ros:guid><ros:brand>SUFIX</ros:brand><ros:partnumber>FB-3119</ros:partnumber><ros:name>Ремень</ros:name><ros:stocks><ros:stock><ros:id>S1</ros:id><ros:price>123.45</ros:price><ros:count>2</ros:count><ros:multiplicity>1</ros:multiplicity><ros:delivery>3</ros:delivery><ros:description>Центральный склад</ros:description><ros:deliveryStart>2026-12-21T10:00:00</ros:deliveryStart></ros:stock><ros:stock><ros:id>S2</ros:id><ros:price>100</ros:price><ros:count>0</ros:count><ros:multiplicity>1</ros:multiplicity><ros:delivery>0</ros:delivery></ros:stock></ros:stocks><ros:crosses><ros:Part><ros:guid>C1</ros:guid><ros:brand>LYNXauto</ros:brand><ros:partnumber>6PK0893</ros:partnumber><ros:name>Ремень аналог</ros:name><ros:stocks><ros:stock><ros:id>C1S</ros:id><ros:price>50.25</ros:price><ros:count>5</ros:count><ros:multiplicity>1</ros:multiplicity><ros:delivery>1</ros:delivery></ros:stock></ros:stocks><ros:crosses><ros:Part><ros:guid>C2</ros:guid><ros:brand>NEVER</ros:brand><ros:partnumber>SHOULD-NOT-EXPAND</ros:partnumber><ros:name>Nested</ros:name></ros:Part></ros:crosses></ros:Part></ros:crosses></ros:Part></ros:PartsList></ros:SearchResult></ros:GetSearchResponse></soapenv:Body></soapenv:Envelope>"#.to_string()
}

pub fn run(root: &Path) -> Result<String, StorageError> {
    let before = crate::http::network_operations();
    let directory = DataDirectory::create(&root.join("rossko-contract"))?;
    let storage = Storage::open(directory)?;
    let selected = checkout(checkout_fixture().as_bytes())
        .map_err(|error| StorageError::new("ROSSKO_CHECKOUT_MAPPING", error))?;
    require(
        selected.delivery_id == "000000002"
            && selected.address_id == "254889"
            && selected.delivery_name.contains("доставка"),
        "ROSSKO_CHECKOUT_MAPPING",
    )?;
    let multiple = checkout_fixture().replace(
            "</ros:DeliveryAddress>",
            "<ros:address><ros:id>OTHER</ros:id><ros:city></ros:city><ros:Delivery><ros:ids><ros:id>000000002</ros:id></ros:ids></ros:Delivery></ros:address></ros:DeliveryAddress>",
        );
    require(
        checkout(multiple.as_bytes()).is_err(),
        "ROSSKO_CHECKOUT_AMBIGUOUS",
    )?;

    let valid = search_fixture();
    let (rows, completion) = parse(&storage, valid.as_bytes(), false)
        .map_err(|error| StorageError::new("ROSSKO_VALID_MAPPING", error))?;
    require(
        rows.len() == 3
            && completion.analog_links.len() == 1
            && !completion.incomplete
            && rows[0].purchase_kop == Some(12_345)
            && rows[0].currency == "RUB"
            && rows[0].basis == PriceBasis::PerUnit
            && rows[0].match_type == MatchType::NumberMatchUnknownType
            && rows[0].availability.exact == Some(2)
            && rows[0].delivery.unit == DeliveryUnit::Unknown
            && rows[0]
                .delivery
                .raw
                .as_deref()
                .is_some_and(|raw| raw.contains("delivery=3"))
            && rows[0].warehouse_id.as_deref() == Some("S1")
            && rows[1].availability.status == AvailabilityStatus::OutOfStock
            && rows[2].match_type == MatchType::DirectAnalog
            && rows[2].analog_provenance.is_some()
            && rows[2].purchase_kop == Some(5_025)
            && rows[2].warehouse_id.as_deref() == Some("C1S"),
        "ROSSKO_VALID_MAPPING",
    )?;
    let link = &completion.analog_links[0];
    require(
        link.source_raw == "FB3119"
            && link.source_brand.as_deref() == Some("SUFIX")
            && link.target_raw == "6PK0893"
            && link.target_brand.as_deref() == Some("LYNXauto")
            && link.relation_type == "UNKNOWN"
            && !link.reversible
            && link.source_type == "SUPPLIER"
            && link.target_type == "SUPPLIER"
            && completion
                .reason
                .as_deref()
                .is_some_and(|reason| reason.contains("NESTED_CROSSES_IGNORED")),
        "ROSSKO_DIRECT_LINK",
    )?;
    require(
        completion
            .analog_links
            .iter()
            .all(|link| link.target_raw != "SHOULD-NOT-EXPAND"),
        "ROSSKO_TRANSITIVE_LINK",
    )?;

    let (duplicates, duplicate_completion) = parse(&storage, valid.as_bytes(), true)
        .map_err(|error| StorageError::new("ROSSKO_DUPLICATE_GROUPS", error))?;
    require(
        duplicates.len() == 4
            && duplicate_completion.analog_links.len() == 2
            && duplicates
                .iter()
                .filter(|row| row.match_type == MatchType::DirectAnalog)
                .count()
                == 2,
        "ROSSKO_DUPLICATE_GROUPS",
    )?;

    let invalid = [
        valid.replacen("123.45", "1e2", 1),
        valid.replacen("<ros:count>2</ros:count>", "<ros:count>-1</ros:count>", 1),
        valid.replacen(
            "<ros:multiplicity>1</ros:multiplicity>",
            "<ros:multiplicity>2</ros:multiplicity>",
            1,
        ),
        valid.replace(
            "<ros:id>C1S</ros:id><ros:price>50.25</ros:price><ros:count>5</ros:count><ros:multiplicity>1</ros:multiplicity>",
            "<ros:id>C1S</ros:id><ros:price>50.25</ros:price><ros:count>5</ros:count><ros:multiplicity>2</ros:multiplicity>",
        ),
    ];
    for body in &invalid {
        let (rows, completion) = parse(&storage, body.as_bytes(), false)
            .map_err(|error| StorageError::new("ROSSKO_INVALID_MAPPING", error))?;
        require(
            rows.len() == 2
                && completion.incomplete
                && completion
                    .reason
                    .as_deref()
                    .is_some_and(|reason| reason.contains("ROWS_REJECTED")),
            "ROSSKO_INVALID_MAPPING",
        )?;
    }
    require(
        parse(
            &storage,
            valid
                .replace("https://api.rossko.ru/", "http://api.rossko.ru/")
                .as_bytes(),
            false,
        )
        .is_err()
            && parse(
                &storage,
                valid
                    .replacen(
                        "<ros:success>true</ros:success>",
                        "<ros:success>false</ros:success>",
                        1,
                    )
                    .as_bytes(),
                false,
            )
            .is_err()
            && parse(&storage, format!("<!DOCTYPE x>{valid}").as_bytes(), false).is_err()
            && parse(
                &storage,
                valid
                    .replace(
                        "<ros:guid>NSII0026235889</ros:guid>",
                        "<ros:guid></ros:guid>",
                    )
                    .as_bytes(),
                false,
            )
            .is_err(),
        "ROSSKO_CHANGED_SCHEMA",
    )?;

    let part = "<ros:Part><ros:guid>G</ros:guid><ros:brand>SUFIX</ros:brand><ros:partnumber>FB-3119</ros:partnumber><ros:name>Test</ros:name></ros:Part>";
    let limited = format!(
        "<?xml version=\"1.0\"?><soapenv:Envelope xmlns:soapenv=\"http://schemas.xmlsoap.org/soap/envelope/\" xmlns:ros=\"https://api.rossko.ru/\"><soapenv:Body><ros:GetSearchResponse><ros:SearchResult><ros:success>true</ros:success><ros:PartsList>{}</ros:PartsList></ros:SearchResult></ros:GetSearchResponse></soapenv:Body></soapenv:Envelope>",
        vec![part; 80].join("")
    );
    let (_, completion) = parse(&storage, limited.as_bytes(), false)
        .map_err(|error| StorageError::new("ROSSKO_PART_LIMIT", error))?;
    require(completion.incomplete, "ROSSKO_PART_LIMIT")?;
    require(
        crate::http::network_operations() == before,
        "ROSSKO_OFFLINE_NETWORK",
    )?;
    Ok(format!(
        "{{\"checkout\":true,\"mapping\":true,\"direct_links\":true,\"nested_blocked\":true,\"invalid_cases\":{},\"part_limit\":80,\"network_calls\":0}}",
        invalid.len()
    ))
}
