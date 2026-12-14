CREATE TRIGGER price_rules_no_overlap_update BEFORE UPDATE OF level, source_id, supplier, from_kop, to_kop ON price_rules
WHEN EXISTS (
    SELECT 1 FROM price_rules existing
    WHERE existing.id <> OLD.id
      AND existing.level = NEW.level
      AND existing.source_id IS NEW.source_id
      AND existing.supplier IS NEW.supplier
      AND (existing.to_kop IS NULL OR existing.to_kop > NEW.from_kop)
      AND (NEW.to_kop IS NULL OR NEW.to_kop > existing.from_kop)
)
BEGIN SELECT RAISE(ABORT, 'overlapping price rule'); END;

CREATE TRIGGER source_capabilities_reason_insert BEFORE INSERT ON source_capabilities
WHEN NEW.enabled = 0 AND NEW.reason IS NULL
BEGIN SELECT RAISE(ABORT, 'disabled capability requires a reason'); END;
CREATE TRIGGER source_capabilities_reason_update BEFORE UPDATE ON source_capabilities
WHEN NEW.enabled = 0 AND NEW.reason IS NULL
BEGIN SELECT RAISE(ABORT, 'disabled capability requires a reason'); END;

CREATE TRIGGER search_requests_qty_insert BEFORE INSERT ON search_requests
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
CREATE TRIGGER search_requests_qty_update BEFORE UPDATE OF requested_qty ON search_requests
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
CREATE TRIGGER proposal_groups_qty_insert BEFORE INSERT ON proposal_groups
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
CREATE TRIGGER proposal_groups_qty_update BEFORE UPDATE OF requested_qty ON proposal_groups
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
CREATE TRIGGER proposal_lines_requested_qty_insert BEFORE INSERT ON proposal_lines
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
CREATE TRIGGER proposal_lines_requested_qty_update BEFORE UPDATE OF requested_qty ON proposal_lines
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
CREATE TRIGGER supplier_order_lines_requested_qty_insert BEFORE INSERT ON supplier_order_lines
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
CREATE TRIGGER supplier_order_lines_requested_qty_update BEFORE UPDATE OF requested_qty ON supplier_order_lines
WHEN NEW.requested_qty NOT BETWEEN 1 AND 9999
BEGIN SELECT RAISE(ABORT, 'requested quantity outside 1..9999'); END;
