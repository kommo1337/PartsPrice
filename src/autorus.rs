use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, mpsc::Sender};
use std::time::{Duration, Instant};

use crate::coordinator::{
    AdapterRequest, Cancellation, Completion, Event, NumberQuery, SearchAdapter, SearchMode,
    SelectionOption, SelectionResponse,
};
use crate::db::{Storage, utc_millis};
use crate::input::NumberType;
use crate::offers::{Group, Offer};
use crate::pricing::PriceRule;
use crate::response::{Json, ResponseContext};
use crate::security::SecretBuffer;

pub const HOST: &str = "public.api.autorus.ru";
pub const PROFILE_URL: &str = "https://public.api.autorus.ru/papi/v1/profile/me";
const BRANDS_URL: &str = "https://public.api.autorus.ru/papi/v1/product/brands";
const OFFERS_URL: &str = "https://public.api.autorus.ru/papi/v1/product/offers";
const MAX_PRODUCTS: usize = 100;
const MAX_OFFERS: usize = 5000;

struct Body(Vec<u8>);

impl Body {
    fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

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

    fn json(&self) -> String {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandCandidate {
    pub brand: String,
    pub part_number: String,
    pub title: Option<String>,
}

impl BrandCandidate {
    fn label(&self) -> String {
        match &self.title {
            Some(title) => format!("{} — {} — {}", self.brand, self.part_number, title),
            None => format!("{} — {}", self.brand, self.part_number),
        }
    }
}

pub struct Autorus {
    storage: Arc<Mutex<Storage>>,
    profile: String,
    events: Option<Sender<Event>>,
    reports: Option<Arc<Mutex<Vec<CallReport>>>>,
}

impl Autorus {
    pub fn new(
        storage: Arc<Mutex<Storage>>,
        profile: String,
        events: Option<Sender<Event>>,
    ) -> Self {
        Self {
            storage,
            profile,
            events,
            reports: None,
        }
    }

    pub fn with_reports(mut self, reports: Arc<Mutex<Vec<CallReport>>>) -> Self {
        self.reports = Some(reports);
        self
    }

    fn send(
        &self,
        url: &str,
        body: Option<Vec<u8>>,
        deadline: Instant,
        cancel: &Cancellation,
    ) -> Result<(u32, Body), String> {
        let (status, body, report) =
            send(&self.storage, &self.profile, url, body, deadline, cancel)?;
        if let Some(reports) = &self.reports {
            reports
                .lock()
                .map_err(|_| "AUTORUS_REPORT_UNAVAILABLE")?
                .push(CallReport::new(url, status, &report));
        }
        Ok((status, body))
    }

    pub(crate) fn choose_brand(
        &self,
        request: &AdapterRequest,
        candidates: Vec<BrandCandidate>,
        cancel: &Cancellation,
    ) -> Result<Option<BrandCandidate>, String> {
        match candidates.len() {
            0 => Ok(None),
            1 => Ok(candidates.into_iter().next()),
            _ => {
                let events = self.events.as_ref().ok_or_else(|| {
                    "SOURCE_BRAND_SELECTION_REQUIRED: выберите бренд в интерфейсе; offers не вызывался"
                        .to_string()
                })?;
                let query = request.queries.first().ok_or("RESPONSE_REQUEST_GROUP")?;
                let group_id = *query.group_ids.first().ok_or("RESPONSE_REQUEST_GROUP")?;
                let options = candidates
                    .iter()
                    .enumerate()
                    .map(|(index, candidate)| SelectionOption {
                        id: index.to_string(),
                        label: candidate.label(),
                    })
                    .collect();
                let response = SelectionResponse::new();
                events
                    .send(Event::BrandSelection {
                        search_id: request.search_id,
                        source_id: request.source_id,
                        source_attempt_id: request.source_attempt_id,
                        group_id,
                        number: query.raw.clone(),
                        options,
                        response: response.clone(),
                    })
                    .map_err(|_| "SEARCH_CANCELLED: выбор бренда недоступен".to_string())?;
                let selected = response.wait(cancel, request.deadline)?;
                let index = selected
                    .parse::<usize>()
                    .map_err(|_| "SOURCE_BRAND_SELECTION_INVALID".to_string())?;
                candidates
                    .get(index)
                    .cloned()
                    .map(Some)
                    .ok_or_else(|| "SOURCE_BRAND_SELECTION_INVALID".to_string())
            }
        }
    }
}

impl SearchAdapter for Autorus {
    fn search(
        &self,
        request: AdapterRequest,
        cancel: Cancellation,
        emit: &dyn Fn(Vec<Offer>),
    ) -> Result<Completion, String> {
        if request.queries.len() != 1 || request.queries[0].mode != SearchMode::Exact {
            return Err("AUTORUS_REQUEST_UNSUPPORTED: разрешён одиночный exact запрос".to_string());
        }
        cancel.check()?;
        let rules = {
            let storage = self.storage.lock().map_err(|_| "STORAGE_UNAVAILABLE")?;
            crate::pricing::load_rules(&storage).map_err(|error| error.to_string())?
        };
        let context = ResponseContext {
            search_id: request.search_id,
            source_attempt_id: request.source_attempt_id,
            source_id: request.source_id,
            source_name: "АвтоРусь",
            groups: &request.groups,
            queries: &request.queries,
            rules: &rules,
            allowed_url_hosts: &[],
            deadline: request.deadline,
            cancel: &cancel,
        };
        let query = &request.queries[0];
        let (status, brands) = self.send(
            BRANDS_URL,
            Some(brands_body(&query.raw)?),
            request.deadline,
            &cancel,
        )?;
        if status == 404 {
            return Ok(Completion::default());
        }
        let candidates = parse_brands(brands.bytes(), &context, query)?;
        let Some(candidate) = self.choose_brand(&request, candidates, &cancel)? else {
            return Ok(Completion::default());
        };
        cancel.check()?;
        let (status, offers) = self.send(
            OFFERS_URL,
            Some(offers_body(&candidate)?),
            request.deadline,
            &cancel,
        )?;
        if status == 404 {
            return Ok(Completion::default());
        }
        parse_offers(offers.bytes(), &context, query, &candidate, emit)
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

fn send(
    storage: &Arc<Mutex<Storage>>,
    profile: &str,
    url: &str,
    body: Option<Vec<u8>>,
    deadline: Instant,
    cancel: &Cancellation,
) -> Result<(u32, Body, crate::http::TransportReport), String> {
    cancel.check()?;
    remaining(deadline)?;
    let token = {
        let storage = storage.lock().map_err(|_| "STORAGE_UNAVAILABLE")?;
        crate::security::read_secret(&storage, profile).map_err(|error| error.to_string())?
    };
    let mut authorization = b"Bearer ".to_vec();
    authorization.extend_from_slice(token.as_bytes());
    drop(token);
    let authorization = SecretBuffer::new(authorization).map_err(|error| error.to_string())?;
    let has_body = body.is_some();
    let mut request = match body {
        Some(body) => crate::http::HttpRequest::post_read_only(url, remaining(deadline)?, body)
            .map_err(|error| format!("{}: {}", error.code, error.message))?,
        None => crate::http::HttpRequest::get(url, remaining(deadline)?),
    };
    request = request
        .secret_header("Authorization", authorization)
        .and_then(|request| request.header("Accept", b"application/json".to_vec()))
        .map_err(|error| format!("{}: {}", error.code, error.message))?;
    if has_body {
        request = request
            .header("Content-Type", b"application/json; charset=utf-8".to_vec())
            .map_err(|error| format!("{}: {}", error.code, error.message))?;
    }
    request = request
        .expect_content_type("application/json")
        .retry_temporary_5xx(false)
        .allow_not_found();
    let response = crate::http::execute(request, &[HOST], cancel)
        .map_err(|failure| format!("{}: {}", failure.error.code, failure.error.message))?;
    let status = response.status;
    let body = Body::new(response.body);
    Ok((status, body, response.report))
}

fn json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            value if value <= '\u{1f}' => {
                let _ = write!(output, "\\u{:04x}", value as u32);
            }
            value => output.push(value),
        }
    }
    output.push('"');
    output
}

pub(crate) fn brands_body(number: &str) -> Result<Vec<u8>, String> {
    if number.chars().count() > 100 {
        return Err("AUTORUS_NUMBER_LIMIT: API принимает номер до 100 символов".to_string());
    }
    Ok(format!("{{\"partNumber\":{}}}", json_string(number)).into_bytes())
}

pub(crate) fn offers_body(candidate: &BrandCandidate) -> Result<Vec<u8>, String> {
    Ok(format!(
        "{{\"products\":[{{\"brand\":{},\"partNumber\":{}}}]}}",
        json_string(&candidate.brand),
        json_string(&candidate.part_number)
    )
    .into_bytes())
}

fn object(value: &Json) -> Result<&[(String, Json)], String> {
    match value {
        Json::Object(fields) => Ok(fields),
        _ => Err("RESPONSE_SCHEMA: ожидается JSON object".to_string()),
    }
}

fn member<'a>(value: &'a Json, name: &str) -> Result<Option<&'a Json>, String> {
    Ok(object(value)?
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value))
}

