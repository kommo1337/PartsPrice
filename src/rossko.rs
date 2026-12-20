use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::analogs::{NetworkAnalogLink, NewNetworkAnalogLink};
use crate::coordinator::{
    AdapterRequest, Cancellation, Completion, NumberQuery, SearchAdapter, SearchMode,
};
use crate::db::{Storage, utc_millis};
use crate::input::NumberType;
use crate::offers::{Group, Offer, SourceType};
use crate::pricing::PriceRule;
use crate::response::{ResponseContext, XmlNode};

pub const HOST: &str = "api.rossko.ru";
const CHECKOUT_URL: &str = "https://api.rossko.ru/service/v2.1/GetCheckoutDetails";
const SEARCH_URL: &str = "https://api.rossko.ru/service/v2.1/GetSearch";
const SOAP_NAMESPACE: &str = "http://schemas.xmlsoap.org/soap/envelope/";
const ROSSKO_NAMESPACE: &str = "https://api.rossko.ru/";
const MAX_OFFERS: usize = 5000;

struct Body(Vec<u8>);

impl Body {
    fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for Body {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

#[derive(Clone, Debug)]
pub struct CallReport {
    pub operation: String,
    pub status: u32,
    pub requests: u32,
    pub retries: u32,
    pub redirects: u32,
    pub elapsed_ms: u128,
}

impl CallReport {
    fn new(operation: &str, status: u32, report: &crate::http::TransportReport) -> Self {
        Self {
            operation: operation.to_string(),
            status,
            requests: report.requests,
            retries: report.retries,
            redirects: report.redirects,
            elapsed_ms: report.elapsed_ms,
        }
    }

    pub fn json(&self) -> String {
        format!(
            "{{\"operation\":{},\"http_status\":{},\"requests\":{},\"retries\":{},\"redirects\":{},\"elapsed_ms\":{}}}",
            json_string(&self.operation),
            self.status,
            self.requests,
            self.retries,
            self.redirects,
            self.elapsed_ms
        )
    }
}

#[derive(Clone, Debug)]
pub struct CheckoutSelection {
    pub delivery_id: String,
    pub address_id: String,
    pub delivery_name: String,
}

#[derive(Clone, Debug)]
pub struct ConnectionResult {
    pub selection: CheckoutSelection,
    pub report: CallReport,
}

pub struct Rossko {
    storage: Arc<Mutex<Storage>>,
    key1_profile: String,
    key2_profile: String,
    reports: Option<Arc<Mutex<Vec<CallReport>>>>,
}

impl Rossko {
    pub fn new(storage: Arc<Mutex<Storage>>, key1_profile: String, key2_profile: String) -> Self {
        Self {
            storage,
            key1_profile,
            key2_profile,
            reports: None,
        }
    }

    pub fn with_reports(mut self, reports: Arc<Mutex<Vec<CallReport>>>) -> Self {
        self.reports = Some(reports);
        self
    }

    fn send(
        &self,
        operation: Operation<'_>,
        deadline: Instant,
        cancel: &Cancellation,
    ) -> Result<(u32, Body), String> {
        let url = operation.url();
        let (status, body, report) = send(
            &self.storage,
            &self.key1_profile,
            &self.key2_profile,
            operation,
            deadline,
            cancel,
        )?;
        if let Some(reports) = &self.reports {
            reports
                .lock()
                .map_err(|_| "ROSSKO_REPORT_UNAVAILABLE")?
                .push(CallReport::new(url, status, &report));
        }
        Ok((status, body))
    }
}

impl SearchAdapter for Rossko {
    fn search(
        &self,
        request: AdapterRequest,
        cancel: Cancellation,
        emit: &dyn Fn(Vec<Offer>),
    ) -> Result<Completion, String> {
        if request.queries.len() != 1 || request.queries[0].mode != SearchMode::Exact {
            return Err("ROSSKO_REQUEST_UNSUPPORTED: разрешён одиночный exact запрос".to_string());
        }
        let query = request.queries[0].clone();
        let selection = load_checkout_settings(&self.storage, &request.source_id)?;
        let rules = {
            let storage = self.storage.lock().map_err(|_| "STORAGE_UNAVAILABLE")?;
            crate::pricing::load_rules(&storage).map_err(|error| error.to_string())?
        };
        let context = ResponseContext {
            search_id: request.search_id,
            source_attempt_id: request.source_attempt_id,
            source_id: request.source_id,
            source_name: "Rossko",
            groups: &request.groups,
            queries: std::slice::from_ref(&query),
            rules: &rules,
            allowed_url_hosts: &[],
            deadline: request.deadline,
            cancel: &cancel,
        };
        let (status, body) = self.send(
            Operation::Search {
                text: &query.raw,
                delivery_id: &selection.delivery_id,
                address_id: &selection.address_id,
            },
            request.deadline,
            &cancel,
        )?;
        if status != 200 {
            return Err("ROSSKO_SEARCH_FAILED".to_string());
        }
        parse_search(body.bytes(), &context, &query, emit)
    }
}

enum Operation<'a> {
    Checkout,
    Search {
        text: &'a str,
        delivery_id: &'a str,
        address_id: &'a str,
    },
}

impl Operation<'_> {
    fn name(&self) -> &'static str {
        match self {
            Self::Checkout => "GetCheckoutDetails",
            Self::Search { .. } => "GetSearch",
        }
    }

    fn url(&self) -> &'static str {
        match self {
            Self::Checkout => CHECKOUT_URL,
            Self::Search { .. } => SEARCH_URL,
        }
    }
}

