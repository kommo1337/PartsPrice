use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::sha256::{self, Sha256};
use crate::win32::{
    FileTime, MoveFileExW, SystemTimeToFileTime, WindowsSystemTime, os_error, wide,
};

const MAX_KOP: i64 = 99_999_999_999;
const PAGE_WIDTH: i32 = 595;
const PAGE_HEIGHT: i32 = 842;
const MARGIN: i32 = 36;
const BOTTOM: i32 = 44;
const COLUMN_WIDTHS: [i32; 6] = [25, 169, 119, 76, 67, 67];
const FONT: &[u8] = include_bytes!("../resources/NotoSans-PartsPrice.ttf");

#[derive(Clone)]
pub struct ClientLine {
    pub name: String,
    pub brand: Option<String>,
    pub number: String,
    pub match_type: String,
    pub provenance: String,
    pub primary: bool,
    pub requested_qty: i64,
    pub order_qty: i64,
    pub offered_qty: i64,
    pub order_unit: String,
    pub package_item_qty: i64,
    pub price_kop: Option<i64>,
    pub total_kop: Option<i64>,
    pub delivery: String,
}

#[derive(Clone)]
pub struct ClientGroup {
    pub raw: String,
    pub requested_qty: i64,
    pub lines: Vec<ClientLine>,
}

#[derive(Clone)]
pub struct ClientDocument {
    pub organization: Option<String>,
    pub number: String,
    pub version: u32,
    pub issued_utc: i64,
    pub valid_until_utc: i64,
    pub client_name: Option<String>,
    pub client_contact: Option<String>,
    pub groups: Vec<ClientGroup>,
    pub comment: Option<String>,
}

pub struct PdfReceipt {
    pub path: PathBuf,
    pub sha256: [u8; 32],
    pub size_bytes: u64,
    pub pages: usize,
    pub generation_us: u128,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SystemTimeToTzSpecificLocalTimeEx(
        zone: *const std::ffi::c_void,
        utc: *const WindowsSystemTime,
        local: *mut WindowsSystemTime,
    ) -> i32;
    fn FileTimeToSystemTime(file: *const FileTime, system: *mut WindowsSystemTime) -> i32;
}

struct Font<'a> {
    data: &'a [u8],
    units: u32,
    glyphs: u16,
    metrics: u16,
    hmtx: usize,
    cmap12: Option<usize>,
    cmap4: Option<usize>,
    bbox: [i16; 4],
    ascent: i16,
    descent: i16,
}

impl<'a> Font<'a> {
    fn parse(data: &'a [u8]) -> Result<Self, String> {
        let tables = u16_at(data, 4)? as usize;
        let mut head = None;
        let mut hhea = None;
        let mut maxp = None;
        let mut hmtx = None;
        let mut cmap = None;
        for index in 0..tables {
            let record = 12usize
                .checked_add(index.checked_mul(16).ok_or("FONT_TABLE")?)
                .ok_or("FONT_TABLE")?;
            let tag = data.get(record..record + 4).ok_or("FONT_TABLE")?;
            let offset = u32_at(data, record + 8)? as usize;
            match tag {
                b"head" => head = Some(offset),
                b"hhea" => hhea = Some(offset),
                b"maxp" => maxp = Some(offset),
                b"hmtx" => hmtx = Some(offset),
                b"cmap" => cmap = Some(offset),
                _ => {}
            }
        }
        let head = head.ok_or("FONT_HEAD")?;
        let hhea = hhea.ok_or("FONT_HHEA")?;
        let maxp = maxp.ok_or("FONT_MAXP")?;
        let units = u16_at(data, head + 18)? as u32;
        if units == 0 {
            return Err("FONT_UNITS".to_string());
        }
        let mut font = Self {
            data,
            units,
            glyphs: u16_at(data, maxp + 4)?,
            metrics: u16_at(data, hhea + 34)?,
            hmtx: hmtx.ok_or("FONT_HMTX")?,
            cmap12: None,
            cmap4: None,
            bbox: [
                i16_at(data, head + 36)?,
                i16_at(data, head + 38)?,
                i16_at(data, head + 40)?,
                i16_at(data, head + 42)?,
            ],
            ascent: i16_at(data, hhea + 4)?,
            descent: i16_at(data, hhea + 6)?,
        };
        if font.glyphs == 0 || font.metrics == 0 || font.metrics > font.glyphs {
            return Err("FONT_METRICS".to_string());
        }
        let cmap = cmap.ok_or("FONT_CMAP")?;
        let count = u16_at(data, cmap + 2)? as usize;
        for index in 0..count {
            let record = cmap + 4 + index * 8;
            let platform = u16_at(data, record)?;
            let encoding = u16_at(data, record + 2)?;
            let offset = cmap
                .checked_add(u32_at(data, record + 4)? as usize)
                .ok_or("FONT_CMAP")?;
            if (platform == 3 && encoding == 10) || platform == 0 {
                if u16_at(data, offset)? == 12 {
                    font.cmap12 = Some(offset);
                } else if u16_at(data, offset)? == 4 && font.cmap4.is_none() {
                    font.cmap4 = Some(offset);
                }
            } else if platform == 3 && encoding == 1 && u16_at(data, offset)? == 4 {
                font.cmap4 = Some(offset);
            }
        }
        if font.cmap12.is_none() && font.cmap4.is_none() {
            return Err("FONT_CMAP_UNICODE".to_string());
        }
        Ok(font)
    }