fn required<'a>(value: &'a Json, name: &str) -> Result<&'a Json, String> {
    member(value, name)?.ok_or_else(|| format!("RESPONSE_REQUIRED_FIELD: {name}"))
}

fn text(value: &Json, name: &str) -> Result<String, String> {
    match value {
        Json::String(value)
            if !value.is_empty()
                && value.chars().count() <= 16_384
                && !value.chars().any(char::is_control) =>
        {
            Ok(value.clone())
        }
        _ => Err(format!("RESPONSE_FIELD_TYPE: {name}")),
    }
}

fn required_text(value: &Json, name: &str) -> Result<String, String> {
    text(required(value, name)?, name)
}

fn optional_text(value: &Json, name: &str) -> Result<Option<String>, String> {
    match member(value, name)? {
        None | Some(Json::Null) => Ok(None),
        Some(value) => text(value, name).map(Some),
    }
}

fn number<'a>(value: &'a Json, name: &str) -> Result<&'a str, String> {
    match required(value, name)? {
        Json::Number(value) => Ok(value),
        _ => Err(format!("RESPONSE_FIELD_TYPE: {name}")),
    }
}

fn nonnegative_integer(value: &Json, name: &str) -> Result<(String, i64), String> {
    let raw = number(value, name)?;
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("QUANTITY_RANGE: {name}"));
    }
    let parsed = raw
        .parse::<i64>()
        .map_err(|_| format!("QUANTITY_RANGE: {name}"))?;
    Ok((raw.to_string(), parsed))
}

