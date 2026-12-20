use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::analogs::{NetworkAnalogLink, NewNetworkAnalogLink};
use crate::coordinator::{Cancellation, NumberQuery, SearchMode};
use crate::db::new_uuid;
use crate::input::NumberType;
use crate::offers::{
    Availability, Delivery, Group, MatchType, Offer, PriceBasis, PriceOrigin, SourceType,
};
use crate::pricing::PriceRule;

pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_TEXT_BYTES: usize = 16 * 1024;
pub const MAX_DEPTH: usize = 64;
pub const MAX_OFFERS: usize = 5000;
pub const CONTRACT: &str = "partsprice-contract-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireFormat {
    Json,
    Xml,
}

pub struct ResponseContext<'a> {
    pub search_id: [u8; 16],
    pub source_attempt_id: [u8; 16],
    pub source_id: [u8; 16],
    pub source_name: &'a str,
    pub groups: &'a [Group],
    pub queries: &'a [NumberQuery],
    pub rules: &'a [PriceRule],
    pub allowed_url_hosts: &'a [&'a str],
    pub deadline: Instant,
    pub cancel: &'a Cancellation,
}

#[derive(Clone, Debug, Default)]
pub struct ParseSummary {
    pub accepted: usize,
    pub rejected: usize,
    pub incomplete: bool,
    pub diagnostic: Option<String>,
    pub analog_links: Vec<NetworkAnalogLink>,
}

#[derive(Clone, Debug)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    String(String),
    Number(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

struct JsonReader<'a> {
    text: &'a str,
    offset: usize,
    context: &'a ResponseContext<'a>,
}

impl<'a> JsonReader<'a> {
    fn new(text: &'a str, context: &'a ResponseContext<'a>) -> Self {
        Self {
            text,
            offset: 0,
            context,
        }
    }

    fn error<T>(&self, code: &'static str) -> Result<T, String> {
        Err(format!(
            "{code}: ответ отклонён без показа недоверенного фрагмента"
        ))
    }

    fn check(&self) -> Result<(), String> {
        self.context.cancel.check()?;
        if Instant::now() >= self.context.deadline {
            return Err("DEADLINE_EXCEEDED: разбор превысил общий срок".to_string());
        }
        Ok(())
    }

