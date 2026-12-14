CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    stock_canonical_path TEXT
) STRICT;

CREATE TABLE protected_secrets (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    secret_type TEXT NOT NULL,
    profile_id TEXT NOT NULL UNIQUE,
    ciphertext BLOB NOT NULL CHECK(length(ciphertext) > 0)
) STRICT;

CREATE TABLE sources (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    source_type TEXT NOT NULL,
    supplier TEXT NOT NULL,
    state TEXT NOT NULL,
    passport_version TEXT,
    credentials_profile TEXT,
    last_success_utc INTEGER
) STRICT;

CREATE TABLE source_capabilities (
    source_id BLOB NOT NULL REFERENCES sources(id),
    capability TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0, 1)),
    evidence_source TEXT,
    verified_utc INTEGER,
    protocol TEXT,
    reason TEXT,
    PRIMARY KEY(source_id, capability),
    CHECK((enabled = 0 AND reason IS NOT NULL) OR (enabled = 1 AND evidence_source IS NOT NULL AND verified_utc IS NOT NULL AND protocol IS NOT NULL))
) STRICT;

CREATE TABLE stock_snapshots (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    canonical_path TEXT NOT NULL,
    file_identity TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    last_write_utc INTEGER NOT NULL,
    read_utc INTEGER NOT NULL,
    generation INTEGER NOT NULL,
    counters_json TEXT NOT NULL,
    warnings_json TEXT NOT NULL,
    sha256 BLOB NOT NULL CHECK(length(sha256) = 32),
    staging INTEGER NOT NULL CHECK(staging IN (0, 1)),
    active INTEGER NOT NULL CHECK(active IN (0, 1)),
    CHECK(staging = 0 OR active = 0)
) STRICT;

CREATE UNIQUE INDEX one_active_stock_snapshot ON stock_snapshots(active) WHERE active = 1;

CREATE TABLE stock_items (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    snapshot_id BLOB NOT NULL REFERENCES stock_snapshots(id),
    external_id TEXT NOT NULL,
    name TEXT NOT NULL,
    location TEXT,
    available_qty INTEGER NOT NULL CHECK(available_qty >= 0),
    source_item_id INTEGER,
    brand TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    UNIQUE(snapshot_id, external_id),
    UNIQUE(snapshot_id, source_item_id)
) STRICT;

CREATE TABLE stock_numbers (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    snapshot_id BLOB REFERENCES stock_snapshots(id),
    stock_item_id BLOB REFERENCES stock_items(id),
    raw TEXT NOT NULL,
    normalized TEXT NOT NULL,
    normalization_version TEXT NOT NULL,
    number_type TEXT NOT NULL,
    source_number_id INTEGER,
    CHECK((snapshot_id IS NOT NULL) + (stock_item_id IS NOT NULL) = 1)
) STRICT;

CREATE INDEX stock_number_lookup ON stock_numbers(normalization_version, normalized, number_type);
CREATE INDEX stock_number_item ON stock_numbers(snapshot_id, stock_item_id);

CREATE TABLE analog_links (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    source_raw TEXT NOT NULL,
    source_normalized TEXT NOT NULL,
    source_number_type TEXT NOT NULL,
    source_brand TEXT,
    target_raw TEXT NOT NULL,
    target_normalized TEXT NOT NULL,
    target_number_type TEXT NOT NULL,
    target_brand TEXT,
    direction TEXT NOT NULL,
    relation_type TEXT NOT NULL,
    source_id BLOB REFERENCES sources(id),
    relation_id TEXT,
    observed_utc INTEGER NOT NULL,
    reversible INTEGER NOT NULL CHECK(reversible IN (0, 1)),
    provenance TEXT NOT NULL,
    basis TEXT NOT NULL,
    normalization_version TEXT NOT NULL DEFAULT 'parts-number-v1' CHECK(normalization_version = 'parts-number-v1'),
    CHECK(direction = 'FROM_TO'),
    CHECK(source_number_type IN ('OEM', 'ARTICLE', 'ANALOG', 'SUPPLIER')),
    CHECK(target_number_type IN ('OEM', 'ARTICLE', 'ANALOG', 'SUPPLIER')),
    CHECK(provenance IN ('OPERATOR', 'LOCAL_STOCK', 'ONLINE_API', 'ONLINE_HTML'))
) STRICT;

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