fn data(value: &Json) -> Result<&Json, String> {
    let fields = object(value)?;
    if fields.len() != 1 || fields[0].0 != "data" {
        return Err("RESPONSE_SCHEMA: корень должен содержать только data".to_string());
    }
    Ok(&fields[0].1)
}

pub(crate) fn parse_brands(
    bytes: &[u8],
    context: &ResponseContext<'_>,
    query: &NumberQuery,
) -> Result<Vec<BrandCandidate>, String> {
    let document = crate::response::parse_json_document(bytes, context)?;
    let data = match data(&document)? {
        Json::Array(values) => values,
        _ => return Err("RESPONSE_SCHEMA: brands.data должен быть массивом".to_string()),
    };
    if data.len() > MAX_PRODUCTS {
        return Err("RESPONSE_LIMIT: brands.data превышает 100 записей".to_string());
    }
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for value in data {
        let brand = required_text(value, "brand")?;
        let part_number = required_text(value, "partNumber")?;
        let title = optional_text(value, "title")?;
        let _ = optional_text(value, "partNumberOriginal")?;
        if brand.chars().count() > 100 || part_number.chars().count() > 100 {
            return Err("RESPONSE_TEXT_LIMIT: brand/partNumber превышает 100 символов".to_string());
        }
        if crate::numbers::normalize(&part_number).map_err(|error| error.to_string())?
            != query.normalized
        {
            continue;
        }
        if seen.insert((brand.clone(), part_number.clone())) {
            result.push(BrandCandidate {
                brand,
                part_number,
                title,
            });
        }
    }
    Ok(result)
}