    fn whitespace(&mut self) -> Result<(), String> {
        while self
            .text
            .as_bytes()
            .get(self.offset)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.offset += 1;
            if self.offset.is_multiple_of(4096) {
                self.check()?;
            }
        }
        Ok(())
    }

    fn byte(&mut self, expected: u8) -> Result<(), String> {
        self.whitespace()?;
        if self.text.as_bytes().get(self.offset) == Some(&expected) {
            self.offset += 1;
            Ok(())
        } else {
            self.error("RESPONSE_FORMAT")
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.byte(b'"')?;
        let mut result = String::new();
        loop {
            let Some(byte) = self.text.as_bytes().get(self.offset).copied() else {
                return self.error("RESPONSE_STRING");
            };
            match byte {
                b'"' => {
                    self.offset += 1;
                    if result.len() > MAX_TEXT_BYTES {
                        return self.error("RESPONSE_TEXT_LIMIT");
                    }
                    return Ok(result);
                }
                b'\\' => {
                    self.offset += 1;
                    let Some(escape) = self.text.as_bytes().get(self.offset).copied() else {
                        return self.error("RESPONSE_STRING");
                    };
                    self.offset += 1;
                    match escape {
                        b'"' => result.push('"'),
                        b'\\' => result.push('\\'),
                        b'/' => result.push('/'),
                        b'b' => result.push('\u{0008}'),
                        b'f' => result.push('\u{000c}'),
                        b'n' => result.push('\n'),
                        b'r' => result.push('\r'),
                        b't' => result.push('\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            let scalar = if (0xd800..=0xdbff).contains(&first) {
                                if self.text.as_bytes().get(self.offset..self.offset + 2)
                                    != Some(b"\\u")
                                {
                                    return self.error("RESPONSE_UNICODE");
                                }
                                self.offset += 2;
                                let second = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&second) {
                                    return self.error("RESPONSE_UNICODE");
                                }
                                0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00)
                            } else if (0xdc00..=0xdfff).contains(&first) {
                                return self.error("RESPONSE_UNICODE");
                            } else {
                                first
                            };
                            result.push(char::from_u32(scalar).ok_or_else(|| {
                                "RESPONSE_UNICODE: недопустимый Unicode scalar".to_string()
                            })?);
                        }
                        _ => return self.error("RESPONSE_STRING"),
                    }
                }
                0..=31 => return self.error("RESPONSE_CONTROL"),
                _ => {
                    let character = self.text[self.offset..]
                        .chars()
                        .next()
                        .ok_or_else(|| "RESPONSE_UTF8".to_string())?;
                    result.push(character);
                    self.offset += character.len_utf8();
                }
            }
            if result.len() > MAX_TEXT_BYTES {
                return self.error("RESPONSE_TEXT_LIMIT");
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let end = self.offset.saturating_add(4);
        let digits = self
            .text
            .as_bytes()
            .get(self.offset..end)
            .ok_or_else(|| "RESPONSE_UNICODE".to_string())?;
        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return self.error("RESPONSE_UNICODE");
        }
        self.offset = end;
        let digits = std::str::from_utf8(digits).map_err(|_| "RESPONSE_UNICODE".to_string())?;
        u32::from_str_radix(digits, 16).map_err(|_| "RESPONSE_UNICODE".to_string())
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        self.check()?;
        if depth > MAX_DEPTH {
            return self.error("RESPONSE_DEPTH_LIMIT");
        }
        self.whitespace()?;
        match self.text.as_bytes().get(self.offset).copied() {
            Some(b'"') => self.string().map(Json::String),
            Some(b'{') => {
                self.offset += 1;
                let mut fields = Vec::new();
                self.whitespace()?;
                if self.text.as_bytes().get(self.offset) == Some(&b'}') {
                    self.offset += 1;
                    return Ok(Json::Object(fields));
                }
                loop {
                    if fields.len() >= 128 {
                        return self.error("RESPONSE_FIELDS_LIMIT");
                    }
                    let key = self.string()?;
                    self.byte(b':')?;
                    let value = self.value(depth + 1)?;
                    if fields.iter().any(|(existing, _)| existing == &key) {
                        return self.error("RESPONSE_DUPLICATE_FIELD");
                    }
                    fields.push((key, value));
                    self.whitespace()?;
                    match self.text.as_bytes().get(self.offset) {
                        Some(b',') => self.offset += 1,
                        Some(b'}') => {
                            self.offset += 1;
                            return Ok(Json::Object(fields));
                        }
                        _ => return self.error("RESPONSE_FORMAT"),
                    }
                }
            }
            Some(b'[') => {
                self.offset += 1;
                let mut values = Vec::new();
                self.whitespace()?;
                if self.text.as_bytes().get(self.offset) == Some(&b']') {
                    self.offset += 1;
                    return Ok(Json::Array(values));
                }
                loop {
                    if values.len() >= 10_000 {
                        return self.error("RESPONSE_ARRAY_LIMIT");
                    }
                    values.push(self.value(depth + 1)?);
                    self.whitespace()?;
                    match self.text.as_bytes().get(self.offset) {
                        Some(b',') => self.offset += 1,
                        Some(b']') => {
                            self.offset += 1;
                            return Ok(Json::Array(values));
                        }
                        _ => return self.error("RESPONSE_FORMAT"),
                    }
                }
            }
            Some(b't') => {
                self.literal("true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.literal("false")?;
                Ok(Json::Bool(false))
            }
            Some(b'n') => {
                self.literal("null")?;
                Ok(Json::Null)
            }
            Some(b'-' | b'0'..=b'9') => self.number().map(Json::Number),
            _ => self.error("RESPONSE_FORMAT"),
        }
    }

    fn literal(&mut self, literal: &str) -> Result<(), String> {
        if self.text[self.offset..].starts_with(literal) {
            self.offset += literal.len();
            Ok(())
        } else {
            self.error("RESPONSE_FORMAT")
        }
    }

    fn number(&mut self) -> Result<String, String> {
        let start = self.offset;
        if self.text.as_bytes().get(self.offset) == Some(&b'-') {
            self.offset += 1;
        }
        match self.text.as_bytes().get(self.offset) {
            Some(b'0') => self.offset += 1,
            Some(b'1'..=b'9') => {
                self.offset += 1;
                while self
                    .text
                    .as_bytes()
                    .get(self.offset)
                    .is_some_and(u8::is_ascii_digit)
                {
                    self.offset += 1;
                }
            }
            _ => return self.error("RESPONSE_NUMBER"),
        }
        if self.text.as_bytes().get(self.offset) == Some(&b'.') {
            self.offset += 1;
            let fraction = self.offset;
            while self
                .text
                .as_bytes()
                .get(self.offset)
                .is_some_and(u8::is_ascii_digit)
            {
                self.offset += 1;
            }
            if fraction == self.offset {
                return self.error("RESPONSE_NUMBER");
            }
        }
        if self
            .text
            .as_bytes()
            .get(self.offset)
            .is_some_and(|byte| matches!(byte, b'e' | b'E'))
        {
            self.offset += 1;
            if self
                .text
                .as_bytes()
                .get(self.offset)
                .is_some_and(|byte| matches!(byte, b'+' | b'-'))
            {
                self.offset += 1;
            }
            let exponent = self.offset;
            while self
                .text
                .as_bytes()
                .get(self.offset)
                .is_some_and(u8::is_ascii_digit)
            {
                self.offset += 1;
            }
            if exponent == self.offset {
                return self.error("RESPONSE_NUMBER");
            }
        }
        let value = &self.text[start..self.offset];
        if value.len() > 128 {
            return self.error("RESPONSE_NUMBER");
        }
        if self
            .text
            .as_bytes()
            .get(self.offset)
            .is_some_and(|byte| matches!(byte, b'.' | b'-' | b'+' | b'e' | b'E' | b'0'..=b'9'))
        {
            return self.error("RESPONSE_NUMBER");
        }
        Ok(value.to_string())
    }

    fn skip_value(&mut self) -> Result<(), String> {
        self.whitespace()?;
        match self.text.as_bytes().get(self.offset) {
            Some(b'"') => self.string().map(|_| ()),
            Some(b'-' | b'0'..=b'9') => self.number().map(|_| ()),
            Some(b't') => self.literal("true"),
            Some(b'f') => self.literal("false"),
            Some(b'n') => self.literal("null"),
            Some(b'{' | b'[') => {
                self.offset += 1;
                let mut depth = 1usize;
                while depth > 0 {
                    self.check()?;
                    self.whitespace()?;
                    match self.text.as_bytes().get(self.offset).copied() {
                        Some(b'"') => {
                            self.string()?;
                        }
                        Some(b'{' | b'[') => {
                            depth += 1;
                            if depth > MAX_DEPTH {
                                return self.error("RESPONSE_DEPTH_LIMIT");
                            }
                            self.offset += 1;
                        }
                        Some(b'}' | b']') => {
                            depth -= 1;
                            self.offset += 1;
                        }
                        Some(byte) if byte.is_ascii_whitespace() => self.offset += 1,
                        Some(b',' | b':') => self.offset += 1,
                        Some(_) => {
                            let end = self.text[self.offset..]
                                .find([',', '}', ']', '{', '[', '"'])
                                .map(|end| self.offset + end)
                                .unwrap_or(self.text.len());
                            if end == self.offset {
                                return self.error("RESPONSE_FORMAT");
                            }
                            self.offset = end;
                        }
                        None => return self.error("RESPONSE_FORMAT"),
                    }
                }
                Ok(())
            }
            _ => self.error("RESPONSE_FORMAT"),
        }
    }

    fn named_string(&mut self, expected: &str) -> Result<String, String> {
        let name = self.string()?;
        if name != expected {
            return self.error("RESPONSE_SCHEMA");
        }
        self.byte(b':')?;
        match self.value(1)? {
            Json::String(value) => Ok(value),
            _ => self.error("RESPONSE_SCHEMA"),
        }
    }

    fn end(&mut self) -> Result<(), String> {
        self.whitespace()?;
        if self.offset == self.text.len() {
            Ok(())
        } else {
            self.error("RESPONSE_TRAILING_DATA")
        }
    }
}

pub(crate) fn parse_json_document(
    bytes: &[u8],
    context: &ResponseContext<'_>,
) -> Result<Json, String> {
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err("RESPONSE_LIMIT: тело ответа превышает 16 МиБ после decompress".to_string());
    }
    context.cancel.check()?;
    if Instant::now() >= context.deadline {
        return Err("DEADLINE_EXCEEDED: разбор не начат до истечения общего срока".to_string());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "RESPONSE_CHARSET: поддерживается проверенный UTF-8".to_string())?;
    let mut reader = JsonReader::new(text, context);
    let value = reader.value(1)?;
    reader.end()?;
    Ok(value)
}