fn remaining(deadline: Instant) -> Result<u64, String> {
    let left = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| "DEADLINE_EXCEEDED: общий срок истёк".to_string())?;
    let milliseconds = left.as_millis().clamp(1, 60_000) as u64;
    if milliseconds < 50 {
        Err("DEADLINE_EXCEEDED: для сетевого вызова осталось менее 50 мс".to_string())
    } else {
        Ok(milliseconds)
    }
}

fn append_xml_bytes(output: &mut Vec<u8>, value: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(value).map_err(|_| "SOAP_UTF8: значение не UTF-8")?;
    if text.chars().any(char::is_control) {
        return Err("SOAP_CONTROL: управляющий символ запрещён".to_string());
    }
    for byte in value {
        match byte {
            b'&' => output.extend_from_slice(b"&amp;"),
            b'<' => output.extend_from_slice(b"&lt;"),
            b'>' => output.extend_from_slice(b"&gt;"),
            b'"' => output.extend_from_slice(b"&quot;"),
            b'\'' => output.extend_from_slice(b"&apos;"),
            value => output.push(*value),
        }
    }
    Ok(())
}

fn soap_body(operation: &Operation<'_>, key1: &[u8], key2: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><soapenv:Envelope xmlns:soapenv=\"{SOAP_NAMESPACE}\" xmlns:ros=\"{ROSSKO_NAMESPACE}\"><soapenv:Header/><soapenv:Body><ros:{}>", operation.name()).into_bytes();
    for (name, value) in [("KEY1", key1), ("KEY2", key2)] {
        output.extend_from_slice(format!("<ros:{name}>").as_bytes());
        append_xml_bytes(&mut output, value)?;
        output.extend_from_slice(format!("</ros:{name}>").as_bytes());
    }
    if let Operation::Search {
        text,
        delivery_id,
        address_id,
    } = operation
    {
        for (name, value) in [
            ("text", text.as_bytes()),
            ("delivery_id", delivery_id.as_bytes()),
            ("address_id", address_id.as_bytes()),
        ] {
            output.extend_from_slice(format!("<ros:{name}>").as_bytes());
            append_xml_bytes(&mut output, value)?;
            output.extend_from_slice(format!("</ros:{name}>").as_bytes());
        }
    }
    output.extend_from_slice(
        format!(
            "</ros:{}></soapenv:Body></soapenv:Envelope>",
            operation.name()
        )
        .as_bytes(),
    );
    if output.len() > 64 * 1024 {
        return Err("REQUEST_BODY_LIMIT".to_string());
    }
    Ok(output)
}

fn send(
    storage: &Arc<Mutex<Storage>>,
    key1_profile: &str,
    key2_profile: &str,
    operation: Operation<'_>,
    deadline: Instant,
    cancel: &Cancellation,
) -> Result<(u32, Body, crate::http::TransportReport), String> {
    cancel.check()?;
    remaining(deadline)?;
    let (key1, key2) = {
        let storage = storage.lock().map_err(|_| "STORAGE_UNAVAILABLE")?;
        let key1 = crate::security::read_secret(&storage, key1_profile)
            .map_err(|error| error.to_string())?;
        let key2 = crate::security::read_secret(&storage, key2_profile)
            .map_err(|error| error.to_string())?;
        (key1, key2)
    };
    let body = soap_body(&operation, key1.as_bytes(), key2.as_bytes())?;
    drop(key1);
    drop(key2);
    let action = format!(
        "\"{}{}\"",
        CHECKOUT_URL.trim_end_matches("GetCheckoutDetails"),
        operation.name()
    );
    let request =
        crate::http::HttpRequest::post_read_only(operation.url(), remaining(deadline)?, body)
            .and_then(|request| request.header("Content-Type", b"text/xml; charset=utf-8".to_vec()))
            .and_then(|request| request.header("Accept", b"text/xml".to_vec()))
            .and_then(|request| request.header("SOAPAction", action.into_bytes()))
            .map_err(|error| format!("{}: {}", error.code, error.message))?
            .expect_content_type("text/xml")
            .retry_temporary_5xx(false);
    let response = crate::http::execute(request, &[HOST], cancel)
        .map_err(|failure| format!("{}: {}", failure.error.code, failure.error.message))?;
    let status = response.status;
    Ok((status, Body(response.body), response.report))
}