fn product_identity(value: &Json) -> Result<(String, String), String> {
    Ok((
        required_text(value, "brand")?,
        required_text(value, "partNumber")?,
    ))
}

fn offer_row(
    value: &Json,
    title: &str,
    brand: &str,
    part_number: &str,
    query: &NumberQuery,
    observed_utc: i64,
    context: &ResponseContext<'_>,
) -> Result<Offer, String> {
    let price = number(value, "price")?.to_string();
    let (quantity, _) = nonnegative_integer(value, "quantity")?;
    let (hours, _) = nonnegative_integer(value, "availableInHours")?;
    let (multiplicity, _) = nonnegative_integer(value, "multiplicity")?;
    if multiplicity != "1" {
        return Err(
            "AUTORUS_MULTIPLICITY_UNSUPPORTED: первая версия принимает только multiplicity=1"
                .to_string(),
        );
    }
    if required_text(value, "unit")? != "шт." {
        return Err("AUTORUS_UNIT_UNSUPPORTED: подтверждена только единица шт.".to_string());
    }
    if !matches!(required(value, "returnable")?, Json::Bool(_)) {
        return Err("RESPONSE_FIELD_TYPE: returnable".to_string());
    }
    let price_list = required_text(value, "priceListUuid")?;
    let warehouse = required_text(value, "warehouse")?;
    let (offered_type, match_type) = if query.selected_type == NumberType::Auto {
        ("SUPPLIER", "NUMBER_MATCH_UNKNOWN_TYPE")
    } else {
        (query.selected_type.as_str(), "EXACT")
    };
    let fields = vec![
        ("brand".to_string(), Json::String(brand.to_string())),
        (
            "offered_raw".to_string(),
            Json::String(part_number.to_string()),
        ),
        (
            "offered_type".to_string(),
            Json::String(offered_type.to_string()),
        ),
        ("name".to_string(), Json::String(title.to_string())),
        (
            "match_type".to_string(),
            Json::String(match_type.to_string()),
        ),
        ("price".to_string(), Json::String(price)),
        ("currency".to_string(), Json::String("RUB".to_string())),
        ("basis".to_string(), Json::String("PER_UNIT".to_string())),
        (
            "package_item_qty".to_string(),
            Json::Number("1".to_string()),
        ),
        ("availability".to_string(), Json::String(quantity.clone())),
        (
            "delivery_unit".to_string(),
            Json::String("HOURS".to_string()),
        ),
        ("delivery_min".to_string(), Json::Number(hours.clone())),
        ("delivery_max".to_string(), Json::Number(hours.clone())),
        (
            "delivery_raw".to_string(),
            Json::String(format!("availableInHours={hours}")),
        ),
        ("moq".to_string(), Json::Number("1".to_string())),
        ("step".to_string(), Json::Number("1".to_string())),
        (
            "observed_utc".to_string(),
            Json::Number(observed_utc.to_string()),
        ),
        ("offer_id".to_string(), Json::Null),
        ("warehouse".to_string(), Json::String(warehouse)),
        ("external_url".to_string(), Json::Null),
        ("observed_raw".to_string(), Json::Null),
        ("expires_utc".to_string(), Json::Null),
        ("maximum_qty".to_string(), Json::Number(quantity)),
        ("analog_provenance".to_string(), Json::Null),
    ];
    let mut offer = crate::response::offer(fields, context)?;
    offer.warehouse_id = Some(price_list);
    Ok(offer)
}