pub fn parse(
    bytes: &[u8],
    format: WireFormat,
    context: &ResponseContext<'_>,
    emit: &mut dyn FnMut(Vec<Offer>) -> Result<(), String>,
) -> Result<ParseSummary, String> {
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err("RESPONSE_LIMIT: тело ответа превышает 16 МиБ после decompress".to_string());
    }
    context.cancel.check()?;
    if Instant::now() >= context.deadline {
        return Err("DEADLINE_EXCEEDED: разбор не начат до истечения общего срока".to_string());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "RESPONSE_CHARSET: поддерживается проверенный UTF-8".to_string())?;
    let mut output = Output::new(context, emit);
    match format {
        WireFormat::Json => parse_json(text, context, &mut output)?,
        WireFormat::Xml => parse_xml(text, context, &mut output)?,
    }
    output.finish()
}

struct Output<'a, 'b> {
    context: &'a ResponseContext<'a>,
    emit: &'b mut dyn FnMut(Vec<Offer>) -> Result<(), String>,
    summary: ParseSummary,
    batch: Vec<Offer>,
}

impl<'a, 'b> Output<'a, 'b> {
    fn new(
        context: &'a ResponseContext<'a>,
        emit: &'b mut dyn FnMut(Vec<Offer>) -> Result<(), String>,
    ) -> Self {
        Self {
            context,
            emit,
            summary: ParseSummary::default(),
            batch: Vec::with_capacity(64),
        }
    }

