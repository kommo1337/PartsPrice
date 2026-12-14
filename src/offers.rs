use std::cmp::Ordering;
use std::collections::HashMap;

use crate::db::{StockSearchRow, new_uuid};
use crate::input::NumberType;
use crate::numbers;

pub const MAX_KOP: i64 = 99_999_999_999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceBasis {
    PerUnit,
    PerPackage,
    Unknown,
}

impl PriceBasis {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "PER_UNIT" => Some(Self::PerUnit),
            "PER_PACKAGE" => Some(Self::PerPackage),
            "UNKNOWN" => Some(Self::Unknown),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PerUnit => "PER_UNIT",
            Self::PerPackage => "PER_PACKAGE",
            Self::Unknown => "UNKNOWN",
        }
    }
    pub fn order_unit(self) -> &'static str {
        match self {
            Self::PerPackage => "PACKAGE",
            Self::PerUnit => "ITEM",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchType {
    Exact,
    NumberMatchUnknownType,
    DirectAnalog,
    SourceReplacementUnknown,
}

impl MatchType {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "EXACT" => Some(Self::Exact),
            "NUMBER_MATCH_UNKNOWN_TYPE" => Some(Self::NumberMatchUnknownType),
            "DIRECT_ANALOG" => Some(Self::DirectAnalog),
            "SOURCE_REPLACEMENT_UNKNOWN" => Some(Self::SourceReplacementUnknown),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "EXACT",
            Self::NumberMatchUnknownType => "NUMBER_MATCH_UNKNOWN_TYPE",
            Self::DirectAnalog => "DIRECT_ANALOG",
            Self::SourceReplacementUnknown => "SOURCE_REPLACEMENT_UNKNOWN",
        }
    }
    pub fn rank(self) -> u8 {
        match self {
            Self::Exact => 0,
            Self::NumberMatchUnknownType => 1,
            Self::DirectAnalog => 2,
            Self::SourceReplacementUnknown => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvailabilityStatus {
    InStock,
    OutOfStock,
    Unknown,
}

impl AvailabilityStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "IN_STOCK" => Some(Self::InStock),
            "OUT_OF_STOCK" => Some(Self::OutOfStock),
            "UNKNOWN" => Some(Self::Unknown),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InStock => "IN_STOCK",
            Self::OutOfStock => "OUT_OF_STOCK",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Availability {
    pub status: AvailabilityStatus,
    pub exact: Option<i64>,
    pub lower_bound: Option<i64>,
    pub raw: Option<String>,
}

impl Availability {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(Self::unknown(None));
        }
        if raw.bytes().all(|value| value.is_ascii_digit()) {
            let exact = raw
                .parse::<i64>()
                .map_err(|_| "AVAILABILITY_RANGE: количество вне i64".to_string())?;
            return Ok(Self {
                status: if exact == 0 {
                    AvailabilityStatus::OutOfStock
                } else {
                    AvailabilityStatus::InStock
                },
                exact: Some(exact),
                lower_bound: None,
                raw: Some(raw.to_string()),
            });
        }
        if let Some(value) = raw.strip_prefix('>')
            && !value.is_empty()
            && value.bytes().all(|value| value.is_ascii_digit())
        {
            let bound = value
                .parse::<i64>()
                .map_err(|_| "AVAILABILITY_RANGE: нижняя граница вне i64".to_string())?
                .checked_add(1)
                .ok_or_else(|| "AVAILABILITY_RANGE: переполнение нижней границы".to_string())?;
            return Ok(Self {
                status: AvailabilityStatus::InStock,
                exact: None,
                lower_bound: Some(bound),
                raw: Some(raw.to_string()),
            });
        }
        if matches!(raw, "мало" | "в наличии" | "есть") {
            return Ok(Self {
                status: AvailabilityStatus::InStock,
                exact: None,
                lower_bound: None,
                raw: Some(raw.to_string()),
            });
        }
        if raw == "Нет" || raw == "нет" {
            return Ok(Self {
                status: AvailabilityStatus::OutOfStock,
                exact: Some(0),
                lower_bound: None,
                raw: Some(raw.to_string()),
            });
        }
        Ok(Self::unknown(Some(raw.to_string())))
    }

    pub fn unknown(raw: Option<String>) -> Self {
        Self {
            status: AvailabilityStatus::Unknown,
            exact: None,
            lower_bound: None,
            raw,
        }
    }

    pub fn stock(quantity: i64) -> Self {
        Self {
            status: if quantity == 0 {
                AvailabilityStatus::OutOfStock
            } else {
                AvailabilityStatus::InStock
            },
            exact: Some(quantity),
            lower_bound: None,
            raw: Some(quantity.to_string()),
        }
    }

    pub fn label(&self) -> String {
        match self.status {
            AvailabilityStatus::Unknown => "Не указано".to_string(),
            AvailabilityStatus::OutOfStock => "Нет".to_string(),
            AvailabilityStatus::InStock => {
                if let Some(exact) = self.exact {
                    format!("{exact} шт.")
                } else if let Some(raw) = &self.raw {
                    raw.clone()
                } else {
                    "В наличии; количество неизвестно".to_string()
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryUnit {
    Hours,
    CalendarDays,
    BusinessDays,
    Unknown,
}

impl DeliveryUnit {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "HOURS" => Some(Self::Hours),
            "CALENDAR_DAYS" => Some(Self::CalendarDays),
            "BUSINESS_DAYS" => Some(Self::BusinessDays),
            "UNKNOWN" => Some(Self::Unknown),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hours => "HOURS",
            Self::CalendarDays => "CALENDAR_DAYS",
            Self::BusinessDays => "BUSINESS_DAYS",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub unit: DeliveryUnit,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub raw: Option<String>,
    pub incomplete: bool,
}

impl Delivery {
    pub fn new(
        unit: DeliveryUnit,
        min: Option<i64>,
        max: Option<i64>,
        raw: Option<String>,
    ) -> Result<Self, String> {
        if min.is_some_and(|value| value < 0) || max.is_some_and(|value| value < 0) {
            return Err("DELIVERY_RANGE: срок неотрицателен".to_string());
        }
        if let (Some(min), Some(max)) = (min, max)
            && min > max
        {
            return Err("DELIVERY_RANGE: min больше max".to_string());
        }
        if unit == DeliveryUnit::Unknown && (min.is_some() || max.is_some()) {
            return Err("DELIVERY_UNKNOWN: неизвестный срок не задаётся числом".to_string());
        }
        if unit != DeliveryUnit::Unknown && (min.is_none() || max.is_none()) {
            return Err("DELIVERY_REQUIRED: укажите min и max либо UNKNOWN".to_string());
        }
        Ok(Self {
            unit,
            min,
            max,
            raw,
            incomplete: false,
        })
    }

    pub fn unknown() -> Self {
        Self {
            unit: DeliveryUnit::Unknown,
            min: None,
            max: None,
            raw: None,
            incomplete: false,
        }
    }

    pub fn label(&self) -> String {
        if self.unit == DeliveryUnit::Unknown {
            return "Не указан".to_string();
        }
        let unit = match self.unit {
            DeliveryUnit::Hours => "ч.",
            DeliveryUnit::CalendarDays => "календ. дн.",
            DeliveryUnit::BusinessDays => "раб. дн.",
            DeliveryUnit::Unknown => unreachable!(),
        };
        match (self.min, self.max) {
            (Some(min), Some(max)) if min == max => format!("{min} {unit}"),
            (Some(min), Some(max)) => format!("{min}–{max} {unit}"),
            _ => "Не указан".to_string(),
        }
    }

    fn sort_key(&self) -> (u8, i128, i128) {
        match self.unit {
            DeliveryUnit::Unknown => (2, 0, 0),
            DeliveryUnit::BusinessDays => (
                1,
                i128::from(self.max.unwrap_or(i64::MAX)),
                i128::from(self.min.unwrap_or(i64::MAX)),
            ),
            DeliveryUnit::Hours | DeliveryUnit::CalendarDays => {
                let factor = if self.unit == DeliveryUnit::CalendarDays {
                    24
                } else {
                    1
                };
                (
                    0,
                    i128::from(self.max.unwrap_or(i64::MAX)) * factor,
                    i128::from(self.min.unwrap_or(i64::MAX)) * factor,
                )
            }
        }
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        self.sort_key()
            .cmp(&other.sort_key())
            .then_with(|| self.label().cmp(&other.label()))
    }

    pub fn passes(&self, maximum: i64, unit: DeliveryUnit) -> bool {
        if maximum < 0 || self.unit == DeliveryUnit::Unknown {
            return false;
        }
        if self.unit == DeliveryUnit::BusinessDays || unit == DeliveryUnit::BusinessDays {
            return self.unit == unit && self.max.is_some_and(|value| value <= maximum);
        }
        let self_factor = if self.unit == DeliveryUnit::CalendarDays {
            24
        } else {
            1
        };
        let filter_factor = if unit == DeliveryUnit::CalendarDays {
            24
        } else {
            1
        };
        self.max.is_some_and(|value| {
            i128::from(value) * self_factor <= i128::from(maximum) * filter_factor
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceType {
    OwnStock,
    Manual,
    OnlineApi,
    OnlineHtml,
}

impl SourceType {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "OWN_STOCK" => Some(Self::OwnStock),
            "MANUAL" => Some(Self::Manual),
            "ONLINE_API" => Some(Self::OnlineApi),
            "ONLINE_HTML" => Some(Self::OnlineHtml),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OwnStock => "OWN_STOCK",
            Self::Manual => "MANUAL",
            Self::OnlineApi => "ONLINE_API",
            Self::OnlineHtml => "ONLINE_HTML",
        }
    }
    pub fn provenance(self) -> &'static str {
        self.as_str()
    }
    pub fn supplier_order_eligible(self) -> bool {
        matches!(self, Self::OnlineApi)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceOrigin {
    None,
    Rule,
    Manual,
}

impl PriceOrigin {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "NONE" => Some(Self::None),
            "RULE" => Some(Self::Rule),
            "MANUAL" => Some(Self::Manual),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Rule => "RULE",
            Self::Manual => "MANUAL",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    pub id: [u8; 16],
    pub source_line: usize,
    pub raw: String,
    pub normalized: String,
    pub selected_type: NumberType,
    pub requested_qty: i64,
    pub stock_issue_state: StockIssueState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StockIssueState {
    None,
    Pending,
    IssuedByOperator,
}

impl StockIssueState {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "NONE" => Some(Self::None),
            "PENDING" => Some(Self::Pending),
            "ISSUED_BY_OPERATOR" => Some(Self::IssuedByOperator),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Pending => "PENDING",
            Self::IssuedByOperator => "ISSUED_BY_OPERATOR",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Offer {
    pub id: [u8; 16],
    pub group_id: [u8; 16],
    pub search_id: Option<[u8; 16]>,
    pub source_attempt_id: [u8; 16],
    pub source_id: Option<[u8; 16]>,
    pub source_type: SourceType,
    pub supplier: String,
    pub warehouse: Option<String>,
    pub supplier_offer_id: Option<String>,
    pub external_url: Option<String>,
    pub warehouse_id: Option<String>,
    pub brand: Option<String>,
    pub offered_raw: String,
    pub offered_normalized: String,
    pub offered_type: String,
    pub name: String,
    pub match_type: MatchType,
    pub purchase_kop: Option<i64>,
    pub currency: String,
    pub basis: PriceBasis,
    pub package_item_qty: i64,
    pub availability: Availability,
    pub delivery: Delivery,
    pub minimum_order_qty: i64,
    pub order_step_qty: i64,
    pub default_step_semantics: bool,
    pub maximum_qty: Option<i64>,
    pub observed_utc: i64,
    pub expires_utc: Option<i64>,
    pub observed_raw: Option<String>,
    pub analog_provenance: Option<String>,
    pub comment: Option<String>,
    pub diagnostic: Option<String>,
    pub duplicate_count: u32,
    pub duplicate_conflict: bool,
    pub sale_price_kop: Option<i64>,
    pub price_origin: PriceOrigin,
    pub rule_snapshot_json: String,
    pub order_qty: i64,
    pub offered_qty: i64,
    pub actual_items: i64,
    pub partial_confirmed: bool,
    pub quantity_confirmed: bool,
    pub in_proposal: bool,
    pub primary: bool,
}

impl Offer {
    pub fn from_stock(row: &StockSearchRow, search_id: [u8; 16]) -> Result<Self, String> {
        let stock = &row.offer;
        Ok(Self {
            id: new_uuid().map_err(|error| error.to_string())?,
            group_id: row.group_id,
            search_id: Some(search_id),
            source_attempt_id: search_id,
            source_id: None,
            source_type: SourceType::OwnStock,
            supplier: "Собственный склад".to_string(),
            warehouse: Some("Собственный склад".to_string()),
            supplier_offer_id: None,
            external_url: None,
            warehouse_id: Some(stock.external_id.clone()),
            brand: stock.brand.clone(),
            offered_raw: stock.raw_number.clone(),
            offered_normalized: numbers::normalize(&stock.raw_number)?,
            offered_type: stock.number_type.clone(),
            name: stock.name.clone(),
            match_type: MatchType::parse(&row.match_type)
                .ok_or_else(|| "STOCK_MATCH_TYPE".to_string())?,
            purchase_kop: None,
            currency: "RUB".to_string(),
            basis: PriceBasis::PerUnit,
            package_item_qty: 1,
            availability: Availability::stock(stock.available_qty),
            delivery: Delivery::unknown(),
            minimum_order_qty: 1,
            order_step_qty: 1,
            default_step_semantics: true,
            maximum_qty: Some(stock.available_qty),
            observed_utc: row.observed_utc,
            expires_utc: None,
            observed_raw: None,
            analog_provenance: row.analog_provenance.clone(),
            comment: None,
            diagnostic: None,
            duplicate_count: 1,
            duplicate_conflict: false,
            sale_price_kop: stock.sale_price_kop,
            price_origin: PriceOrigin::Manual,
            rule_snapshot_json: "{}".to_string(),
            order_qty: 0,
            offered_qty: stock.available_qty,
            actual_items: 0,
            partial_confirmed: false,
            quantity_confirmed: false,
            in_proposal: false,
            primary: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn manual(
        group: &Group,
        source_id: [u8; 16],
        supplier: String,
        brand: Option<String>,
        offered_raw: String,
        offered_type: String,
        name: String,
        match_type: MatchType,
        purchase_kop: i64,
        basis: PriceBasis,
        package_item_qty: i64,
        availability: Availability,
        delivery: Delivery,
        minimum_order_qty: i64,
        order_step_qty: i64,
        warehouse: Option<String>,
        observed_utc: i64,
        external_url: Option<String>,
        comment: Option<String>,
        supplier_offer_id: Option<String>,
    ) -> Result<Self, String> {
        if supplier.trim().is_empty() || name.trim().is_empty() {
            return Err("MANUAL_REQUIRED: поставщик и наименование обязательны".to_string());
        }
        if NumberType::parse(&offered_type).is_none_or(|value| value == NumberType::Auto) {
            return Err("MANUAL_NUMBER_TYPE: выберите конкретный тип номера".to_string());
        }
        if package_item_qty <= 0 || (basis == PriceBasis::PerUnit && package_item_qty != 1) {
            return Err("PACKAGE_INVALID: некорректный размер упаковки".to_string());
        }
        if minimum_order_qty < 0 || order_step_qty <= 0 {
            return Err("MOQ_INVALID: MOQ≥0 и step>0".to_string());
        }
        if !(0..=MAX_KOP).contains(&purchase_kop) {
            return Err("PRICE_RANGE: закупочная цена вне диапазона".to_string());
        }
        if let Some(url) = &external_url {
            validate_https_url(url)?;
        }
        let normalized = numbers::normalize(&offered_raw)?;
        let valid_match = match match_type {
            MatchType::Exact => {
                group.selected_type != NumberType::Auto
                    && group.selected_type.as_str() == offered_type
                    && group.normalized == normalized
            }
            MatchType::NumberMatchUnknownType => {
                group.selected_type == NumberType::Auto && group.normalized == normalized
            }
            MatchType::DirectAnalog | MatchType::SourceReplacementUnknown => true,
        };
        if !valid_match {
            return Err("MATCH_NUMBER_MISMATCH: EXACT/NUMBER_MATCH требует согласованные normalized и тип исходной группы".to_string());
        }
        let offered_qty = availability.exact.unwrap_or(0);
        let diagnostic = if purchase_kop == 0 {
            Some("ZERO_PURCHASE: автоматический расчёт и API order запрещены".to_string())
        } else if basis == PriceBasis::Unknown {
            Some("UNKNOWN_BASIS: автоматический расчёт и API order запрещены".to_string())
        } else {
            None
        };
        Ok(Self {
            id: new_uuid().map_err(|error| error.to_string())?,
            group_id: group.id,
            search_id: None,
            source_attempt_id: new_uuid().map_err(|error| error.to_string())?,
            source_id: Some(source_id),
            source_type: SourceType::Manual,
            supplier,
            warehouse,
            supplier_offer_id,
            external_url,
            warehouse_id: None,
            brand,
            offered_raw,
            offered_normalized: normalized,
            offered_type,
            name,
            match_type,
            purchase_kop: Some(purchase_kop),
            currency: "RUB".to_string(),
            basis,
            package_item_qty,
            availability,
            delivery,
            minimum_order_qty,
            order_step_qty,
            default_step_semantics: true,
            maximum_qty: None,
            observed_utc,
            expires_utc: None,
            observed_raw: None,
            analog_provenance: None,
            comment,
            diagnostic,
            duplicate_count: 1,
            duplicate_conflict: false,
            sale_price_kop: None,
            price_origin: PriceOrigin::None,
            rule_snapshot_json: "{}".to_string(),
            order_qty: 0,
            offered_qty,
            actual_items: 0,
            partial_confirmed: false,
            quantity_confirmed: false,
            in_proposal: true,
            primary: false,
        })
    }

    pub fn source_label(&self) -> &str {
        match self.source_type {
            SourceType::OwnStock => "Собственный склад",
            SourceType::Manual => "Ручной ввод",
            SourceType::OnlineApi => "ONLINE_API",
            SourceType::OnlineHtml => "ONLINE_HTML",
        }
    }

    pub fn purchase_label(&self) -> String {
        match self.purchase_kop {
            Some(value) => format!(
                "{}.{:02} RUB / {}{}",
                value / 100,
                value % 100,
                self.basis.as_str(),
                if self.basis == PriceBasis::PerPackage {
                    format!(" ({} шт.)", self.package_item_qty)
                } else {
                    String::new()
                }
            ),
            None => "Не указана".to_string(),
        }
    }

    pub fn sale_label(&self) -> String {
        self.sale_price_kop.map_or_else(
            || "Цена не задана".to_string(),
            |value| format!("{}.{:02} RUB", value / 100, value % 100),
        )
    }

    pub fn set_manual_price(&mut self, value: i64) -> Result<(), String> {
        if !(0..=MAX_KOP).contains(&value) {
            return Err("PRICE_RANGE".to_string());
        }
        if self.basis == PriceBasis::Unknown {
            return Err("UNKNOWN_BASIS: сначала сверьте и укажите basis".to_string());
        }
        self.sale_price_kop = Some(value);
        self.price_origin = PriceOrigin::Manual;
        self.rule_snapshot_json = "{}".to_string();
        Ok(())
    }

    pub fn shortage(&self, requested: i64) -> Option<i64> {
        self.availability
            .exact
            .filter(|available| *available < requested)
            .map(|available| requested - available)
    }

    pub fn diagnostic_label(&self) -> String {
        let mut values = Vec::new();
        if let Some(diagnostic) = &self.diagnostic {
            values.push(diagnostic.clone());
        }
        if self.duplicate_conflict {
            values.push("CONFLICT: один offer ID имеет разные условия".to_string());
        }
        if self.duplicate_count > 1 {
            values.push(format!("Идентичных копий: {}", self.duplicate_count));
        }
        if let Some(provenance) = &self.analog_provenance {
            values.push(provenance.clone());
        }
        if values.is_empty() {
            "OK".to_string()
        } else {
            values.join("; ")
        }
    }

    pub fn api_order_eligible(&self) -> bool {
        self.source_type.supplier_order_eligible()
            && self.currency == "RUB"
            && self.purchase_kop.is_some_and(|value| value > 0)
            && self.basis != PriceBasis::Unknown
            && self.package_item_qty > 0
            && (self.basis != PriceBasis::PerUnit || self.package_item_qty == 1)
            && self.minimum_order_qty >= 0
            && self.order_step_qty > 0
            && self.maximum_qty.is_none_or(|value| value >= 0)
            && !self.duplicate_conflict
            && self.default_step_semantics
    }

    fn identity_key(&self) -> String {
        let mut key = String::new();
        push_key(&mut key, self.source_type.as_str());
        push_key(&mut key, &crate::sha256::hex(&self.group_id));
        push_key(
            &mut key,
            &self
                .source_id
                .as_ref()
                .map_or_else(|| "OWN_STOCK".to_string(), |id| crate::sha256::hex(id)),
        );
        push_key(&mut key, &crate::sha256::hex(&self.source_attempt_id));
        if let Some(id) = &self.supplier_offer_id {
            push_key(&mut key, "OFFER_ID");
            push_key(&mut key, id);
        } else {
            push_key(&mut key, "COMMERCIAL");
            self.commercial_key(&mut key);
        }
        key
    }

    fn commercial_key(&self, key: &mut String) {
        for value in [
            self.supplier.as_str(),
            self.offered_normalized.as_str(),
            self.offered_type.as_str(),
            self.name.as_str(),
            self.currency.as_str(),
            self.match_type.as_str(),
            self.basis.as_str(),
            self.source_type.as_str(),
        ] {
            push_key(key, value);
        }
        for value in [
            &self.warehouse,
            &self.warehouse_id,
            &self.brand,
            &self.external_url,
            &self.analog_provenance,
        ] {
            push_key(key, value.as_deref().unwrap_or("\0"));
        }
        for value in [
            self.purchase_kop.unwrap_or(-1),
            self.package_item_qty,
            self.availability.exact.unwrap_or(-1),
            self.availability.lower_bound.unwrap_or(-1),
            self.delivery.min.unwrap_or(-1),
            self.delivery.max.unwrap_or(-1),
            self.minimum_order_qty,
            self.order_step_qty,
            self.maximum_qty.unwrap_or(-1),
        ] {
            push_key(key, &value.to_string());
        }
        push_key(key, self.availability.status.as_str());
        push_key(key, self.availability.raw.as_deref().unwrap_or("\0"));
        push_key(key, self.delivery.unit.as_str());
        push_key(key, self.delivery.raw.as_deref().unwrap_or("\0"));
    }

    fn same_commercial(&self, other: &Self) -> bool {
        let mut left = String::new();
        let mut right = String::new();
        self.commercial_key(&mut left);
        other.commercial_key(&mut right);
        left == right
            && self.source_id == other.source_id
            && self.source_attempt_id == other.source_attempt_id
            && self.supplier_offer_id == other.supplier_offer_id
    }
}

fn push_key(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

pub fn validate_https_url(value: &str) -> Result<(), String> {
    if value.len() > 2048 || value.chars().any(char::is_control) {
        return Err("URL_INVALID".to_string());
    }
    let remainder = value
        .strip_prefix("https://")
        .ok_or_else(|| "URL_HTTPS_REQUIRED: разрешён только HTTPS".to_string())?;
    let host = remainder.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || host.contains('@') || host.chars().any(char::is_whitespace) {
        return Err("URL_HOST_INVALID".to_string());
    }
    Ok(())
}

pub fn dedup(rows: &mut Vec<Offer>) -> Result<(), String> {
    let mut result: Vec<Offer> = Vec::with_capacity(rows.len());
    let mut keys = HashMap::<String, Vec<usize>>::new();
    for mut offer in rows.drain(..) {
        let key = offer.identity_key();
        let mut merged = false;
        if let Some(indices) = keys.get(&key) {
            for index in indices {
                if result[*index].same_commercial(&offer) {
                    result[*index].duplicate_count = result[*index]
                        .duplicate_count
                        .checked_add(offer.duplicate_count)
                        .ok_or_else(|| "DEDUP_COUNT_OVERFLOW".to_string())?;
                    merged = true;
                    break;
                }
            }
        }
        if !merged {
            if offer.supplier_offer_id.is_some()
                && let Some(indices) = keys.get(&key)
                && !indices.is_empty()
            {
                offer.duplicate_conflict = true;
                for index in indices {
                    result[*index].duplicate_conflict = true;
                }
            }
            keys.entry(key).or_default().push(result.len());
            result.push(offer);
        }
    }
    *rows = result;
    Ok(())
}

pub fn default_order(rows: &mut [Offer], groups: &[Group]) {
    let group_lines = |id: &[u8; 16]| {
        groups
            .iter()
            .find(|group| &group.id == id)
            .map(|group| group.source_line)
            .unwrap_or(usize::MAX)
    };
    rows.sort_by(|left, right| {
        left.match_type
            .rank()
            .cmp(&right.match_type.rank())
            .then_with(|| match (left.sale_price_kop, right.sale_price_kop) {
                (Some(left), Some(right)) => left.cmp(&right),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
            .then_with(|| left.delivery.compare(&right.delivery))
            .then_with(|| group_lines(&left.group_id).cmp(&group_lines(&right.group_id)))
    });
}