CREATE TABLE searches (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    search_id BLOB NOT NULL UNIQUE CHECK(length(search_id) = 16),
    started_utc INTEGER NOT NULL,
    ended_utc INTEGER,
    mode TEXT NOT NULL,
    overall_limit INTEGER NOT NULL,
    deadline_ms INTEGER NOT NULL CHECK(deadline_ms BETWEEN 5000 AND 60000),
    status TEXT NOT NULL
) STRICT;

CREATE TABLE search_requests (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    search_id BLOB NOT NULL REFERENCES searches(search_id),
    request_group_id BLOB NOT NULL CHECK(length(request_group_id) = 16),
    raw TEXT NOT NULL,
    normalized TEXT NOT NULL,
    normalization_version TEXT NOT NULL,
    selected_type TEXT NOT NULL,
    requested_qty INTEGER NOT NULL CHECK(requested_qty BETWEEN 1 AND 9999),
    state TEXT NOT NULL,
    error_code TEXT
) STRICT;

CREATE INDEX search_request_number ON search_requests(normalization_version, normalized, search_id);

CREATE TABLE proposals (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    proposal_number TEXT NOT NULL UNIQUE,
    active_version_id BLOB REFERENCES proposal_versions(id),
    state TEXT NOT NULL,
    created_utc INTEGER NOT NULL,
    updated_utc INTEGER NOT NULL,
    client_name TEXT,
    client_contact TEXT,
    valid_until_utc INTEGER,
    comment TEXT
) STRICT;

CREATE TABLE proposal_versions (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    proposal_id BLOB NOT NULL REFERENCES proposals(id),
    version_number INTEGER NOT NULL CHECK(version_number > 0),
    issued_utc INTEGER,
    superseded_by BLOB REFERENCES proposal_versions(id),
    commercial_snapshot_json TEXT NOT NULL,
    contact_name TEXT,
    contact_value TEXT,
    validity_hours INTEGER NOT NULL DEFAULT 24 CHECK(validity_hours BETWEEN 1 AND 720),
    valid_until_utc INTEGER,
    comment TEXT,
    total_kop INTEGER NOT NULL DEFAULT 0 CHECK(total_kop BETWEEN 0 AND 99999999999),
    selected_groups INTEGER NOT NULL DEFAULT 0 CHECK(selected_groups >= 0),
    group_count INTEGER NOT NULL DEFAULT 0 CHECK(group_count >= selected_groups),
    incomplete_warning TEXT,
    UNIQUE(proposal_id, version_number)
) STRICT;

CREATE TABLE proposal_groups (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    version_id BLOB NOT NULL REFERENCES proposal_versions(id),
    request_group_id BLOB NOT NULL CHECK(length(request_group_id) = 16),
    raw TEXT NOT NULL,
    normalized TEXT NOT NULL,
    requested_qty INTEGER NOT NULL CHECK(requested_qty BETWEEN 1 AND 9999),
    stock_flag INTEGER NOT NULL CHECK(stock_flag IN (0, 1)),
    stock_issue_state TEXT NOT NULL DEFAULT 'NONE' CHECK(stock_issue_state IN ('NONE', 'PENDING', 'ISSUED_BY_OPERATOR'))
) STRICT;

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

CREATE UNIQUE INDEX one_primary_proposal_line ON proposal_lines(group_id) WHERE is_primary = 1;

CREATE TABLE supplier_orders (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    order_id BLOB NOT NULL UNIQUE CHECK(length(order_id) = 16),
    supplier TEXT NOT NULL,
    source_id BLOB NOT NULL REFERENCES sources(id),
    source_version_id BLOB NOT NULL REFERENCES proposal_versions(id),
    original_snapshot_json TEXT NOT NULL,
    original_conditions_json TEXT NOT NULL,
    current_conditions_json TEXT,
    remote_state TEXT NOT NULL,
    local_state TEXT NOT NULL,
    local_cancel_utc INTEGER,
    local_cancel_comment TEXT,
    external_order_id TEXT
) STRICT;