    fn glyph(&self, character: char) -> Option<u16> {
        let code = character as u32;
        if let Some(offset) = self.cmap12 {
            let groups = u32_at(self.data, offset + 12).ok()? as usize;
            for index in 0..groups {
                let group = offset.checked_add(16 + index * 12)?;
                let start = u32_at(self.data, group).ok()?;
                let end = u32_at(self.data, group + 4).ok()?;
                if code >= start && code <= end {
                    let glyph = u32_at(self.data, group + 8)
                        .ok()?
                        .checked_add(code - start)?;
                    if glyph < self.glyphs as u32 {
                        return Some(glyph as u16);
                    }
                }
            }
        }
        if code > 0xffff {
            return None;
        }
        let offset = self.cmap4?;
        let code = code as u16;
        let segments = u16_at(self.data, offset + 6).ok()? as usize / 2;
        let ends = offset + 14;
        let starts = ends + segments * 2 + 2;
        let deltas = starts + segments * 2;
        let ranges = deltas + segments * 2;
        for index in 0..segments {
            let end = u16_at(self.data, ends + index * 2).ok()?;
            let start = u16_at(self.data, starts + index * 2).ok()?;
            if code >= start && code <= end {
                let delta = u16_at(self.data, deltas + index * 2).ok()?;
                let range = u16_at(self.data, ranges + index * 2).ok()? as usize;
                let glyph = if range == 0 {
                    code.wrapping_add(delta)
                } else {
                    let address = ranges + index * 2 + range + (code - start) as usize * 2;
                    u16_at(self.data, address).ok()?.wrapping_add(delta)
                };
                return (glyph != 0 && glyph < self.glyphs).then_some(glyph);
            }
        }
        None
    }

    fn advance(&self, glyph: u16) -> Result<i64, String> {
        let index = glyph.min(self.metrics - 1) as usize;
        Ok(u16_at(self.data, self.hmtx + index * 4)? as i64)
    }

    fn width(&self, text: &str, size: i32) -> Result<i64, String> {
        let mut result = 0i64;
        for character in text.chars() {
            let glyph = self
                .glyph(character)
                .ok_or_else(|| format!("FONT_GLYPH_MISSING: U+{:04X}", character as u32))?;
            result = result
                .checked_add(self.advance(glyph)? * size as i64 * 1000 / self.units as i64)
                .ok_or("PDF_TEXT_WIDTH")?;
        }
        Ok(result)
    }
}