    fn row(&mut self, fields: Vec<(String, Json)>) -> Result<(), String> {
        self.context.cancel.check()?;
        if Instant::now() >= self.context.deadline {
            return Err("DEADLINE_EXCEEDED: разбор строки превысил общий срок".to_string());
        }
        if self.summary.accepted >= MAX_OFFERS {
            self.summary.incomplete = true;
            return Ok(());
        }
        match offer(fields, self.context) {
            Ok(offer) => {
                self.batch.push(offer);
                self.summary.accepted += 1;
                if self.batch.len() == 64 {
                    self.flush()?;
                }
            }
            Err(_) => {
                self.summary.rejected += 1;
                self.summary.incomplete = true;
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        if !self.batch.is_empty() {
            (self.emit)(std::mem::take(&mut self.batch))?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<ParseSummary, String> {
        self.flush()?;
        if self.summary.rejected > 0 {
            self.summary.diagnostic = Some(format!(
                "RESPONSE_ROWS_REJECTED: {} строк отклонено; валидные другие источники сохранены. Сверьте mapping паспорта.",
                self.summary.rejected
            ));
        }
        if self.summary.accepted >= MAX_OFFERS && self.summary.incomplete {
            self.summary.diagnostic = Some(
                "RESPONSE_OFFER_LIMIT: показаны первые 5000 строк; остальные не загружаются"
                    .to_string(),
            );
        }
        Ok(self.summary)
    }
}

fn parse_json(
    text: &str,
    context: &ResponseContext<'_>,
    output: &mut Output<'_, '_>,
) -> Result<(), String> {
    let mut reader = JsonReader::new(text, context);
    reader.byte(b'{')?;
    if reader.named_string("schema")? != CONTRACT {
        return reader.error("RESPONSE_SCHEMA");
    }
    reader.byte(b',')?;
    let id = reader.named_string("search_id")?;
    if id != crate::sha256::hex(&context.search_id) {
        return reader.error("RESPONSE_SEARCH_MISMATCH");
    }
    reader.byte(b',')?;
    if reader.string()? != "incomplete" {
        return reader.error("RESPONSE_SCHEMA");
    }
    reader.byte(b':')?;
    match reader.value(1)? {
        Json::Bool(value) => output.summary.incomplete = value,
        _ => return reader.error("RESPONSE_SCHEMA"),
    }
    reader.byte(b',')?;
    let next = reader.string()?;
    if next == "analog_links" {
        reader.byte(b':')?;
        reader.byte(b'[')?;
        reader.whitespace()?;
        if reader.text.as_bytes().get(reader.offset) != Some(&b']') {
            loop {
                match reader.value(1)? {
                    Json::Object(fields) => {
                        let link = analog_link(fields, context)?;
                        output.summary.analog_links.push(link);
                    }
                    _ => return reader.error("RESPONSE_LINK_SCHEMA"),
                }
                reader.whitespace()?;
                match reader.text.as_bytes().get(reader.offset) {
                    Some(b',') => reader.offset += 1,
                    Some(b']') => break,
                    _ => return reader.error("RESPONSE_FORMAT"),
                }
            }
        }
        reader.byte(b']')?;
        reader.byte(b',')?;
        if reader.string()? != "offers" {
            return reader.error("RESPONSE_SCHEMA");
        }
    } else if next != "offers" {
        return reader.error("RESPONSE_SCHEMA");
    }
    reader.byte(b':')?;
    reader.byte(b'[')?;
    reader.whitespace()?;
    if reader.text.as_bytes().get(reader.offset) != Some(&b']') {
        loop {
            if output.summary.accepted < MAX_OFFERS {
                match reader.value(1)? {
                    Json::Object(fields) => output.row(fields)?,
                    Json::Array(values) => {
                        drop(values);
                        return reader.error("RESPONSE_ROW_SCHEMA");
                    }
                    _ => return reader.error("RESPONSE_ROW_SCHEMA"),
                }
            } else {
                output.summary.incomplete = true;
                reader.skip_value()?;
            }
            reader.whitespace()?;
            match reader.text.as_bytes().get(reader.offset) {
                Some(b',') => reader.offset += 1,
                Some(b']') => break,
                _ => return reader.error("RESPONSE_FORMAT"),
            }
        }
    }
    reader.byte(b']')?;
    reader.byte(b'}')?;
    reader.end()
}

pub(crate) fn offer(
    fields: Vec<(String, Json)>,
    context: &ResponseContext<'_>,
) -> Result<Offer, String> {
    const FIELDS: [&str; 28] = [
        "brand",
        "offered_raw",
        "offered_type",
        "name",
        "match_type",
        "price",
        "currency",
        "basis",
        "package_item_qty",
        "availability",
        "delivery_unit",
        "delivery_min",
        "delivery_max",
        "delivery_raw",
        "moq",
        "step",
        "observed_utc",
        "offer_id",
        "warehouse",
        "external_url",
        "observed_raw",
        "expires_utc",
        "maximum_qty",
        "analog_provenance",
        "request_raw",
        "diagnostic",
        "request_mode",
        "request_type",
    ];
    let mut map = BTreeMap::new();
    for (key, value) in fields {
        if !FIELDS.contains(&key.as_str()) || map.insert(key, value).is_some() {
            return Err("RESPONSE_ROW_SCHEMA".to_string());
        }
    }
    for required in FIELDS[..17].iter() {
        if !map.contains_key(*required) {
            return Err("RESPONSE_REQUIRED_FIELD".to_string());
        }
    }
    let offered_raw = text(&map, "offered_raw")?;
    let offered_normalized = crate::numbers::normalize(&offered_raw)
        .map_err(|_| "NUMBER_INVALID: номер не прошёл parts-number-v1".to_string())?;
    let offered_type = text(&map, "offered_type")?;
    let number_type = NumberType::parse(&offered_type)
        .filter(|number_type| *number_type != NumberType::Auto)
        .ok_or_else(|| "NUMBER_TYPE_INVALID".to_string())?;
    let request_raw = optional_text(&map, "request_raw")?;
    let request_mode = optional_text(&map, "request_mode")?
        .map(|value| match value.as_str() {
            "EXACT" => Ok(SearchMode::Exact),
            "ANALOG_NUMBER" => Ok(SearchMode::AnalogNumber),
            _ => Err("RESPONSE_REQUEST_MODE".to_string()),
        })
        .transpose()?;
    let request_type = optional_text(&map, "request_type")?
        .map(|value| NumberType::parse(&value).ok_or_else(|| "RESPONSE_REQUEST_TYPE".to_string()))
        .transpose()?;
    let query = if context.queries.len() == 1
        && request_raw.is_none()
        && request_mode.is_none_or(|mode| context.queries[0].mode == mode)
        && request_type.is_none_or(|kind| context.queries[0].selected_type == kind)
    {
        &context.queries[0]
    } else {
        let raw = request_raw
            .as_deref()
            .ok_or_else(|| "RESPONSE_REQUEST_GROUP".to_string())?;
        let mut matching = context.queries.iter().filter(|query| {
            query.raw == raw
                && request_mode.is_none_or(|mode| query.mode == mode)
                && request_type.is_none_or(|kind| query.selected_type == kind)
        });
        let query = matching
            .next()
            .ok_or_else(|| "RESPONSE_REQUEST_GROUP".to_string())?;
        if matching.next().is_some() {
            return Err("RESPONSE_REQUEST_GROUP_AMBIGUOUS".to_string());
        }
        query
    };
    let group_id = query
        .group_ids
        .first()
        .ok_or_else(|| "RESPONSE_REQUEST_GROUP".to_string())?;
    let group = context
        .groups
        .iter()
        .find(|group| group.id == *group_id)
        .ok_or_else(|| "RESPONSE_REQUEST_GROUP".to_string())?;
    let match_type = MatchType::parse(&text(&map, "match_type")?)
        .ok_or_else(|| "MATCH_TYPE_INVALID".to_string())?;
    let valid_match = match query.mode {
        SearchMode::Exact => match match_type {
            MatchType::Exact => {
                group.normalized == offered_normalized
                    && group.selected_type != NumberType::Auto
                    && group.selected_type == number_type
            }
            MatchType::NumberMatchUnknownType => {
                group.selected_type == NumberType::Auto && group.normalized == offered_normalized
            }
            MatchType::DirectAnalog => optional_text(&map, "analog_provenance")?.is_some(),
            MatchType::SourceReplacementUnknown => true,
        },
        SearchMode::AnalogNumber => {
            match_type == MatchType::Exact
                && query.selected_type != NumberType::Auto
                && query.selected_type == number_type
                && query.normalized == offered_normalized
        }
    };
    if !valid_match {
        return Err("MATCH_NUMBER_MISMATCH".to_string());
    }
    let currency = text(&map, "currency")?;
    if currency != "RUB" {
        return Err("PRICE_CURRENCY: поддерживается только RUB".to_string());
    }
    let price = crate::pricing::parse_money(&text(&map, "price")?)?;
    let basis = PriceBasis::parse(&text(&map, "basis")?)
        .ok_or_else(|| "PRICE_BASIS_INVALID".to_string())?;
    let package_item_qty = integer(&map, "package_item_qty")?;
    if package_item_qty <= 0 || (basis == PriceBasis::PerUnit && package_item_qty != 1) {
        return Err("PACKAGE_INVALID".to_string());
    }
    let availability = Availability::parse(&text(&map, "availability")?)?;
    let unit = crate::offers::DeliveryUnit::parse(&text(&map, "delivery_unit")?)
        .ok_or_else(|| "DELIVERY_UNIT_INVALID".to_string())?;
    let delivery_raw = optional_text(&map, "delivery_raw")?;
    let mut delivery = Delivery::new(
        unit,
        optional_integer(&map, "delivery_min")?,
        optional_integer(&map, "delivery_max")?,
        delivery_raw,
    )?;
    delivery.incomplete = false;
    let minimum_order_qty = integer(&map, "moq")?;
    let order_step_qty = integer(&map, "step")?;
    if minimum_order_qty < 0 || order_step_qty <= 0 {
        return Err("MOQ_INVALID".to_string());
    }
    let maximum_qty = optional_integer(&map, "maximum_qty")?;
    if maximum_qty.is_some_and(|quantity| quantity < 0) {
        return Err("QUANTITY_RANGE".to_string());
    }
    let observed_utc = integer(&map, "observed_utc")?;
    if observed_utc < 0 {
        return Err("OBSERVED_TIME_INVALID".to_string());
    }
    let external_url = optional_text(&map, "external_url")?;
    if let Some(url) = &external_url {
        crate::http::validate_external_url(url, context.allowed_url_hosts)
            .map_err(|error| format!("{}: URL отклонён", error.code))?;
    }
    for key in FIELDS {
        if let Some(value) = map.get(key)
            && let Json::String(value) = value
        {
            checked_text(value)?;
        }
    }
    let diagnostic = optional_text(&map, "diagnostic")?.map(|value| {
        let value = crate::security::redact(&value);
        if value.is_empty() {
            "Диагностика скрыта".to_string()
        } else {
            value
        }
    });
    let mut offer = Offer {
        id: new_uuid().map_err(|error| error.to_string())?,
        group_id: group.id,
        search_id: Some(context.search_id),
        source_attempt_id: context.source_attempt_id,
        source_id: Some(context.source_id),
        source_type: SourceType::OnlineApi,
        supplier: context.source_name.to_string(),
        warehouse: optional_text(&map, "warehouse")?,
        supplier_offer_id: optional_text(&map, "offer_id")?,
        external_url,
        warehouse_id: None,
        brand: optional_text(&map, "brand")?,
        offered_raw,
        offered_normalized,
        offered_type,
        name: nonempty(&map, "name")?,
        match_type,
        purchase_kop: Some(price),
        currency,
        basis,
        package_item_qty,
        availability,
        delivery,
        minimum_order_qty,
        order_step_qty,
        default_step_semantics: true,
        maximum_qty,
        observed_utc,
        expires_utc: optional_integer(&map, "expires_utc")?,
        observed_raw: optional_text(&map, "observed_raw")?,
        analog_provenance: optional_text(&map, "analog_provenance")?,
        comment: None,
        diagnostic,
        duplicate_count: 1,
        duplicate_conflict: false,
        sale_price_kop: None,
        price_origin: PriceOrigin::None,
        rule_snapshot_json: "{}".to_string(),
        order_qty: 0,
        offered_qty: 0,
        actual_items: 0,
        partial_confirmed: false,
        quantity_confirmed: false,
        in_proposal: false,
        primary: false,
    };
    if query.mode == SearchMode::AnalogNumber {
        let link = query
            .direct_links
            .iter()
            .find(|link| {
                link.request_group_id == group.id
                    && link.target_normalized == offer.offered_normalized
                    && link.target_type == offer.offered_type
                    && link
                        .target_brand
                        .as_ref()
                        .is_none_or(|brand| offer.brand.as_ref() == Some(brand))
            })
            .ok_or_else(|| "ANALOG_PROVENANCE_REJECTED".to_string())?;
        offer.match_type = MatchType::DirectAnalog;
        offer.analog_provenance = Some(link.provenance_label(context.source_name));
    }
    offer.offered_qty = offer.availability.exact.unwrap_or(0);
    if price == 0 {
        offer.diagnostic =
            Some("ZERO_PURCHASE: автоматический расчёт и API order запрещены".to_string());
    } else if basis == PriceBasis::Unknown {
        offer.diagnostic =
            Some("UNKNOWN_BASIS: автоматический расчёт и API order запрещены".to_string());
    } else {
        let _ = crate::pricing::recalculate(&mut offer, context.rules, false);
    }
    Ok(offer)
}

fn analog_link(
    fields: Vec<(String, Json)>,
    context: &ResponseContext<'_>,
) -> Result<NetworkAnalogLink, String> {
    const FIELDS: [&str; 12] = [
        "request_group_id",
        "source_raw",
        "source_type",
        "source_brand",
        "target_raw",
        "target_type",
        "target_brand",
        "relation_type",
        "relation_id",
        "observed_utc",
        "reversible",
        "basis",
    ];
    let mut map = BTreeMap::new();
    for (key, value) in fields {
        if !FIELDS.contains(&key.as_str()) || map.insert(key, value).is_some() {
            return Err("RESPONSE_LINK_SCHEMA".to_string());
        }
    }
    for required in [
        "request_group_id",
        "source_raw",
        "source_type",
        "target_raw",
        "target_type",
        "observed_utc",
        "reversible",
    ] {
        if !map.contains_key(required) {
            return Err("RESPONSE_LINK_REQUIRED_FIELD".to_string());
        }
    }
    let reversible = match map.get("reversible") {
        Some(Json::Bool(value)) => *value,
        Some(Json::String(value)) if value == "true" => true,
        Some(Json::String(value)) if value == "false" => false,
        _ => return Err("RESPONSE_LINK_FIELD_TYPE: reversible".to_string()),
    };
    NetworkAnalogLink::new(NewNetworkAnalogLink {
        request_group_id: hex_id(&text(&map, "request_group_id")?)?,
        source_id: context.source_id,
        source_raw: nonempty(&map, "source_raw")?,
        source_type: text(&map, "source_type")?,
        source_brand: optional_text(&map, "source_brand")?,
        target_raw: nonempty(&map, "target_raw")?,
        target_type: text(&map, "target_type")?,
        target_brand: optional_text(&map, "target_brand")?,
        relation_type: optional_text(&map, "relation_type")?
            .unwrap_or_else(|| "UNKNOWN".to_string()),
        relation_id: optional_text(&map, "relation_id")?,
        observed_utc: integer(&map, "observed_utc")?,
        reversible,
        provenance: SourceType::OnlineApi,
        basis: optional_text(&map, "basis")?.unwrap_or_else(|| {
            "Прямая связь сообщена источником в ответе на исходный номер".to_string()
        }),
    })
    .map_err(|error| error.to_string())
}

fn hex_id(value: &str) -> Result<[u8; 16], String> {
    if value.len() != 32 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("RESPONSE_LINK_GROUP".to_string());
    }
    let mut id = [0u8; 16];
    for (index, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)
            .map_err(|_| "RESPONSE_LINK_GROUP".to_string())?;
    }
    Ok(id)
}

fn checked_text(value: &str) -> Result<(), String> {
    if value.len() > MAX_TEXT_BYTES || value.chars().any(char::is_control) {
        Err("RESPONSE_TEXT_LIMIT".to_string())
    } else {
        Ok(())
    }
}

fn text(map: &BTreeMap<String, Json>, key: &str) -> Result<String, String> {
    match map.get(key) {
        Some(Json::String(value)) => {
            checked_text(value)?;
            Ok(value.clone())
        }
        Some(Json::Number(value)) => Ok(value.clone()),
        _ => Err(format!("RESPONSE_FIELD_TYPE: {key}")),
    }
}

fn nonempty(map: &BTreeMap<String, Json>, key: &str) -> Result<String, String> {
    let value = text(map, key)?;
    if value.trim().is_empty() {
        Err(format!("RESPONSE_REQUIRED_FIELD: {key}"))
    } else {
        Ok(value)
    }
}

fn optional_text(map: &BTreeMap<String, Json>, key: &str) -> Result<Option<String>, String> {
    match map.get(key) {
        None | Some(Json::Null) => Ok(None),
        _ => text(map, key).map(Some),
    }
}

fn integer(map: &BTreeMap<String, Json>, key: &str) -> Result<i64, String> {
    match map.get(key) {
        Some(Json::Number(value)) | Some(Json::String(value)) => value
            .parse::<i64>()
            .map_err(|_| format!("QUANTITY_RANGE: {key}")),
        _ => Err(format!("RESPONSE_FIELD_TYPE: {key}")),
    }
}

fn optional_integer(map: &BTreeMap<String, Json>, key: &str) -> Result<Option<i64>, String> {
    match map.get(key) {
        None | Some(Json::Null) => Ok(None),
        _ => integer(map, key).map(Some),
    }
}

pub fn deadline_from_now(milliseconds: u64) -> Result<Instant, String> {
    if !(5_000..=60_000).contains(&milliseconds) {
        return Err("SOURCE_DEADLINE_RANGE".to_string());
    }
    Instant::now()
        .checked_add(Duration::from_millis(milliseconds))
        .ok_or_else(|| "SOURCE_DEADLINE_RANGE".to_string())
}

#[derive(Debug)]
enum XmlEvent {
    Start(String, Vec<(String, String)>, bool),
    End(String),
    Text(String),
}

struct XmlReader<'a> {
    text: &'a str,
    offset: usize,
    stack: Vec<String>,
    declaration: bool,
}

impl<'a> XmlReader<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text: text.strip_prefix('\u{feff}').unwrap_or(text),
            offset: 0,
            stack: Vec::new(),
            declaration: false,
        }
    }

    fn error<T>(&self, code: &'static str) -> Result<T, String> {
        Err(format!(
            "{code}: XML отклонён; внешние ресурсы не запрашиваются"
        ))
    }

    fn next(&mut self) -> Result<Option<XmlEvent>, String> {
        loop {
            if self.offset == self.text.len() {
                if !self.stack.is_empty() {
                    return self.error("RESPONSE_XML_UNCLOSED");
                }
                return Ok(None);
            }
            if self.text.as_bytes()[self.offset].is_ascii_whitespace() {
                self.offset += 1;
                continue;
            }
            if !self.text[self.offset..].starts_with('<') {
                let end = self.text[self.offset..]
                    .find('<')
                    .map(|value| self.offset + value)
                    .unwrap_or(self.text.len());
                let text = xml_decode(&self.text[self.offset..end], false)?;
                self.offset = end;
                return Ok(Some(XmlEvent::Text(text)));
            }
            if self.text[self.offset..].starts_with("<!--") {
                let end = self.text[self.offset + 4..]
                    .find("-->")
                    .map(|value| self.offset + 4 + value + 3)
                    .ok_or_else(|| "RESPONSE_XML_COMMENT".to_string())?;
                if self.text[self.offset + 4..end - 3].contains("--") {
                    return self.error("RESPONSE_XML_COMMENT");
                }
                self.offset = end;
                continue;
            }
            if self.text[self.offset..].starts_with("<![CDATA[") {
                let end = self.text[self.offset + 9..]
                    .find("]]>")
                    .map(|value| self.offset + 9 + value)
                    .ok_or_else(|| "RESPONSE_XML_CDATA".to_string())?;
                let value = &self.text[self.offset + 9..end];
                if value.len() > MAX_TEXT_BYTES {
                    return self.error("RESPONSE_TEXT_LIMIT");
                }
                self.offset = end + 3;
                return Ok(Some(XmlEvent::Text(value.to_string())));
            }
            if self.text[self.offset..].starts_with("<?xml")
                && !self.declaration
                && self.stack.is_empty()
            {
                let end = self.text[self.offset + 5..]
                    .find("?>")
                    .map(|value| self.offset + 5 + value + 2)
                    .ok_or_else(|| "RESPONSE_XML_DECLARATION".to_string())?;
                let declaration = self.text[self.offset + 5..end - 2].to_ascii_lowercase();
                if declaration.contains("encoding")
                    && !declaration.contains("utf-8")
                    && !declaration.contains("utf8")
                {
                    return self.error("RESPONSE_CHARSET");
                }
                self.offset = end;
                self.declaration = true;
                continue;
            }
            if self.text[self.offset..].starts_with("<!")
                || self.text[self.offset..].starts_with("<?")
            {
                return self.error("RESPONSE_XML_EXTERNAL_FORBIDDEN");
            }
            if self.text[self.offset..].starts_with("</") {
                self.offset += 2;
                let name = self.name()?;
                self.byte(b'>')?;
                if self.stack.pop().as_deref() != Some(name.as_str()) {
                    return self.error("RESPONSE_XML_NESTING");
                }
                return Ok(Some(XmlEvent::End(name)));
            }
            self.offset += 1;
            let name = self.name()?;
            if name.eq_ignore_ascii_case("script") {
                return self.error("RESPONSE_XML_SCRIPT_FORBIDDEN");
            }
            let mut attributes = Vec::new();
            loop {
                self.whitespace();
                if self.text.as_bytes().get(self.offset) == Some(&b'/') {
                    self.offset += 1;
                    self.byte(b'>')?;
                    return Ok(Some(XmlEvent::Start(name, attributes, true)));
                }
                if self.text.as_bytes().get(self.offset) == Some(&b'>') {
                    self.offset += 1;
                    self.stack.push(name.clone());
                    if self.stack.len() > MAX_DEPTH {
                        return self.error("RESPONSE_DEPTH_LIMIT");
                    }
                    return Ok(Some(XmlEvent::Start(name, attributes, false)));
                }
                let key = self.name()?;
                if key.to_ascii_lowercase().contains("schemalocation")
                    || attributes.iter().any(|(existing, _)| existing == &key)
                {
                    return self.error("RESPONSE_XML_EXTERNAL_FORBIDDEN");
                }
                self.byte(b'=')?;
                let Some(quote) = self.text.as_bytes().get(self.offset).copied() else {
                    return self.error("RESPONSE_XML_ATTRIBUTE");
                };
                if !matches!(quote, b'\'' | b'"') {
                    return self.error("RESPONSE_XML_ATTRIBUTE");
                }
                self.offset += 1;
                let rest = &self.text[self.offset..];
                let end = rest
                    .find(quote as char)
                    .ok_or_else(|| "RESPONSE_XML_ATTRIBUTE".to_string())?;
                let value = xml_decode(&rest[..end], true)?;
                self.offset += end + 1;
                attributes.push((key, value));
                if attributes.len() > 32 {
                    return self.error("RESPONSE_FIELDS_LIMIT");
                }
            }
        }
    }

    fn whitespace(&mut self) {
        while self
            .text
            .as_bytes()
            .get(self.offset)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.offset += 1;
        }
    }

    fn byte(&mut self, expected: u8) -> Result<(), String> {
        self.whitespace();
        if self.text.as_bytes().get(self.offset) == Some(&expected) {
            self.offset += 1;
            Ok(())
        } else {
            self.error("RESPONSE_FORMAT")
        }
    }

    fn name(&mut self) -> Result<String, String> {
        let start = self.offset;
        while self.text.as_bytes().get(self.offset).is_some_and(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b':' | b'.')
        }) {
            self.offset += 1;
        }
        if start == self.offset || self.offset - start > 128 {
            return self.error("RESPONSE_XML_NAME");
        }
        Ok(self.text[start..self.offset].to_string())
    }
}

