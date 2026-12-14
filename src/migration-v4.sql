DROP TRIGGER price_rules_no_overlap;
DROP TRIGGER price_rules_no_overlap_update;

ALTER TABLE price_rules RENAME TO price_rules_v3;
CREATE TABLE price_rules (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    level TEXT NOT NULL CHECK(level IN ('GLOBAL', 'SOURCE', 'SUPPLIER')),
    source_id BLOB REFERENCES sources(id),
    supplier TEXT,
    from_kop INTEGER NOT NULL CHECK(from_kop BETWEEN 0 AND 99999999999),
    to_kop INTEGER CHECK(to_kop IS NULL OR (to_kop > from_kop AND to_kop <= 100000000000)),
    margin_bp INTEGER NOT NULL CHECK(margin_bp BETWEEN 0 AND 1000000),
    minimum_kop INTEGER NOT NULL CHECK(minimum_kop BETWEEN 0 AND 99999999999),
    fixed_kop INTEGER NOT NULL CHECK(fixed_kop BETWEEN 0 AND 99999999999),
    round_step_kop INTEGER NOT NULL CHECK(round_step_kop BETWEEN 0 AND 99999999999),
    CHECK((level = 'GLOBAL' AND source_id IS NULL AND supplier IS NULL)
       OR (level = 'SOURCE' AND source_id IS NOT NULL AND supplier IS NULL)
       OR (level = 'SUPPLIER' AND source_id IS NULL AND supplier IS NOT NULL))
) STRICT;
INSERT INTO price_rules SELECT * FROM price_rules_v3;
DROP TABLE price_rules_v3;

ALTER TABLE analog_links ADD COLUMN normalization_version TEXT NOT NULL DEFAULT 'parts-number-v1' CHECK(normalization_version = 'parts-number-v1');

ALTER TABLE proposal_versions ADD COLUMN validity_hours INTEGER NOT NULL DEFAULT 24 CHECK(validity_hours BETWEEN 1 AND 720);
ALTER TABLE proposal_versions ADD COLUMN valid_until_utc INTEGER;
ALTER TABLE proposal_versions ADD COLUMN comment TEXT;
ALTER TABLE proposal_versions ADD COLUMN total_kop INTEGER NOT NULL DEFAULT 0 CHECK(total_kop BETWEEN 0 AND 99999999999);
ALTER TABLE proposal_versions ADD COLUMN selected_groups INTEGER NOT NULL DEFAULT 0 CHECK(selected_groups >= 0);
ALTER TABLE proposal_versions ADD COLUMN group_count INTEGER NOT NULL DEFAULT 0 CHECK(group_count >= selected_groups);
ALTER TABLE proposal_versions ADD COLUMN incomplete_warning TEXT;

ALTER TABLE proposal_groups ADD COLUMN stock_issue_state TEXT NOT NULL DEFAULT 'NONE' CHECK(stock_issue_state IN ('NONE', 'PENDING', 'ISSUED_BY_OPERATOR'));