fn u16_at(data: &[u8], offset: usize) -> Result<u16, String> {
    let bytes = data.get(offset..offset + 2).ok_or("FONT_BOUNDS")?;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn i16_at(data: &[u8], offset: usize) -> Result<i16, String> {
    Ok(u16_at(data, offset)? as i16)
}

fn u32_at(data: &[u8], offset: usize) -> Result<u32, String> {
    let bytes = data.get(offset..offset + 4).ok_or("FONT_BOUNDS")?;
    Ok(u32::from_be_bytes(
        bytes.try_into().map_err(|_| "FONT_BOUNDS")?,
    ))
}

fn money(value: i64) -> Result<String, String> {
    if !(0..=MAX_KOP).contains(&value) {
        return Err("PRICE_RANGE: денежная величина вне допустимого диапазона".to_string());
    }
    Ok(format!("{}.{:02}", value / 100, value % 100))
}

pub(crate) fn local_time(milliseconds: i64) -> Result<String, String> {
    let seconds = milliseconds / 1000;
    let intervals = (i128::from(seconds) + 11_644_473_600)
        .checked_mul(10_000_000)
        .ok_or("PDF_TIME_RANGE")?;
    if intervals < 0 || intervals > u64::MAX as i128 {
        return Err("PDF_TIME_RANGE".to_string());
    }
    let value = intervals as u64;
    let utc_file = FileTime {
        low: value as u32,
        high: (value >> 32) as u32,
    };
    let mut utc = WindowsSystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    let mut local = WindowsSystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    if unsafe { FileTimeToSystemTime(&utc_file, &mut utc) } == 0
        || unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut local) } == 0
    {
        return Err(os_error("PDF_LOCAL_TIME"));
    }
    let mut local_file = FileTime { low: 0, high: 0 };
    if unsafe { SystemTimeToFileTime(&local, &mut local_file) } == 0 {
        return Err(os_error("PDF_TIME_ZONE"));
    }
    let local_value = ((local_file.high as u64) << 32) | local_file.low as u64;
    let offset = (local_value as i128 - value as i128) / 600_000_000;
    let sign = if offset < 0 { '-' } else { '+' };
    let absolute = offset.abs();
    Ok(format!(
        "{:02}.{:02}.{:04} {:02}:{:02} (UTC{sign}{:02}:{:02})",
        local.day,
        local.month,
        local.year,
        local.hour,
        local.minute,
        absolute / 60,
        absolute % 60
    ))
}

struct Layout<'a> {
    font: &'a Font<'a>,
    title: String,
    pages: Vec<String>,
    operations: String,
    y: i32,
    table: bool,
    used: BTreeMap<char, u16>,
}

impl<'a> Layout<'a> {
    fn new(font: &'a Font<'a>, title: String) -> Self {
        let mut result = Self {
            font,
            title,
            pages: Vec::new(),
            operations: String::new(),
            y: 0,
            table: false,
            used: BTreeMap::new(),
        };
        result.new_page();
        result
    }

    fn text(&mut self, x: i32, y: i32, size: i32, text: &str) -> Result<(), String> {
        let mut encoded = String::new();
        for character in text.chars() {
            let glyph = self
                .font
                .glyph(character)
                .ok_or_else(|| format!("FONT_GLYPH_MISSING: U+{:04X}", character as u32))?;
            self.used.insert(character, glyph);
            encoded.push_str(&format!("{glyph:04X}"));
        }
        self.operations.push_str(&format!(
            "BT /F1 {size} Tf 1 0 0 1 {x} {y} Tm <{encoded}> Tj ET\n"
        ));
        Ok(())
    }

    fn new_page(&mut self) {
        if !self.operations.is_empty() {
            self.pages.push(std::mem::take(&mut self.operations));
        }
        let title = self.title.clone();
        let _ = self.text(MARGIN, PAGE_HEIGHT - 42, 15, &title);
        self.y = PAGE_HEIGHT - 66;
        if self.table {
            let _ = self.table_header();
        }
    }

    fn paragraph(&mut self, text: &str, size: i32, width: i32, after: i32) -> Result<(), String> {
        let lines = wrap(self.font, text, size, width)?;
        for line in lines {
            if self.y - size - 3 < BOTTOM {
                self.new_page();
            }
            self.y -= size + 3;
            self.text(MARGIN, self.y, size, &line)?;
        }
        self.y -= after;
        Ok(())
    }

    fn table_header(&mut self) -> Result<(), String> {
        const HEADERS: [&str; 6] = [
            "Осн.",
            "Наименование / срок",
            "Бренд / номер",
            "Количество",
            "Цена RUB",
            "Сумма RUB",
        ];
        let cells = HEADERS
            .iter()
            .enumerate()
            .map(|(index, text)| wrap(self.font, text, 8, column_width(index)))
            .collect::<Result<Vec<_>, _>>()?;
        self.row(cells, false)
    }