#[derive(Debug)]
pub(crate) struct XmlNode {
    pub name: String,
    pub namespace: Option<String>,
    pub text: String,
    pub children: Vec<XmlNode>,
}

fn append_xml_node(
    stack: &mut [(String, XmlNode, BTreeMap<String, String>)],
    root: &mut Option<XmlNode>,
    node: XmlNode,
) -> Result<(), String> {
    if let Some((_, parent, _)) = stack.last_mut() {
        parent.children.push(node);
    } else if root.is_none() {
        *root = Some(node);
    } else {
        return Err("RESPONSE_XML_MULTIPLE_ROOTS".to_string());
    }
    Ok(())
}

pub(crate) fn parse_xml_document(
    bytes: &[u8],
    context: &ResponseContext<'_>,
) -> Result<XmlNode, String> {
    const MAX_NODES: usize = 50_000;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err("RESPONSE_LIMIT: тело ответа превышает 16 МиБ после decompress".to_string());
    }
    context.cancel.check()?;
    if Instant::now() >= context.deadline {
        return Err("DEADLINE_EXCEEDED: XML разбор не начат до истечения общего срока".to_string());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "RESPONSE_CHARSET: поддерживается проверенный UTF-8".to_string())?;
    let mut reader = XmlReader::new(text);
    let mut stack: Vec<(String, XmlNode, BTreeMap<String, String>)> = Vec::new();
    let mut root = None;
    let mut nodes = 0usize;
    let mut events = 0usize;
    while let Some(event) = reader.next()? {
        events += 1;
        if events.is_multiple_of(256) {
            context.cancel.check()?;
            if Instant::now() >= context.deadline {
                return Err("DEADLINE_EXCEEDED: XML разбор превысил общий срок".to_string());
            }
        }
        match event {
            XmlEvent::Start(raw_name, attributes, self_closing) => {
                nodes += 1;
                if nodes > MAX_NODES {
                    return Err("RESPONSE_XML_NODE_LIMIT".to_string());
                }
                if stack.is_empty() && root.is_some() {
                    return Err("RESPONSE_XML_MULTIPLE_ROOTS".to_string());
                }
                let mut namespaces = stack
                    .last()
                    .map(|(_, _, namespaces)| namespaces.clone())
                    .unwrap_or_default();
                for (key, value) in attributes {
                    if key == "xmlns" {
                        namespaces.insert(String::new(), value);
                    } else if let Some(prefix) = key.strip_prefix("xmlns:") {
                        namespaces.insert(prefix.to_string(), value);
                    }
                }
                let prefix = raw_name.split_once(':').map_or("", |(prefix, _)| prefix);
                let namespace = namespaces.get(prefix).cloned();
                let name = raw_name.rsplit(':').next().unwrap_or(&raw_name).to_string();
                let node = XmlNode {
                    name,
                    namespace,
                    text: String::new(),
                    children: Vec::new(),
                };
                if self_closing {
                    append_xml_node(&mut stack, &mut root, node)?;
                } else {
                    stack.push((raw_name, node, namespaces));
                }
            }
            XmlEvent::End(_) => {
                let (_, node, _) = stack
                    .pop()
                    .ok_or_else(|| "RESPONSE_XML_NESTING".to_string())?;
                append_xml_node(&mut stack, &mut root, node)?;
            }
            XmlEvent::Text(value) => {
                let Some((_, node, _)) = stack.last_mut() else {
                    if value.trim().is_empty() {
                        continue;
                    }
                    return Err("RESPONSE_XML_TEXT_ROOT".to_string());
                };
                if node.text.len().saturating_add(value.len()) > MAX_TEXT_BYTES
                    && (!node.text.trim().is_empty() || !value.trim().is_empty())
                {
                    return Err("RESPONSE_TEXT_LIMIT".to_string());
                }
                node.text.push_str(&value);
            }
        }
    }
    if !stack.is_empty() {
        return Err("RESPONSE_XML_UNCLOSED".to_string());
    }
    context.cancel.check()?;
    if Instant::now() >= context.deadline {
        return Err("DEADLINE_EXCEEDED: XML разбор превысил общий срок".to_string());
    }
    root.ok_or_else(|| "RESPONSE_XML_EMPTY".to_string())
}