fn child<'a>(node: &'a XmlNode, name: &str) -> Result<&'a XmlNode, String> {
    let mut values = node.children.iter().filter(|child| child.name == name);
    let value = values
        .next()
        .ok_or_else(|| format!("RESPONSE_REQUIRED_FIELD: {name}"))?;
    if values.next().is_some() {
        return Err(format!("RESPONSE_DUPLICATE_FIELD: {name}"));
    }
    Ok(value)
}

fn optional_child<'a>(node: &'a XmlNode, name: &str) -> Result<Option<&'a XmlNode>, String> {
    let mut values = node.children.iter().filter(|child| child.name == name);
    let value = values.next();
    if values.next().is_some() {
        return Err(format!("RESPONSE_DUPLICATE_FIELD: {name}"));
    }
    Ok(value)
}

fn children<'a>(
    node: &'a XmlNode,
    container: &str,
    item: &str,
) -> Result<Vec<&'a XmlNode>, String> {
    match optional_child(node, container)? {
        Some(container) => Ok(container
            .children
            .iter()
            .filter(|child| child.name == item)
            .collect()),
        None => Ok(Vec::new()),
    }
}

fn text(node: &XmlNode) -> Result<String, String> {
    if node.text.trim().is_empty() || node.text.len() > crate::response::MAX_TEXT_BYTES {
        Err("RESPONSE_REQUIRED_FIELD: пустое или длинное XML поле".to_string())
    } else {
        Ok(node.text.clone())
    }
}

fn field(node: &XmlNode, name: &str) -> Result<String, String> {
    text(child(node, name)?)
}

fn optional_field(node: &XmlNode, name: &str) -> Result<Option<String>, String> {
    match optional_child(node, name)? {
        Some(value) if !value.text.trim().is_empty() => text(value).map(Some),
        _ => Ok(None),
    }
}

fn success(result: &XmlNode) -> Result<bool, String> {
    let values = result
        .children
        .iter()
        .filter(|node| node.name.eq_ignore_ascii_case("success"))
        .collect::<Vec<_>>();
    if values.len() != 1 {
        return Err("RESPONSE_REQUIRED_FIELD: success".to_string());
    }
    match values[0].text.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err("RESPONSE_FIELD_TYPE: success".to_string()),
    }
}

fn soap_result<'a>(
    document: &'a XmlNode,
    operation: &str,
    result_name: &str,
) -> Result<&'a XmlNode, String> {
    if document.name != "Envelope" || document.namespace.as_deref() != Some(SOAP_NAMESPACE) {
        return Err("RESPONSE_SOAP_ENVELOPE".to_string());
    }
    let body = child(document, "Body")?;
    if body.namespace.as_deref() != Some(SOAP_NAMESPACE) {
        return Err("RESPONSE_SOAP_BODY".to_string());
    }
    if optional_child(body, "Fault")?.is_some() {
        return Err("ROSSKO_SOAP_FAULT".to_string());
    }
    let response = child(body, &format!("{operation}Response"))?;
    if response.namespace.as_deref() != Some(ROSSKO_NAMESPACE) {
        return Err("RESPONSE_NAMESPACE: ожидается https://api.rossko.ru/".to_string());
    }
    let result = child(response, result_name)?;
    if result.namespace.as_deref() != Some(ROSSKO_NAMESPACE) {
        return Err("RESPONSE_NAMESPACE: результат вне Rossko namespace".to_string());
    }
    Ok(result)
}

pub(crate) fn parse_checkout(
    bytes: &[u8],
    context: &ResponseContext<'_>,
) -> Result<CheckoutSelection, String> {
    let document = crate::response::parse_xml_document(bytes, context)?;
    let result = soap_result(&document, "GetCheckoutDetails", "CheckoutDetailsResult")?;
    if !success(result)? {
        return Err("ROSSKO_CHECKOUT_REJECTED".to_string());
    }
    let mut deliveries = BTreeMap::new();
    for delivery in children(result, "DeliveryType", "delivery")? {
        deliveries.insert(field(delivery, "id")?, field(delivery, "name")?);
    }
    let address_nodes = children(result, "DeliveryAddress", "address")?;
    let address_count = address_nodes.len();
    let mut candidates = Vec::new();
    for address in address_nodes {
        let address_id = field(address, "id")?;
        let city = optional_field(address, "city")?.unwrap_or_default();
        let city_matches = city.trim().eq_ignore_ascii_case("Москва")
            || (city.trim().is_empty() && address_count == 1);
        if !city_matches {
            continue;
        }
        let mut delivery_ids = Vec::new();
        if let Some(delivery) = optional_child(address, "Delivery")?
            && let Some(ids) = optional_child(delivery, "ids")?
        {
            for id in &ids.children {
                if id.name == "id" {
                    delivery_ids.push(text(id)?);
                }
            }
        }
        for delivery_id in delivery_ids {
            if let Some(name) = deliveries.get(&delivery_id) {
                let folded = name.to_lowercase();
                if folded.contains("достав") && !folded.contains("самовывоз") {
                    candidates.push(CheckoutSelection {
                        delivery_id,
                        address_id: address_id.clone(),
                        delivery_name: name.clone(),
                    });
                }
            }
        }
    }
    if candidates.len() != 1 {
        return Err(
            "USER_ACTION_REQUIRED: Rossko требует однозначный адрес и курьерскую доставку"
                .to_string(),
        );
    }
    candidates
        .pop()
        .ok_or_else(|| "ROSSKO_CHECKOUT_EMPTY".to_string())
}