    fn row(&mut self, cells: Vec<Vec<String>>, rule: bool) -> Result<(), String> {
        let lines = cells.iter().map(Vec::len).max().unwrap_or(0);
        let height = (lines as i32 * 11 + 5).max(18);
        if self.y - height < BOTTOM {
            self.new_page();
        }
        let mut x = MARGIN;
        for (index, cell) in cells.iter().enumerate() {
            for (line, text) in cell.iter().enumerate() {
                self.text(x + 2, self.y - 11 - line as i32 * 11, 8, text)?;
            }
            if rule {
                self.operations.push_str(&format!(
                    "0.4 w {} {} m {} {} l S\n",
                    x,
                    self.y + 2,
                    x,
                    self.y - height + 2
                ));
            }
            x += COLUMN_WIDTHS.get(index).copied().unwrap_or(0);
        }
        if rule {
            self.operations.push_str(&format!(
                "0.4 w {MARGIN} {} m {} {} l S\n",
                self.y - height + 2,
                MARGIN + COLUMN_WIDTHS.iter().sum::<i32>(),
                self.y - height + 2
            ));
        }
        self.y -= height;
        Ok(())
    }

    fn alternative(&mut self, raw: &str, line: &ClientLine) -> Result<(), String> {
        let unit = if line.order_unit == "PACKAGE" {
            "упак."
        } else {
            "шт."
        };
        let texts = [
            if line.primary {
                "Да".to_string()
            } else {
                "—".to_string()
            },
            format!(
                "{}\nСовпадение: {}\nИсточник: {}\nСрок: {}",
                line.name, line.match_type, line.provenance, line.delivery
            ),
            format!(
                "{}\n{}\nИсходный: {raw}",
                line.brand.as_deref().unwrap_or("Не указан"),
                line.number
            ),
            format!(
                "Запр. {}\nЗаказ {} {unit}\nФакт. {} шт.",
                line.requested_qty, line.order_qty, line.offered_qty
            ),
            line.price_kop
                .map(money)
                .transpose()?
                .unwrap_or_else(|| "Не указана".to_string()),
            line.total_kop
                .map(money)
                .transpose()?
                .unwrap_or_else(|| "Не указана".to_string()),
        ];
        let mut cells = Vec::new();
        for (index, text) in texts.iter().enumerate() {
            cells.push(wrap(self.font, text, 8, column_width(index))?);
        }
        let maximum = cells.iter().map(Vec::len).max().unwrap_or(0);
        let mut start = 0;
        while start < maximum {
            let end = (start + 48).min(maximum);
            let part = cells
                .iter()
                .map(|cell| cell.get(start..end.min(cell.len())).unwrap_or(&[]).to_vec())
                .collect();
            self.row(part, true)?;
            start = end;
        }
        Ok(())
    }

    fn finish(mut self) -> (Vec<String>, BTreeMap<char, u16>) {
        if !self.operations.is_empty() {
            self.pages.push(self.operations);
        }
        (self.pages, self.used)
    }
}

fn column_width(index: usize) -> i32 {
    COLUMN_WIDTHS
        .get(index)
        .copied()
        .unwrap_or(COLUMN_WIDTHS[0])
        * 1000
        - 4000
}

fn wrap(font: &Font, text: &str, size: i32, width: i32) -> Result<Vec<String>, String> {
    let mut result = Vec::new();
    for paragraph in text.split('\n') {
        let characters: Vec<char> = paragraph.chars().collect();
        if characters.is_empty() {
            result.push(String::new());
            continue;
        }
        let mut start = 0;
        while start < characters.len() {
            let mut end = start;
            while end < characters.len() {
                let candidate: String = characters[start..=end].iter().collect();
                if font.width(&candidate, size)? > width as i64 && end > start {
                    break;
                }
                end += 1;
            }
            if end < characters.len()
                && let Some(space) = characters[start..end]
                    .iter()
                    .rposition(|value| *value == ' ')
                && space > 0
            {
                end = start + space;
            }
            result.push(characters[start..end].iter().collect());
            start = end;
            while start < characters.len() && characters[start] == ' ' {
                start += 1;
            }
        }
    }
    Ok(result)
}