DROP INDEX one_primary_proposal_line;
DROP INDEX proposal_history_supplier;
ALTER TABLE proposal_lines RENAME TO proposal_lines_v3;
CREATE TABLE proposal_lines (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    group_id BLOB NOT NULL REFERENCES proposal_groups(id),
    is_primary INTEGER NOT NULL CHECK(is_primary IN (0, 1)),
    is_alternative INTEGER NOT NULL CHECK(is_alternative IN (0, 1)),
    requested_qty INTEGER NOT NULL CHECK(requested_qty BETWEEN 1 AND 9999),
    offered_qty INTEGER NOT NULL CHECK(offered_qty >= 0),
    order_qty INTEGER NOT NULL CHECK(order_qty >= 0),
    actual_items INTEGER NOT NULL DEFAULT 0 CHECK(actual_items >= 0),
    order_unit TEXT NOT NULL,
    package_item_qty INTEGER NOT NULL CHECK(package_item_qty > 0),
    price_kop INTEGER CHECK(price_kop IS NULL OR (typeof(price_kop) = 'integer' AND price_kop BETWEEN 0 AND 99999999999)),
    total_kop INTEGER CHECK(total_kop IS NULL OR (typeof(total_kop) = 'integer' AND total_kop BETWEEN 0 AND 99999999999)),
    currency TEXT NOT NULL CHECK(currency = 'RUB'),
    price_basis TEXT NOT NULL,
    price_origin TEXT NOT NULL,
    delivery_unit TEXT NOT NULL,
    delivery_min INTEGER CHECK(delivery_min >= 0),
    delivery_max INTEGER CHECK(delivery_max >= 0 AND delivery_min <= delivery_max),
    delivery_raw TEXT,
    incomplete INTEGER NOT NULL CHECK(incomplete IN (0, 1)),
    search_id BLOB,
    request_group_id BLOB,
    source_id BLOB REFERENCES sources(id),
    source_type TEXT NOT NULL,
    supplier TEXT NOT NULL,
    warehouse TEXT,
    supplier_offer_id TEXT,
    external_url TEXT,
    warehouse_id TEXT,
    requested_raw TEXT NOT NULL,
    requested_normalized TEXT NOT NULL,
    requested_type TEXT NOT NULL,
    search_mode TEXT NOT NULL,
    brand TEXT,
    offered_raw TEXT NOT NULL,
    offered_normalized TEXT NOT NULL,
    offered_type TEXT,
    name TEXT NOT NULL,
    match_type TEXT NOT NULL,
    availability_status TEXT NOT NULL,
    exact_qty INTEGER CHECK(exact_qty >= 0),
    lower_bound_qty INTEGER CHECK(lower_bound_qty >= 0),
    availability_raw TEXT,
    minimum_order_qty INTEGER NOT NULL CHECK(minimum_order_qty >= 0),
    order_step_qty INTEGER NOT NULL CHECK(order_step_qty > 0),
    step_semantics TEXT NOT NULL,
    maximum_qty INTEGER CHECK(maximum_qty >= 0),
    observed_utc INTEGER NOT NULL,
    expires_utc INTEGER,
    observed_raw TEXT,
    provenance TEXT NOT NULL,
    analog_provenance TEXT,
    missing_fields_json TEXT NOT NULL,
    diagnostic TEXT,
    purchase_snapshot_json TEXT NOT NULL,
    rule_snapshot_json TEXT NOT NULL,
    source_attempt_id BLOB CHECK(source_attempt_id IS NULL OR length(source_attempt_id) = 16),
    duplicate_count INTEGER NOT NULL DEFAULT 1 CHECK(duplicate_count > 0),
    duplicate_conflict INTEGER NOT NULL DEFAULT 0 CHECK(duplicate_conflict IN (0, 1)),
    quantity_confirmed INTEGER NOT NULL DEFAULT 0 CHECK(quantity_confirmed IN (0, 1)),
    partial_confirmed INTEGER NOT NULL DEFAULT 0 CHECK(partial_confirmed IN (0, 1)),
    comment TEXT,
    CHECK(is_primary = 0 OR is_alternative = 0)
) STRICT;
INSERT INTO proposal_lines (
    id, group_id, is_primary, is_alternative, requested_qty, offered_qty, order_qty,
    order_unit, package_item_qty, price_kop, total_kop, currency, price_basis, price_origin,
    delivery_unit, delivery_min, delivery_max, delivery_raw, incomplete, search_id,
    request_group_id, source_id, source_type, supplier, warehouse, supplier_offer_id,
    external_url, warehouse_id, requested_raw, requested_normalized, requested_type,
    search_mode, brand, offered_raw, offered_normalized, name, match_type,
    availability_status, exact_qty, lower_bound_qty, availability_raw, minimum_order_qty,
    order_step_qty, step_semantics, maximum_qty, observed_utc, expires_utc, observed_raw,
    provenance, analog_provenance, missing_fields_json, diagnostic, purchase_snapshot_json,
    rule_snapshot_json
) SELECT * FROM proposal_lines_v3;
DROP TABLE proposal_lines_v3;
CREATE UNIQUE INDEX one_primary_proposal_line ON proposal_lines(group_id) WHERE is_primary = 1;
CREATE INDEX proposal_history_supplier ON proposal_lines(supplier, group_id);

UPDATE proposal_versions SET
    valid_until_utc = (SELECT p.valid_until_utc FROM proposals p WHERE p.id=proposal_versions.proposal_id AND p.active_version_id=proposal_versions.id),
    contact_name = COALESCE(contact_name, (SELECT p.client_name FROM proposals p WHERE p.id=proposal_versions.proposal_id AND p.active_version_id=proposal_versions.id)),
    contact_value = COALESCE(contact_value, (SELECT p.client_contact FROM proposals p WHERE p.id=proposal_versions.proposal_id AND p.active_version_id=proposal_versions.id)),
    comment = (SELECT p.comment FROM proposals p WHERE p.id=proposal_versions.proposal_id AND p.active_version_id=proposal_versions.id),
    group_count = (SELECT count(*) FROM proposal_groups g WHERE g.version_id=proposal_versions.id),
    selected_groups = (SELECT count(*) FROM proposal_groups g WHERE g.version_id=proposal_versions.id AND EXISTS(SELECT 1 FROM proposal_lines l WHERE l.group_id=g.id AND l.is_primary=1)),
    total_kop = (SELECT COALESCE(sum(l.total_kop), 0) FROM proposal_groups g JOIN proposal_lines l ON l.group_id=g.id AND l.is_primary=1 WHERE g.version_id=proposal_versions.id),
    incomplete_warning = CASE WHEN
        (SELECT count(*) FROM proposal_groups g WHERE g.version_id=proposal_versions.id AND EXISTS(SELECT 1 FROM proposal_lines l WHERE l.group_id=g.id AND l.is_primary=1))
        < (SELECT count(*) FROM proposal_groups g WHERE g.version_id=proposal_versions.id)
        THEN 'Итог не является полной стоимостью всех запрошенных запчастей' ELSE NULL END;