#[derive(Clone, Debug)]
struct Stock {
    id: String,
    price: String,
    count: String,
    multiplicity: String,
    delivery: String,
    delivery_start: Option<String>,
    delivery_end: Option<String>,
    description: Option<String>,
}

#[derive(Clone, Debug)]
struct Part {
    guid: String,
    brand: String,
    number: String,
    name: String,
    stocks: Vec<Stock>,
    rejected_stocks: usize,
    crosses: Vec<Part>,
    rejected_crosses: usize,
    nested_crosses: bool,
}

fn parse_stock(node: &XmlNode) -> Result<Stock, String> {
    Ok(Stock {
        id: field(node, "id")?,
        price: field(node, "price")?,
        count: field(node, "count")?,
        multiplicity: field(node, "multiplicity")?,
        delivery: field(node, "delivery")?,
        delivery_start: optional_field(node, "deliveryStart")?,
        delivery_end: optional_field(node, "deliveryEnd")?,
        description: optional_field(node, "description")?,
    })
}

fn parse_part(node: &XmlNode, with_crosses: bool) -> Result<Part, String> {
    let mut stocks = Vec::new();
    let mut rejected_stocks = 0;
    for stock in children(node, "stocks", "stock")? {
        match parse_stock(stock) {
            Ok(stock) => stocks.push(stock),
            Err(_) => rejected_stocks += 1,
        }
    }
    let mut crosses = Vec::new();
    let mut rejected_crosses = 0;
    let mut nested_crosses = false;
    if with_crosses {
        for cross in children(node, "crosses", "Part")? {
            match parse_part(cross, false) {
                Ok(part) => {
                    nested_crosses |= optional_child(cross, "crosses")?.is_some();
                    crosses.push(part);
                }
                Err(_) => rejected_crosses += 1,
            }
        }
    }
    Ok(Part {
        guid: field(node, "guid")?,
        brand: field(node, "brand")?,
        number: field(node, "partnumber")?,
        name: field(node, "name")?,
        stocks,
        rejected_stocks,
        crosses,
        rejected_crosses,
        nested_crosses,
    })
}

fn nonnegative(raw: &str, field: &str) -> Result<i64, String> {
    let raw = raw.trim();
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("QUANTITY_RANGE: {field}"));
    }
    raw.parse::<i64>()
        .map_err(|_| format!("QUANTITY_RANGE: {field}"))
}

fn offer_row(
    part: &Part,
    stock: &Stock,
    query: &NumberQuery,
    observed_utc: i64,
    analog: Option<&NetworkAnalogLink>,
    group_id: [u8; 16],
    context: &ResponseContext<'_>,
) -> Result<Offer, String> {
    let count = nonnegative(&stock.count, "count")?;
    let _ = nonnegative(&stock.delivery, "delivery")?;
    if nonnegative(&stock.multiplicity, "multiplicity")? != 1 {
        return Err(
            "ROSSKO_MULTIPLICITY_UNSUPPORTED: первая версия принимает только multiplicity=1"
                .to_string(),
        );
    }
    let (offered_type, match_type) = if let Some(link) = analog {
        (link.target_type.as_str(), "DIRECT_ANALOG")
    } else if query.selected_type == NumberType::Auto {
        ("SUPPLIER", "NUMBER_MATCH_UNKNOWN_TYPE")
    } else {
        (query.selected_type.as_str(), "EXACT")
    };
    let delivery_raw = format!(
        "delivery={}; deliveryStart={}; deliveryEnd={}",
        stock.delivery.trim(),
        stock.delivery_start.as_deref().unwrap_or(""),
        stock.delivery_end.as_deref().unwrap_or("")
    );
    let provenance = analog.map(|link| link.provenance_label(context.source_name));
    let fields = vec![
        (
            "brand".to_string(),
            crate::response::Json::String(part.brand.clone()),
        ),
        (
            "offered_raw".to_string(),
            crate::response::Json::String(part.number.clone()),
        ),
        (
            "offered_type".to_string(),
            crate::response::Json::String(offered_type.to_string()),
        ),
        (
            "name".to_string(),
            crate::response::Json::String(part.name.clone()),
        ),
        (
            "match_type".to_string(),
            crate::response::Json::String(match_type.to_string()),
        ),
        (
            "price".to_string(),
            crate::response::Json::String(stock.price.trim().to_string()),
        ),
        (
            "currency".to_string(),
            crate::response::Json::String("RUB".to_string()),
        ),
        (
            "basis".to_string(),
            crate::response::Json::String("PER_UNIT".to_string()),
        ),
        (
            "package_item_qty".to_string(),
            crate::response::Json::Number("1".to_string()),
        ),
        (
            "availability".to_string(),
            crate::response::Json::String(count.to_string()),
        ),
        (
            "delivery_unit".to_string(),
            crate::response::Json::String("UNKNOWN".to_string()),
        ),
        ("delivery_min".to_string(), crate::response::Json::Null),
        ("delivery_max".to_string(), crate::response::Json::Null),
        (
            "delivery_raw".to_string(),
            crate::response::Json::String(delivery_raw),
        ),
        (
            "moq".to_string(),
            crate::response::Json::Number("1".to_string()),
        ),
        (
            "step".to_string(),
            crate::response::Json::Number("1".to_string()),
        ),
        (
            "observed_utc".to_string(),
            crate::response::Json::Number(observed_utc.to_string()),
        ),
        ("offer_id".to_string(), crate::response::Json::Null),
        (
            "warehouse".to_string(),
            crate::response::Json::String(
                stock
                    .description
                    .clone()
                    .unwrap_or_else(|| stock.id.clone()),
            ),
        ),
        ("external_url".to_string(), crate::response::Json::Null),
        ("observed_raw".to_string(), crate::response::Json::Null),
        ("expires_utc".to_string(), crate::response::Json::Null),
        (
            "maximum_qty".to_string(),
            crate::response::Json::Number(count.to_string()),
        ),
        (
            "analog_provenance".to_string(),
            provenance.map_or(crate::response::Json::Null, crate::response::Json::String),
        ),
    ];
    let mut offer = crate::response::offer(fields, context)?;
    offer.warehouse_id = Some(stock.id.clone());
    offer.group_id = group_id;
    if group_id != *query.group_ids.first().ok_or("RESPONSE_REQUEST_GROUP")? {
        offer.id = crate::db::new_uuid().map_err(|error| error.to_string())?;
    }
    Ok(offer)
}