fn validate(document: &ClientDocument) -> Result<i64, String> {
    if document.groups.is_empty()
        || document.number.is_empty()
        || document.version == 0
        || document.valid_until_utc <= document.issued_utc
    {
        return Err("PROPOSAL_VALIDATION: некорректный заголовок или пустой документ".to_string());
    }
    let mut selected = 0usize;
    let mut total = 0i128;
    for group in &document.groups {
        if !(1..=9999).contains(&group.requested_qty) || group.raw.is_empty() {
            return Err("PROPOSAL_GROUP: неверный исходный номер или количество".to_string());
        }
        let primaries = group.lines.iter().filter(|line| line.primary).count();
        if primaries > 1 {
            return Err("PROPOSAL_PRIMARY: в группе более одного основного варианта".to_string());
        }
        selected += usize::from(primaries == 1);
        for line in &group.lines {
            if line.requested_qty != group.requested_qty
                || !(0..=9999).contains(&line.order_qty)
                || (line.primary && line.order_qty == 0)
                || line.package_item_qty <= 0
                || (line.order_unit == "ITEM" && line.package_item_qty != 1)
                || !matches!(line.order_unit.as_str(), "ITEM" | "PACKAGE")
            {
                return Err("PROPOSAL_QUANTITY".to_string());
            }
            let expected_items = i128::from(line.order_qty)
                .checked_mul(i128::from(line.package_item_qty))
                .ok_or("PROPOSAL_QUANTITY_OVERFLOW")?;
            if expected_items != i128::from(line.offered_qty) || line.offered_qty < 0 {
                return Err("PROPOSAL_PACKAGE_QUANTITY".to_string());
            }
            let expected_total = match (line.price_kop, line.total_kop) {
                (Some(price), Some(total)) => {
                    let expected = i128::from(price)
                        .checked_mul(i128::from(line.order_qty))
                        .ok_or("PROPOSAL_TOTAL_OVERFLOW")?;
                    if expected != i128::from(total) {
                        return Err("PROPOSAL_TOTAL_MISMATCH".to_string());
                    }
                    money(price)?;
                    money(total)?;
                    expected
                }
                (None, None) if !line.primary => 0,
                (Some(price), None) if !line.primary && line.order_qty == 0 => {
                    money(price)?;
                    0
                }
                _ => return Err("PROPOSAL_PRICE_MISSING".to_string()),
            };
            if line.primary {
                total = total
                    .checked_add(expected_total)
                    .ok_or("PROPOSAL_TOTAL_OVERFLOW")?;
            }
        }
    }
    if selected == 0 || total > i128::from(MAX_KOP) {
        return Err(
            "PROPOSAL_SELECTION: не выбран основной вариант либо превышен денежный предел"
                .to_string(),
        );
    }
    Ok(total as i64)
}