CREATE TABLE supplier_order_lines (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    order_id BLOB NOT NULL REFERENCES supplier_orders(order_id),
    proposal_line_id BLOB NOT NULL REFERENCES proposal_lines(id),
    brand TEXT,
    number TEXT NOT NULL,
    supplier_offer_id TEXT,
    requested_qty INTEGER NOT NULL CHECK(requested_qty BETWEEN 1 AND 9999),
    ordered_qty INTEGER NOT NULL CHECK(ordered_qty >= 0),
    confirmed_qty INTEGER CHECK(confirmed_qty >= 0),
    rejected_qty INTEGER CHECK(rejected_qty >= 0),
    reason TEXT,
    actual_price_kop INTEGER CHECK(typeof(actual_price_kop) = 'integer'),
    actual_delivery_unit TEXT,
    actual_delivery_min INTEGER,
    actual_delivery_max INTEGER,
    external_line_id TEXT
) STRICT;

CREATE TABLE order_attempts (
    attempt_id BLOB PRIMARY KEY CHECK(length(attempt_id) = 16),
    order_id BLOB NOT NULL REFERENCES supplier_orders(order_id),
    method TEXT NOT NULL,
    payload_sha256 BLOB NOT NULL CHECK(length(payload_sha256) = 32),
    created_utc INTEGER NOT NULL,
    state TEXT NOT NULL,
    source_profile TEXT NOT NULL,
    external_id TEXT
) STRICT;

CREATE UNIQUE INDEX one_active_order_attempt ON order_attempts(order_id)
WHERE state IN ('CREATED', 'SUBMITTING');

CREATE TABLE order_events (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    order_id BLOB NOT NULL REFERENCES supplier_orders(order_id),
    attempt_id BLOB REFERENCES order_attempts(attempt_id),
    event_type TEXT NOT NULL,
    payload TEXT NOT NULL,
    source TEXT NOT NULL,
    created_utc INTEGER NOT NULL
) STRICT;

CREATE TRIGGER order_events_no_update BEFORE UPDATE ON order_events
BEGIN SELECT RAISE(ABORT, 'order events are append only'); END;
CREATE TRIGGER order_events_no_delete BEFORE DELETE ON order_events
BEGIN SELECT RAISE(ABORT, 'order events are append only'); END;

CREATE TABLE drafts (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    version INTEGER NOT NULL,
    raw_lines_json TEXT NOT NULL,
    quantities_json TEXT NOT NULL,
    manual_offers_json TEXT NOT NULL,
    main_selections_json TEXT NOT NULL,
    manual_prices_json TEXT NOT NULL,
    contact_name TEXT,
    contact_value TEXT,
    comment TEXT,
    autosave_utc INTEGER NOT NULL
) STRICT;

CREATE TABLE recent_requests (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    raw_request TEXT NOT NULL,
    created_utc INTEGER NOT NULL
) STRICT;

CREATE TABLE export_records (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    version_id BLOB NOT NULL REFERENCES proposal_versions(id),
    path TEXT NOT NULL,
    sha256 BLOB NOT NULL CHECK(length(sha256) = 32),
    created_utc INTEGER NOT NULL
) STRICT;

CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_utc INTEGER NOT NULL
) STRICT;

CREATE INDEX proposal_history_date ON proposals(created_utc, id);
CREATE INDEX proposal_history_client ON proposals(client_name, created_utc);
CREATE INDEX proposal_history_state ON proposals(state, created_utc);
CREATE INDEX proposal_history_number ON proposal_groups(normalized, version_id);
CREATE INDEX supplier_order_history ON supplier_orders(source_id);
CREATE INDEX proposal_history_supplier ON proposal_lines(supplier, group_id);
CREATE INDEX active_order_attempts ON order_attempts(order_id, state);
CREATE INDEX order_event_history ON order_events(order_id, created_utc);

CREATE TRIGGER source_capabilities_reason_insert BEFORE INSERT ON source_capabilities
WHEN NEW.enabled = 0 AND NEW.reason IS NULL
BEGIN SELECT RAISE(ABORT, 'disabled capability requires a reason'); END;
CREATE TRIGGER source_capabilities_reason_update BEFORE UPDATE ON source_capabilities
WHEN NEW.enabled = 0 AND NEW.reason IS NULL
BEGIN SELECT RAISE(ABORT, 'disabled capability requires a reason'); END;