fn analog_link(
    query: &NumberQuery,
    group_id: [u8; 16],
    source_id: [u8; 16],
    source: &Part,
    target: &Part,
    observed_utc: i64,
) -> Result<NetworkAnalogLink, String> {
    NetworkAnalogLink::new(NewNetworkAnalogLink {
        request_group_id: group_id,
        source_id,
        source_raw: query.raw.clone(),
        source_type: if query.selected_type == NumberType::Auto {
            "SUPPLIER".to_string()
        } else {
            query.selected_type.as_str().to_string()
        },
        source_brand: Some(source.brand.clone()),
        target_raw: target.number.clone(),
        target_type: "SUPPLIER".to_string(),
        target_brand: Some(target.brand.clone()),
        relation_type: "UNKNOWN".to_string(),
        relation_id: Some(target.guid.clone()),
        observed_utc,
        reversible: false,
        provenance: SourceType::OnlineApi,
        basis: "Rossko API 2.1 GetSearch PartsList/Part/crosses/Part; только исходный ответ"
            .to_string(),
    })
    .map_err(|error| error.to_string())
}

pub(crate) fn parse_search(
    bytes: &[u8],
    context: &ResponseContext<'_>,
    query: &NumberQuery,
    emit: &dyn Fn(Vec<Offer>),
) -> Result<Completion, String> {
    let document = crate::response::parse_xml_document(bytes, context)?;
    let result = soap_result(&document, "GetSearch", "SearchResult")?;
    if !success(result)? {
        return Err("ROSSKO_SEARCH_REJECTED".to_string());
    }
    let parts = children(result, "PartsList", "Part")?;
    let part_count = parts.len();
    let observed_utc = utc_millis().map_err(|error| error.to_string())?;
    let mut matched = false;
    let mut extra = false;
    let mut nested = false;
    let mut rejected = 0usize;
    let mut incomplete = part_count >= 80;
    let mut rows = Vec::new();
    let mut links = Vec::<NetworkAnalogLink>::new();
    for original in parts {
        context.cancel.check()?;
        let _ = field(original, "brand")?;
        let number = field(original, "partnumber")?;
        if crate::numbers::normalize(&number)? != query.normalized {
            extra = true;
            continue;
        }
        matched = true;
        let original = parse_part(original, true)?;
        rejected += original.rejected_stocks + original.rejected_crosses;
        nested |= original.nested_crosses;
        for stock in &original.stocks {
            match offer_row(
                &original,
                stock,
                query,
                observed_utc,
                None,
                query.group_ids[0],
                context,
            ) {
                Ok(offer) if rows.len() < MAX_OFFERS => rows.push(offer),
                Ok(_) => incomplete = true,
                Err(_) => rejected += 1,
            }
        }
        if original.crosses.len() >= 80 {
            incomplete = true;
        }
        for cross in &original.crosses {
            rejected += cross.rejected_stocks;
            for group_id in &query.group_ids {
                let link = analog_link(
                    query,
                    *group_id,
                    context.source_id,
                    &original,
                    cross,
                    observed_utc,
                )?;
                if !links.contains(&link) {
                    links.push(link.clone());
                }
                for stock in &cross.stocks {
                    match offer_row(
                        cross,
                        stock,
                        query,
                        observed_utc,
                        Some(&link),
                        *group_id,
                        context,
                    ) {
                        Ok(offer) if rows.len() < MAX_OFFERS => rows.push(offer),
                        Ok(_) => incomplete = true,
                        Err(_) => rejected += 1,
                    }
                }
            }
        }
    }
    if !matched && !extra {
        return Ok(Completion::default());
    }
    if !matched {
        return Err("RESPONSE_SEARCH_MISMATCH: Rossko не вернул исходный номер".to_string());
    }
    if rows.is_empty() && rejected > 0 {
        return Err(format!(
            "RESPONSE_ROWS_REJECTED: все строки Rossko отклонены ({rejected})"
        ));
    }
    for chunk in rows.chunks(64) {
        context.cancel.check()?;
        emit(chunk.to_vec());
    }
    let mut reasons = Vec::new();
    if rejected > 0 {
        incomplete = true;
        reasons.push(format!("ROSSKO_ROWS_REJECTED: отклонено {rejected}"));
    }
    if extra {
        incomplete = true;
        reasons
            .push("ROSSKO_EXTRA_PARTS_REJECTED: другие исходные карточки не показаны".to_string());
    }
    if nested {
        reasons
            .push("ROSSKO_NESTED_CROSSES_IGNORED: транзитивные связи не расширялись".to_string());
    }
    if part_count >= 80 {
        reasons.push("ROSSKO_PART_LIMIT: достигнут предел 80 исходных карточек".to_string());
    }
    if rows.len() >= MAX_OFFERS && incomplete {
        reasons.push("RESPONSE_OFFER_LIMIT: показаны первые 5000 предложений".to_string());
    }
    Ok(Completion {
        incomplete,
        reason: if reasons.is_empty() {
            None
        } else {
            Some(reasons.join("; "))
        },
        analog_links: links,
    })
}