pub(crate) fn parse_offers(
    bytes: &[u8],
    context: &ResponseContext<'_>,
    query: &NumberQuery,
    candidate: &BrandCandidate,
    emit: &dyn Fn(Vec<Offer>),
) -> Result<Completion, String> {
    let document = crate::response::parse_json_document(bytes, context)?;
    let products: Vec<&Json> = match data(&document)? {
        Json::Array(values) => values.iter().collect(),
        Json::Object(values) => values.iter().map(|(_, value)| value).collect(),
        _ => {
            return Err(
                "RESPONSE_SCHEMA: offers.data должен быть массивом или объектом".to_string(),
            );
        }
    };
    let product_count = products.len();
    if product_count > MAX_PRODUCTS {
        return Err("RESPONSE_LIMIT: offers.data превышает 100 карточек".to_string());
    }
    let observed_utc = utc_millis().map_err(|error| error.to_string())?;
    let candidate_normalized = crate::numbers::normalize(&candidate.part_number)?;
    let mut matched = false;
    let mut extra = false;
    let mut rejected = 0usize;
    let mut accepted = 0usize;
    let mut incomplete = product_count == MAX_PRODUCTS;
    let mut batch = Vec::with_capacity(64);
    for product in products {
        let (brand, part_number) = product_identity(product)?;
        if !brand.eq_ignore_ascii_case(&candidate.brand)
            || crate::numbers::normalize(&part_number)? != candidate_normalized
        {
            extra = true;
            continue;
        }
        matched = true;
        let title = required_text(product, "title")?;
        let tax = number(product, "tax")?;
        if crate::pricing::parse_percent(tax)? > 10_000 {
            return Err("PRICE_TAX_RANGE".to_string());
        }
        let offers = match required(product, "offers")? {
            Json::Array(values) => values,
            _ => return Err("RESPONSE_FIELD_TYPE: offers".to_string()),
        };
        for value in offers {
            if accepted >= MAX_OFFERS {
                incomplete = true;
                break;
            }
            match offer_row(
                value,
                &title,
                &brand,
                &part_number,
                query,
                observed_utc,
                context,
            ) {
                Ok(offer) => {
                    accepted += 1;
                    batch.push(offer);
                    if batch.len() == 64 {
                        emit(std::mem::take(&mut batch));
                    }
                }
                Err(_) => {
                    rejected += 1;
                    incomplete = true;
                }
            }
            context.cancel.check()?;
        }
    }
    if !batch.is_empty() {
        emit(batch);
    }
    if !matched && product_count > 0 {
        return Err(
            "RESPONSE_SEARCH_MISMATCH: ответ не содержит выбранные бренд и номер".to_string(),
        );
    }
    if accepted == 0 && rejected > 0 {
        return Err(format!(
            "RESPONSE_ROWS_REJECTED: все строки АвтоРуси отклонены ({rejected})"
        ));
    }
    let mut reasons = Vec::new();
    if rejected > 0 {
        reasons.push(format!(
            "AUTORUS_ROWS_REJECTED: отклонено строк {rejected}; сверьте паспорт"
        ));
    }
    if extra {
        incomplete = true;
        reasons.push("AUTORUS_EXTRA_PRODUCTS_REJECTED: другие карточки не показаны".to_string());
    }
    if product_count == MAX_PRODUCTS {
        reasons.push("AUTORUS_PRODUCT_LIMIT: достигнут предел 100 карточек".to_string());
    }
    if accepted >= MAX_OFFERS && incomplete {
        reasons.push("RESPONSE_OFFER_LIMIT: показаны первые 5000 предложений".to_string());
    }
    Ok(Completion {
        incomplete,
        reason: if reasons.is_empty() {
            None
        } else {
            Some(reasons.join("; "))
        },
        analog_links: Vec::new(),
    })
}