fn xml_decode(text: &str, attribute: bool) -> Result<String, String> {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        result.push_str(&rest[..index]);
        let entity = &rest[index + 1..];
        let end = entity
            .find(';')
            .ok_or_else(|| "RESPONSE_XML_ENTITY".to_string())?;
        let name = &entity[..end];
        let character = match name {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = name
                    .strip_prefix("#x")
                    .map(|value| (value, 16))
                    .or_else(|| name.strip_prefix("#X").map(|value| (value, 16)))
                    .or_else(|| name.strip_prefix('#').map(|value| (value, 10)))
                    .ok_or_else(|| {
                        "RESPONSE_XML_EXTERNAL_FORBIDDEN: entity не раскрывается".to_string()
                    })?;
                let value = u32::from_str_radix(number.0, number.1)
                    .map_err(|_| "RESPONSE_XML_ENTITY".to_string())?;
                char::from_u32(value).ok_or_else(|| "RESPONSE_XML_ENTITY".to_string())?
            }
        };
        result.push(character);
        rest = &entity[end + 1..];
        if result.len() > MAX_TEXT_BYTES {
            return Err("RESPONSE_TEXT_LIMIT".to_string());
        }
    }
    result.push_str(rest);
    if result.len() > MAX_TEXT_BYTES
        || result
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\t' | '\r' | '\n'))
        || (attribute
            && result
                .chars()
                .any(|character| matches!(character, '<' | '>')))
    {
        return Err("RESPONSE_TEXT_LIMIT".to_string());
    }
    Ok(result)
}