pub fn key2_profile_setting(source_id: &[u8; 16]) -> String {
    format!(
        "source_rossko_key2_profile_{}",
        crate::sha256::hex(source_id)
    )
}

pub fn delivery_setting(source_id: &[u8; 16]) -> String {
    format!("source_rossko_delivery_{}", crate::sha256::hex(source_id))
}

pub fn address_setting(source_id: &[u8; 16]) -> String {
    format!("source_rossko_address_{}", crate::sha256::hex(source_id))
}

pub fn save_checkout_settings(
    storage: &Arc<Mutex<Storage>>,
    source_id: &[u8; 16],
    selection: &CheckoutSelection,
) -> Result<(), String> {
    let storage = storage.lock().map_err(|_| "STORAGE_UNAVAILABLE")?;
    storage
        .save_setting(&delivery_setting(source_id), selection.delivery_id.clone())
        .map_err(|error| error.to_string())?;
    storage
        .save_setting(&address_setting(source_id), selection.address_id.clone())
        .map_err(|error| error.to_string())
}

pub fn load_checkout_settings(
    storage: &Arc<Mutex<Storage>>,
    source_id: &[u8; 16],
) -> Result<CheckoutSelection, String> {
    let storage = storage.lock().map_err(|_| "STORAGE_UNAVAILABLE")?;
    let delivery_id = storage
        .setting(&delivery_setting(source_id))
        .map_err(|error| error.to_string())?
        .ok_or("SOURCE_CONNECTION_CHECK_REQUIRED: выполните checkout Rossko")?;
    let address_id = storage
        .setting(&address_setting(source_id))
        .map_err(|error| error.to_string())?
        .ok_or("SOURCE_CONNECTION_CHECK_REQUIRED: выполните checkout Rossko")?;
    if delivery_id.is_empty()
        || address_id.is_empty()
        || delivery_id.len() > 64
        || address_id.len() > 64
        || !delivery_id.bytes().all(|byte| byte.is_ascii_digit())
        || !address_id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err("ROSSKO_CHECKOUT_SETTINGS_INVALID".to_string());
    }
    Ok(CheckoutSelection {
        delivery_id,
        address_id,
        delivery_name: "Курьерская доставка".to_string(),
    })
}

pub fn check_connection(
    storage: &Arc<Mutex<Storage>>,
    source_id: [u8; 16],
    key1_profile: &str,
    key2_profile: &str,
    timeout_seconds: u64,
    cancel: &Cancellation,
) -> Result<ConnectionResult, String> {
    if !(5..=60).contains(&timeout_seconds) {
        return Err("SOURCE_DEADLINE_RANGE".to_string());
    }
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(timeout_seconds))
        .ok_or("SOURCE_DEADLINE_RANGE")?;
    let (status, body, report) = send(
        storage,
        key1_profile,
        key2_profile,
        Operation::Checkout,
        deadline,
        cancel,
    )?;
    if status != 200 {
        return Err("ROSSKO_CHECKOUT_FAILED".to_string());
    }
    let groups: Vec<Group> = Vec::new();
    let queries: Vec<NumberQuery> = Vec::new();
    let rules: Vec<PriceRule> = Vec::new();
    let context = ResponseContext {
        search_id: [0; 16],
        source_attempt_id: [0; 16],
        source_id,
        source_name: "Rossko",
        groups: &groups,
        queries: &queries,
        rules: &rules,
        allowed_url_hosts: &[],
        deadline,
        cancel,
    };
    let selection = parse_checkout(body.bytes(), &context)?;
    Ok(ConnectionResult {
        selection,
        report: CallReport::new(CHECKOUT_URL, status, &report),
    })
}