pub fn check_connection(
    storage: &Arc<Mutex<Storage>>,
    source_id: [u8; 16],
    profile: &str,
    timeout_seconds: u64,
    cancel: &Cancellation,
) -> Result<CallReport, String> {
    if !(5..=60).contains(&timeout_seconds) {
        return Err("SOURCE_DEADLINE_RANGE".to_string());
    }
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(timeout_seconds))
        .ok_or("SOURCE_DEADLINE_RANGE")?;
    let (status, body, report) = send(storage, profile, PROFILE_URL, None, deadline, cancel)?;
    if status != 200 {
        return Err("SOURCE_CONNECTION_CHECK_FAILED".to_string());
    }
    let groups: Vec<Group> = Vec::new();
    let queries: Vec<NumberQuery> = Vec::new();
    let rules: Vec<PriceRule> = Vec::new();
    let context = ResponseContext {
        search_id: [0; 16],
        source_attempt_id: [0; 16],
        source_id,
        source_name: "АвтоРусь",
        groups: &groups,
        queries: &queries,
        rules: &rules,
        allowed_url_hosts: &[],
        deadline,
        cancel,
    };
    let document = crate::response::parse_json_document(body.bytes(), &context)?;
    if !matches!(required(&document, "data")?, Json::Object(_)) {
        return Err("RESPONSE_SCHEMA: profile.data должен быть object".to_string());
    }
    Ok(CallReport::new(PROFILE_URL, status, &report))
}