fn render(document: &ClientDocument) -> Result<(Vec<u8>, usize), String> {
    let total = validate(document)?;
    let font = Font::parse(FONT)?;
    let title = format!(
        "Предложение {} / версия {}",
        document.number, document.version
    );
    let mut layout = Layout::new(&font, title);
    let width = (PAGE_WIDTH - MARGIN * 2) * 1000;
    if let Some(organization) = &document.organization {
        layout.paragraph(&format!("Организация: {organization}"), 9, width, 2)?;
    }
    layout.paragraph(
        &format!("Выдано: {}", local_time(document.issued_utc)?),
        9,
        width,
        1,
    )?;
    layout.paragraph(
        &format!(
            "Действительно до: {}",
            local_time(document.valid_until_utc)?
        ),
        9,
        width,
        2,
    )?;
    if let Some(name) = &document.client_name {
        layout.paragraph(&format!("Клиент: {name}"), 9, width, 1)?;
    }
    if let Some(contact) = &document.client_contact {
        layout.paragraph(&format!("Контакт: {contact}"), 9, width, 2)?;
    }
    let selected = document
        .groups
        .iter()
        .filter(|group| group.lines.iter().any(|line| line.primary))
        .count();
    layout.paragraph(
        &format!("Выбрано {selected} из {}", document.groups.len()),
        10,
        width,
        2,
    )?;
    if selected < document.groups.len() {
        layout.paragraph(
            "Внимание: итог не является полной стоимостью всех запрошенных запчастей.",
            9,
            width,
            3,
        )?;
    }
    layout.table = true;
    layout.table_header()?;
    for (index, group) in document.groups.iter().enumerate() {
        layout.paragraph(
            &format!(
                "Группа {}: {}; запрошено {} шт.",
                index + 1,
                group.raw,
                group.requested_qty
            ),
            9,
            width,
            2,
        )?;
        for line in &group.lines {
            layout.alternative(&group.raw, line)?;
        }
    }
    layout.table = false;
    layout.paragraph(
        &format!("Итого по выбранным вариантам: {} RUB", money(total)?),
        11,
        width,
        3,
    )?;
    layout.paragraph(
        &format!("Выбрано {selected} из {}", document.groups.len()),
        9,
        width,
        3,
    )?;
    if let Some(comment) = &document.comment {
        layout.paragraph(&format!("Комментарий: {comment}"), 9, width, 2)?;
    }
    layout.paragraph(
        "Наличие и цену необходимо подтвердить перед заказом.",
        9,
        width,
        0,
    )?;
    let (pages, used) = layout.finish();
    if pages.is_empty() {
        return Err("PDF_EMPTY".to_string());
    }
    let mut objects = Vec::<(usize, Vec<u8>)>::new();
    objects.push((1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()));
    let kids = (0..pages.len())
        .map(|index| format!("{} 0 R ", 8 + index * 2))
        .collect::<String>();
    objects.push((
        2,
        format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len()).into_bytes(),
    ));
    objects.push((3, stream(&format!("/Length {}", FONT.len()), FONT)));
    objects.push((4, format!("<< /Type /FontDescriptor /FontName /AAAAAA+NotoSans /Flags 4 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 3 0 R >>", font.bbox[0], font.bbox[1], font.bbox[2], font.bbox[3], font.ascent, font.descent, font.ascent).into_bytes()));
    let widths = (0..font.glyphs)
        .map(|glyph| {
            font.advance(glyph)
                .map(|width| format!("{glyph} [{width}]"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .join(" ");
    objects.push((5, format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /AAAAAA+NotoSans /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 4 0 R /DW 1000 /W [{widths}] /CIDToGIDMap /Identity >>").into_bytes()));
    objects.push((6, b"<< /Type /Font /Subtype /Type0 /BaseFont /AAAAAA+NotoSans /Encoding /Identity-H /DescendantFonts [5 0 R] /ToUnicode 7 0 R >>".to_vec()));
    let mappings: Vec<String> = used
        .into_iter()
        .map(|(character, glyph)| {
            let utf16 = character
                .to_string()
                .encode_utf16()
                .map(|unit| format!("{unit:04X}"))
                .collect::<String>();
            format!("<{glyph:04X}> <{utf16}>")
        })
        .collect();
    let mapping_blocks = mappings
        .chunks(100)
        .map(|chunk| {
            format!(
                "{} beginbfchar\n{}\nendbfchar\n",
                chunk.len(),
                chunk.join("\n")
            )
        })
        .collect::<String>();
    let unicode = format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /PartsPrice-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n{mapping_blocks}endcmap\nCMapName /PartsPrice-UCS def\nCMapType 2 def\nend\nend\n"
    );
    objects.push((
        7,
        stream(&format!("/Length {}", unicode.len()), unicode.as_bytes()),
    ));
    for (index, operations) in pages.iter().enumerate() {
        let page_id = 8 + index * 2;
        let content_id = page_id + 1;
        let footer = format!("Страница {} из {}", index + 1, pages.len());
        let mut footer_layout = Layout::new(&font, String::new());
        footer_layout.text(MARGIN, 22, 8, &footer)?;
        let content = format!("{operations}{}", footer_layout.operations);
        objects.push((page_id, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH} {PAGE_HEIGHT}] /Resources << /Font << /F1 6 0 R >> >> /Contents {content_id} 0 R >>").into_bytes()));
        objects.push((
            content_id,
            stream(&format!("/Length {}", content.len()), content.as_bytes()),
        ));
    }
    objects.sort_by_key(|object| object.0);
    let mut output = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (id, body) in objects {
        offsets.push((id, output.len()));
        output.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        output.extend_from_slice(&body);
        output.extend_from_slice(b"\nendobj\n");
    }
    let xref = output.len();
    let count = offsets
        .last()
        .map(|entry| entry.0 + 1)
        .ok_or("PDF_OBJECTS")?;
    output.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    let mut by_id = offsets.into_iter().peekable();
    for id in 1..count {
        let offset = by_id
            .next()
            .filter(|entry| entry.0 == id)
            .map(|entry| entry.1)
            .ok_or("PDF_OBJECT_SEQUENCE")?;
        output.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    let id = sha256::hex(&sha256::digest(&output));
    output.extend_from_slice(format!("trailer\n<< /Size {count} /Root 1 0 R /ID [<{id}> <{id}>] >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    Ok((output, pages.len()))
}

fn stream(dictionary: &str, bytes: &[u8]) -> Vec<u8> {
    let mut result = format!("<< {dictionary} >>\nstream\n").into_bytes();
    result.extend_from_slice(bytes);
    result.extend_from_slice(b"\nendstream");
    result
}

pub fn publish(document: &ClientDocument, destination: &Path) -> Result<PdfReceipt, String> {
    let started = Instant::now();
    let (bytes, pages) = render(document)?;
    let generation_us = started.elapsed().as_micros();
    if destination.as_os_str().is_empty() || !destination.is_absolute() {
        return Err("PDF_PATH: требуется абсолютный путь".to_string());
    }
    let parent = destination.parent().ok_or("PDF_PATH")?;
    if !parent.is_dir() {
        return Err("PDF_DIRECTORY: каталог назначения недоступен".to_string());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "PDF_CLOCK".to_string())?
        .as_millis();
    let mut pending = None;
    for sequence in 0..100u32 {
        let path = parent.join(format!(
            ".partsprice-{stamp}-{}-{sequence}.tmp",
            std::process::id()
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                pending = Some((path, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("PDF_TEMP: {error}")),
        }
    }
    let (temporary, mut file) = pending.ok_or("PDF_TEMP_COLLISION")?;
    let result = (|| {
        file.write_all(&bytes)
            .map_err(|error| format!("PDF_WRITE: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("PDF_SYNC: {error}"))?;
        drop(file);
        let mut hash = Sha256::new();
        hash.update(&bytes);
        let hash = hash.finish();
        let from = wide(&temporary.to_string_lossy());
        let to = wide(&destination.to_string_lossy());
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 8) } == 0 {
            return Err(format!("PDF_PUBLISH: {}", std::io::Error::last_os_error()));
        }
        Ok(PdfReceipt {
            path: destination.to_path_buf(),
            sha256: hash,
            size_bytes: bytes.len() as u64,
            pages,
            generation_us,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn prototype(pages: usize) -> ClientDocument {
    let count = if pages >= 10 { 40 } else { 10 };
    let groups = (0..count).map(|index| {
        let raw = if index % 7 == 0 { "TOYOTA-17801-25020-ОЧЕНЬ-ДЛИННЫЙ-ИСХОДНЫЙ-НОМЕР".to_string() } else { format!("OE-{:05}-АБВ", index + 1) };
        let price = 12_345 + index as i64 * 17;
        let lines = (0..2).map(|alternative| ClientLine {
            name: if alternative == 0 { format!("Фильтр масляный с длинным наименованием / Oil filter — строка {:03}, перенос без обрезания", index + 1) } else { "Альтернативный вариант с другим брендом".to_string() },
            brand: Some(if alternative == 0 { "MANN-Filter" } else { "МАРШАЛЛ" }.to_string()),
            number: format!("BRAND-LONG-PART-NUMBER-{index:04}-{alternative}"),
            match_type: if alternative == 0 { "EXACT" } else { "DIRECT_ANALOG" }.to_string(),
            provenance: "Технический эталон R0-T05".to_string(),
            primary: alternative == 0 && index + 1 != count,
            requested_qty: 2,
            order_qty: 2,
            offered_qty: 2,
            order_unit: "ITEM".to_string(),
            package_item_qty: 1,
            price_kop: Some(price + alternative * 100),
            total_kop: Some((price + alternative * 100) * 2),
            delivery: if alternative == 0 { "На собственном складе; срок не указан".to_string() } else { "2 календарных дня".to_string() },
        }).collect();
        ClientGroup { raw, requested_qty: 2, lines }
    }).collect();
    ClientDocument {
        organization: Some(
            "ООО «Технический эталон», ИНН 0000000000, тестовый документ".to_string(),
        ),
        number: "R0-T05-PROTOTYPE".to_string(),
        version: 1,
        issued_utc: 1_781_400_000_000,
        valid_until_utc: 1_781_486_400_000,
        client_name: Some("Тестовый клиент".to_string()),
        client_contact: Some("+7 (000) 000-00-00".to_string()),
        groups,
        comment: Some(
            "Синтетический документ для проверки Unicode, переносов и границ страниц.".to_string(),
        ),
    }
}