pub fn verify_read_only(storage: Storage, number: &str) -> Result<String, String> {
    if number.is_empty() || number.chars().count() > 128 || number.chars().any(char::is_control) {
        return Err("ROSSKO_TEST_INPUT_INVALID".to_string());
    }
    let (source_id, key1_profile, key2_profile, timeout_seconds) = {
        let registry =
            crate::sources::Registry::load(&storage).map_err(|error| error.to_string())?;
        let source = registry
            .sources()
            .iter()
            .find(|source| source.supplier == "Rossko")
            .ok_or("SOURCE_NOT_FOUND")?;
        let settings = source.rossko.clone().ok_or("ROSSKO_SETTINGS_MISSING")?;
        (
            source.id,
            source
                .credentials_profile
                .clone()
                .ok_or("SOURCE_ACCESS_REQUIRED")?,
            settings.key2_profile,
            source.timeout_seconds,
        )
    };
    let storage = Arc::new(Mutex::new(storage));
    let cancel = Cancellation::new();
    let connection = check_connection(
        &storage,
        source_id,
        &key1_profile,
        &key2_profile,
        timeout_seconds,
        &cancel,
    )?;
    save_checkout_settings(&storage, &source_id, &connection.selection)?;
    let batch = crate::input::parse(number)?;
    if batch.lines.len() != 1 || !batch.errors.is_empty() {
        return Err("ROSSKO_TEST_INPUT_INVALID".to_string());
    }
    let line = &batch.lines[0];
    let group = Group {
        id: line.group_id,
        source_line: line.source_line,
        raw: line.raw.clone(),
        normalized: line.normalized.clone(),
        selected_type: NumberType::Auto,
        requested_qty: 1,
        stock_issue_state: crate::offers::StockIssueState::None,
    };
    let search_id = crate::db::new_uuid().map_err(|error| error.to_string())?;
    let source_attempt_id = crate::db::new_uuid().map_err(|error| error.to_string())?;
    let request = AdapterRequest {
        search_id,
        source_attempt_id,
        source_id,
        queries: vec![NumberQuery::exact(&group)],
        groups: vec![group],
        deadline: Instant::now()
            .checked_add(Duration::from_millis(
                crate::coordinator::DEFAULT_DEADLINE_MS,
            ))
            .ok_or("SOURCE_DEADLINE_RANGE")?,
    };
    let reports = Arc::new(Mutex::new(Vec::new()));
    let adapter = Rossko::new(
        Arc::clone(&storage),
        key1_profile.clone(),
        key2_profile.clone(),
    )
    .with_reports(Arc::clone(&reports));
    let rows = std::cell::RefCell::new(Vec::new());
    let emit = |batch: Vec<Offer>| rows.borrow_mut().extend(batch);
    let completion = adapter.search(request, cancel, &emit)?;
    if completion.incomplete {
        return Err(format!(
            "ROSSKO_TEST_INCOMPLETE: {}",
            completion.reason.unwrap_or_default()
        ));
    }
    let rows = rows.into_inner();
    let links = completion.analog_links;
    if rows.is_empty()
        || links.is_empty()
        || !rows.iter().any(|row| {
            row.match_type == crate::offers::MatchType::NumberMatchUnknownType
                && row.brand.as_deref() == Some("SUFIX")
                && row.offered_normalized == batch.lines[0].normalized
        })
        || !rows
            .iter()
            .any(|row| row.match_type == crate::offers::MatchType::DirectAnalog)
        || rows.iter().any(|row| {
            row.currency != "RUB"
                || row.basis != crate::offers::PriceBasis::PerUnit
                || row.delivery.unit != crate::offers::DeliveryUnit::Unknown
                || row.warehouse_id.is_none()
        })
        || links.iter().any(|link| {
            link.reversible
                || link.relation_type != "UNKNOWN"
                || link.source_normalized != batch.lines[0].normalized
        })
    {
        return Err("ROSSKO_TEST_MAPPING_MISMATCH".to_string());
    }
    let search_reports = reports
        .lock()
        .map_err(|_| "ROSSKO_REPORT_UNAVAILABLE")?
        .clone();
    if search_reports.len() != 1 || !search_reports[0].operation.ends_with("/GetSearch") {
        return Err("ROSSKO_TEST_OPERATION_ORDER".to_string());
    }
    let all_reports = std::iter::once(connection.report.clone())
        .chain(search_reports)
        .collect::<Vec<_>>();
    if all_reports.iter().any(|report| report.status != 200) {
        return Err("ROSSKO_TEST_HTTP_STATUS".to_string());
    }
    let rows_json = rows
        .iter()
        .map(|row| {
            format!(
                "{{\"brand\":{},\"offered_raw\":{},\"offered_normalized\":{},\"match_type\":{},\"purchase_kop\":{},\"currency\":{},\"basis\":{},\"availability_exact\":{},\"delivery_unit\":{},\"delivery_raw\":{},\"warehouse\":{},\"warehouse_id\":{},\"supplier_offer_id\":null}}",
                json_string(row.brand.as_deref().unwrap_or_default()),
                json_string(&row.offered_raw),
                json_string(&row.offered_normalized),
                json_string(row.match_type.as_str()),
                row.purchase_kop.map_or_else(|| "null".to_string(), |value| value.to_string()),
                json_string(&row.currency),
                json_string(row.basis.as_str()),
                row.availability.exact.map_or_else(|| "null".to_string(), |value| value.to_string()),
                json_string(row.delivery.unit.as_str()),
                row.delivery.raw.as_deref().map_or_else(|| "null".to_string(), json_string),
                row.warehouse.as_deref().map_or_else(|| "null".to_string(), json_string),
                row.warehouse_id.as_deref().map_or_else(|| "null".to_string(), json_string),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let links_json = links
        .iter()
        .map(|link| {
            format!(
                "{{\"source_raw\":{},\"source_normalized\":{},\"source_brand\":{},\"target_raw\":{},\"target_normalized\":{},\"target_brand\":{},\"relation_type\":{},\"relation_id\":{},\"reversible\":{},\"provenance\":{}}}",
                json_string(&link.source_raw),
                json_string(&link.source_normalized),
                link.source_brand.as_deref().map_or_else(|| "null".to_string(), json_string),
                json_string(&link.target_raw),
                json_string(&link.target_normalized),
                link.target_brand.as_deref().map_or_else(|| "null".to_string(), json_string),
                json_string(&link.relation_type),
                link.relation_id.as_deref().map_or_else(|| "null".to_string(), json_string),
                link.reversible,
                json_string(link.provenance.as_str()),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let calls = all_reports
        .iter()
        .map(CallReport::json)
        .collect::<Vec<_>>()
        .join(",");
    let network_calls: u32 = all_reports.iter().map(|report| report.requests).sum();
    let retries: u32 = all_reports.iter().map(|report| report.retries).sum();
    let redirects: u32 = all_reports.iter().map(|report| report.redirects).sum();
    let elapsed_ms: u128 = all_reports.iter().map(|report| report.elapsed_ms).sum();
    let exact_rows = rows
        .iter()
        .filter(|row| row.match_type != crate::offers::MatchType::DirectAnalog)
        .count();
    Ok(format!(
        "{{\"status\":\"PASS\",\"adapter\":\"PartsPrice src/rossko.rs\",\"passport\":\"0.3-read-only-verified\",\"operation\":\"GetCheckoutDetails → GetSearch number-only\",\"query_number\":{},\"delivery_id\":{},\"address_id\":{},\"delivery_name\":{},\"search_exact\":true,\"direct_analogs\":true,\"search_analog_number\":false,\"nested_crosses_expanded\":false,\"commercial_mapping\":{{\"currency\":\"RUB\",\"basis\":\"PER_UNIT\",\"accepted_multiplicity\":1,\"delivery_unit\":\"UNKNOWN\"}},\"source_id\":{},\"search_id\":{},\"source_attempt_id\":{},\"key1_profile\":{},\"key2_profile\":{},\"secret_stored\":false,\"personal_data_stored\":false,\"raw_response_stored\":false,\"network_calls\":{},\"logical_operations\":{},\"retries\":{},\"redirects\":{},\"elapsed_ms\":{},\"calls\":[{}],\"row_count\":{},\"exact_row_count\":{},\"direct_analog_row_count\":{},\"link_count\":{},\"rows\":[{}],\"links\":[{}]}}",
        json_string(number),
        json_string(&connection.selection.delivery_id),
        json_string(&connection.selection.address_id),
        json_string(&connection.selection.delivery_name),
        json_string(&crate::sha256::hex(&source_id)),
        json_string(&crate::sha256::hex(&search_id)),
        json_string(&crate::sha256::hex(&source_attempt_id)),
        json_string(&key1_profile),
        json_string(&key2_profile),
        network_calls,
        all_reports.len(),
        retries,
        redirects,
        elapsed_ms,
        calls,
        rows.len(),
        exact_rows,
        rows.len() - exact_rows,
        links.len(),
        rows_json,
        links_json
    ))
}

fn json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            value if value <= '\u{1f}' => output.push_str(&format!("\\u{:04x}", value as u32)),
            value => output.push(value),
        }
    }
    output.push('"');
    output
}