pub fn verify_read_only(storage: Storage, brand: &str, number: &str) -> Result<String, String> {
    if brand.is_empty()
        || brand.chars().count() > 100
        || brand.chars().any(char::is_control)
        || number.is_empty()
        || number.chars().count() > 100
        || number.chars().any(char::is_control)
    {
        return Err("AUTORUS_TEST_INPUT_INVALID".to_string());
    }
    let (source_id, profile, timeout_seconds) = {
        let registry =
            crate::sources::Registry::load(&storage).map_err(|error| error.to_string())?;
        let source = registry
            .sources()
            .iter()
            .find(|source| source.supplier == "АвтоРусь")
            .ok_or("SOURCE_NOT_FOUND")?;
        (
            source.id,
            source
                .credentials_profile
                .clone()
                .ok_or("SOURCE_ACCESS_REQUIRED")?,
            source.timeout_seconds,
        )
    };
    let storage = Arc::new(Mutex::new(storage));
    let cancel = Cancellation::new();
    let connection = check_connection(&storage, source_id, &profile, timeout_seconds, &cancel)?;
    let batch = crate::input::parse(&format!("{number};1"))?;
    if batch.lines.len() != 1 || !batch.errors.is_empty() {
        return Err("AUTORUS_TEST_INPUT_INVALID".to_string());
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
    let (sender, receiver) = std::sync::mpsc::channel();
    let reports = Arc::new(Mutex::new(Vec::new()));
    let adapter = Autorus::new(Arc::clone(&storage), profile.clone(), Some(sender))
        .with_reports(Arc::clone(&reports));
    let rows = Arc::new(Mutex::new(Vec::new()));
    let worker_rows = Arc::clone(&rows);
    let worker_cancel = cancel.clone();
    let worker = std::thread::spawn(move || {
        let emit = |batch: Vec<Offer>| {
            if let Ok(mut rows) = worker_rows.lock() {
                rows.extend(batch);
            }
        };
        adapter.search(request, worker_cancel, &emit)
    });
    let mut selection_required = false;
    let mut selected = None;
    while !worker.is_finished() {
        match receiver.recv_timeout(Duration::from_millis(25)) {
            Ok(Event::BrandSelection {
                options, response, ..
            }) => {
                selection_required = true;
                let choice = options.iter().find(|option| {
                    option
                        .label
                        .split(" — ")
                        .next()
                        .is_some_and(|value| value.eq_ignore_ascii_case(brand))
                });
                if let Some(choice) = choice {
                    selected = Some(choice.id.clone());
                    response.respond(Some(choice.id.clone()));
                } else {
                    response.respond(None);
                }
            }
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let completion = worker
        .join()
        .map_err(|_| "AUTORUS_TEST_WORKER_FAILED".to_string())??;
    if completion.incomplete {
        return Err(format!(
            "AUTORUS_TEST_INCOMPLETE: {}",
            completion.reason.unwrap_or_default()
        ));
    }
    if selection_required && selected.is_none() {
        return Err("AUTORUS_TEST_BRAND_NOT_FOUND".to_string());
    }
    let rows = std::mem::take(&mut *rows.lock().map_err(|_| "AUTORUS_REPORT_UNAVAILABLE")?);
    if rows.is_empty()
        || rows.iter().any(|row| {
            row.brand
                .as_deref()
                .is_none_or(|value| !value.eq_ignore_ascii_case(brand))
                || row.offered_normalized != batch.lines[0].normalized
                || row.purchase_kop.is_none()
                || row.currency != "RUB"
                || row.basis != crate::offers::PriceBasis::PerUnit
                || row.warehouse_id.is_none()
                || row.match_type != crate::offers::MatchType::NumberMatchUnknownType
        })
    {
        return Err("AUTORUS_TEST_MAPPING_MISMATCH".to_string());
    }
    let search_reports = reports
        .lock()
        .map_err(|_| "AUTORUS_REPORT_UNAVAILABLE")?
        .clone();
    if search_reports.len() != 2
        || !search_reports[0].operation.ends_with("/product/brands")
        || !search_reports[1].operation.ends_with("/product/offers")
    {
        return Err("AUTORUS_TEST_OPERATION_ORDER".to_string());
    }
    let all_reports = std::iter::once(connection)
        .chain(search_reports)
        .collect::<Vec<_>>();
    if all_reports.iter().any(|report| report.status != 200) {
        return Err("AUTORUS_TEST_HTTP_STATUS".to_string());
    }
    let rows_json = rows
        .iter()
        .map(|row| {
            format!(
                "{{\"brand\":{},\"offered_raw\":{},\"offered_normalized\":{},\"match_type\":{},\"purchase_kop\":{},\"currency\":{},\"basis\":{},\"availability_exact\":{},\"delivery_hours\":{},\"warehouse\":{},\"warehouse_id\":{},\"supplier_offer_id\":null}}",
                json_string(row.brand.as_deref().unwrap_or_default()),
                json_string(&row.offered_raw),
                json_string(&row.offered_normalized),
                json_string(row.match_type.as_str()),
                row.purchase_kop
                    .map_or_else(|| "null".to_string(), |value| value.to_string()),
                json_string(&row.currency),
                json_string(row.basis.as_str()),
                row.availability
                    .exact
                    .map_or_else(|| "null".to_string(), |value| value.to_string()),
                row.delivery
                    .min
                    .map_or_else(|| "null".to_string(), |value| value.to_string()),
                row.warehouse
                    .as_deref()
                    .map_or_else(|| "null".to_string(), json_string),
                row.warehouse_id
                    .as_deref()
                    .map_or_else(|| "null".to_string(), json_string),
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
    Ok(format!(
        "{{\"status\":\"PASS\",\"adapter\":\"PartsPrice src/autorus.rs\",\"passport\":\"0.3-read-only-verified\",\"operation\":\"profile/me → brands → selected offers\",\"query_brand\":{},\"query_number\":{},\"selected_brand\":{},\"selection_required\":{},\"search_exact\":true,\"direct_analogs\":false,\"search_analog_number\":false,\"commercial_mapping\":{{\"currency\":\"RUB\",\"basis\":\"PER_UNIT\",\"vat_included\":true,\"accepted_multiplicity\":1}},\"source_id\":{},\"search_id\":{},\"source_attempt_id\":{},\"credentials_profile\":{},\"secret_stored\":false,\"personal_data_stored\":false,\"raw_response_stored\":false,\"network_calls\":{},\"logical_operations\":{},\"retries\":{},\"redirects\":{},\"elapsed_ms\":{},\"calls\":[{}],\"row_count\":{},\"rows\":[{}]}}",
        json_string(brand),
        json_string(number),
        json_string(brand),
        selection_required,
        json_string(&crate::sha256::hex(&source_id)),
        json_string(&crate::sha256::hex(&search_id)),
        json_string(&crate::sha256::hex(&source_attempt_id)),
        json_string(&profile),
        network_calls,
        all_reports.len(),
        retries,
        redirects,
        elapsed_ms,
        calls,
        rows.len(),
        rows_json
    ))
}