fn xml_field(
    reader: &mut XmlReader<'_>,
    name: String,
    empty: bool,
) -> Result<(String, Json), String> {
    if empty {
        return Ok((name, Json::String(String::new())));
    }
    let mut value = String::new();
    loop {
        match reader.next()? {
            Some(XmlEvent::Text(text)) => {
                if value.len().saturating_add(text.len()) > MAX_TEXT_BYTES {
                    return Err("RESPONSE_TEXT_LIMIT".to_string());
                }
                value.push_str(&text);
            }
            Some(XmlEvent::End(end)) if end == name => return Ok((name, Json::String(value))),
            _ => return Err("RESPONSE_ROW_SCHEMA".to_string()),
        }
    }
}

fn parse_xml(
    text: &str,
    context: &ResponseContext<'_>,
    output: &mut Output<'_, '_>,
) -> Result<(), String> {
    let mut validator = XmlReader::new(text);
    while validator.next()?.is_some() {
        context.cancel.check()?;
        if Instant::now() >= context.deadline {
            return Err(
                "DEADLINE_EXCEEDED: XML проверка структуры превысила общий срок".to_string(),
            );
        }
    }
    let mut reader = XmlReader::new(text);
    let root = loop {
        match reader.next()? {
            Some(XmlEvent::Text(value)) if value.trim().is_empty() => {}
            Some(XmlEvent::Start(name, attributes, false)) => break (name, attributes),
            _ => return Err("RESPONSE_XML_SCHEMA".to_string()),
        }
    };
    if root.0 != "partsprice"
        || root.1.len() != 2
        || root
            .1
            .iter()
            .any(|(name, _)| !matches!(name.as_str(), "schema" | "search_id"))
        || root
            .1
            .iter()
            .find(|(name, _)| name == "schema")
            .map(|(_, value)| value.as_str())
            != Some(CONTRACT)
        || root
            .1
            .iter()
            .find(|(name, _)| name == "search_id")
            .map(|(_, value)| value.as_str())
            != Some(crate::sha256::hex(&context.search_id).as_str())
    {
        return Err("RESPONSE_XML_SCHEMA".to_string());
    }
    let mut offers_seen = false;
    let mut links_seen = false;
    let mut root_closed = false;
    while let Some(event) = reader.next()? {
        context.cancel.check()?;
        if Instant::now() >= context.deadline {
            return Err("DEADLINE_EXCEEDED: XML разбор превысил общий срок".to_string());
        }
        match event {
            XmlEvent::Text(value) if value.trim().is_empty() => {}
            XmlEvent::End(name) if name == "partsprice" => {
                root_closed = true;
                break;
            }
            XmlEvent::Start(name, attributes, empty)
                if name == "incomplete" && attributes.is_empty() && !offers_seen =>
            {
                let (_, value) = xml_field(&mut reader, name, empty)?;
                output.summary.incomplete = match value {
                    Json::String(value) if value == "true" => true,
                    Json::String(value) if value == "false" => false,
                    _ => return Err("RESPONSE_FIELD_TYPE: incomplete".to_string()),
                };
            }
            XmlEvent::Start(name, attributes, false)
                if name == "analog_links"
                    && attributes.is_empty()
                    && !offers_seen
                    && !links_seen =>
            {
                links_seen = true;
                loop {
                    match reader.next()? {
                        Some(XmlEvent::Text(value)) if value.trim().is_empty() => {}
                        Some(XmlEvent::End(end)) if end == "analog_links" => break,
                        Some(XmlEvent::Start(name, attributes, empty))
                            if name == "analog_link" && attributes.is_empty() =>
                        {
                            let mut fields = Vec::new();
                            if !empty {
                                loop {
                                    match reader.next()? {
                                        Some(XmlEvent::Text(value)) if value.trim().is_empty() => {}
                                        Some(XmlEvent::End(end)) if end == "analog_link" => break,
                                        Some(XmlEvent::Start(name, attributes, empty))
                                            if attributes.is_empty() =>
                                        {
                                            let field = xml_field(&mut reader, name, empty)?;
                                            if fields.iter().any(|(key, _)| key == &field.0) {
                                                return Err("RESPONSE_DUPLICATE_FIELD".to_string());
                                            }
                                            fields.push(field);
                                        }
                                        _ => return Err("RESPONSE_LINK_SCHEMA".to_string()),
                                    }
                                }
                            }
                            output
                                .summary
                                .analog_links
                                .push(analog_link(fields, context)?);
                        }
                        _ => return Err("RESPONSE_LINK_SCHEMA".to_string()),
                    }
                }
            }
            XmlEvent::Start(name, attributes, false)
                if name == "offers" && attributes.is_empty() && !offers_seen =>
            {
                offers_seen = true;
                loop {
                    match reader.next()? {
                        Some(XmlEvent::Text(value)) if value.trim().is_empty() => {}
                        Some(XmlEvent::End(end)) if end == "offers" => break,
                        Some(XmlEvent::Start(name, attributes, empty))
                            if name == "offer" && attributes.is_empty() =>
                        {
                            let mut fields = Vec::new();
                            if !empty {
                                loop {
                                    match reader.next()? {
                                        Some(XmlEvent::Text(value)) if value.trim().is_empty() => {}
                                        Some(XmlEvent::End(end)) if end == "offer" => break,
                                        Some(XmlEvent::Start(name, attributes, empty))
                                            if attributes.is_empty() =>
                                        {
                                            let field = xml_field(&mut reader, name, empty)?;
                                            if fields.iter().any(|(key, _)| key == &field.0) {
                                                return Err("RESPONSE_DUPLICATE_FIELD".to_string());
                                            }
                                            fields.push(field);
                                        }
                                        _ => return Err("RESPONSE_ROW_SCHEMA".to_string()),
                                    }
                                }
                            }
                            output.row(fields)?;
                        }
                        _ => return Err("RESPONSE_ROW_SCHEMA".to_string()),
                    }
                }
            }
            _ => return Err("RESPONSE_XML_SCHEMA".to_string()),
        }
    }
    if !root_closed || !offers_seen {
        return Err("RESPONSE_XML_SCHEMA".to_string());
    }
    while let Some(event) = reader.next()? {
        match event {
            XmlEvent::Text(value) if value.trim().is_empty() => {}
            _ => return Err("RESPONSE_TRAILING_DATA".to_string()),
        }
    }
    Ok(())
}
