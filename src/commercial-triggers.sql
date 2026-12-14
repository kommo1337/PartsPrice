DROP INDEX IF EXISTS analog_source_lookup;
CREATE INDEX analog_source_lookup ON analog_links(normalization_version, source_normalized, source_number_type, target_normalized, target_number_type);

DROP TRIGGER IF EXISTS price_rules_no_overlap;
DROP TRIGGER IF EXISTS price_rules_no_overlap_update;
DROP TRIGGER IF EXISTS proposal_versions_guard_update;
DROP TRIGGER IF EXISTS proposal_versions_guard_delete;
DROP TRIGGER IF EXISTS proposal_groups_guard_insert;
DROP TRIGGER IF EXISTS proposal_groups_guard_delete;
DROP TRIGGER IF EXISTS proposal_groups_guard_update;
DROP TRIGGER IF EXISTS proposal_lines_guard_insert;
DROP TRIGGER IF EXISTS proposal_lines_guard_update;
DROP TRIGGER IF EXISTS proposal_lines_guard_delete;
DROP TRIGGER IF EXISTS export_records_guard_update;
DROP TRIGGER IF EXISTS export_records_guard_delete;
DROP TRIGGER IF EXISTS analog_links_validate_insert;
DROP TRIGGER IF EXISTS proposal_events_no_update;
DROP TRIGGER IF EXISTS proposal_events_no_delete;
DROP TRIGGER IF EXISTS history_deletions_no_update;

CREATE TRIGGER price_rules_no_overlap BEFORE INSERT ON price_rules
WHEN EXISTS (
    SELECT 1 FROM price_rules existing
    WHERE existing.level = NEW.level
      AND existing.source_id IS NEW.source_id
      AND existing.supplier IS NEW.supplier
      AND (existing.to_kop IS NULL OR existing.to_kop > NEW.from_kop)
      AND (NEW.to_kop IS NULL OR NEW.to_kop > existing.from_kop)
)
BEGIN SELECT RAISE(ABORT, 'overlapping price rule'); END;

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

CREATE TRIGGER proposal_versions_guard_update BEFORE UPDATE ON proposal_versions
WHEN OLD.issued_utc IS NOT NULL AND NOT (
    NEW.id IS OLD.id AND NEW.proposal_id IS OLD.proposal_id
    AND NEW.version_number IS OLD.version_number AND NEW.issued_utc IS OLD.issued_utc
    AND NEW.commercial_snapshot_json IS OLD.commercial_snapshot_json
    AND NEW.validity_hours IS OLD.validity_hours AND NEW.valid_until_utc IS OLD.valid_until_utc
    AND NEW.comment IS OLD.comment AND NEW.total_kop IS OLD.total_kop
    AND NEW.selected_groups IS OLD.selected_groups AND NEW.group_count IS OLD.group_count
    AND NEW.incomplete_warning IS OLD.incomplete_warning
    AND (
        (OLD.superseded_by IS NULL AND NEW.superseded_by IS NOT NULL
         AND NEW.contact_name IS OLD.contact_name AND NEW.contact_value IS OLD.contact_value)
        OR
        (NEW.contact_name IS NULL AND NEW.contact_value IS NULL
         AND NEW.superseded_by IS OLD.superseded_by)
    )
)
BEGIN SELECT RAISE(ABORT, 'issued proposal version is immutable'); END;

CREATE TRIGGER proposal_versions_guard_delete BEFORE DELETE ON proposal_versions
WHEN OLD.issued_utc IS NOT NULL
AND NOT EXISTS(SELECT 1 FROM history_deletions d WHERE d.proposal_id=OLD.proposal_id)
BEGIN SELECT RAISE(ABORT, 'issued proposal version is immutable'); END;

CREATE TRIGGER proposal_groups_guard_insert BEFORE INSERT ON proposal_groups
WHEN EXISTS(SELECT 1 FROM proposal_versions v WHERE v.id=NEW.version_id AND v.issued_utc IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'issued proposal groups are immutable'); END;

CREATE TRIGGER proposal_groups_guard_delete BEFORE DELETE ON proposal_groups
WHEN EXISTS(SELECT 1 FROM proposal_versions v WHERE v.id=OLD.version_id AND v.issued_utc IS NOT NULL)
AND NOT EXISTS(SELECT 1 FROM history_deletions d JOIN proposal_versions v ON v.id=OLD.version_id WHERE d.proposal_id=v.proposal_id)
BEGIN SELECT RAISE(ABORT, 'issued proposal groups are immutable'); END;

CREATE TRIGGER proposal_groups_guard_update BEFORE UPDATE ON proposal_groups
WHEN EXISTS(SELECT 1 FROM proposal_versions v WHERE v.id=OLD.version_id AND v.issued_utc IS NOT NULL)
AND NOT (
    OLD.stock_issue_state='PENDING' AND NEW.stock_issue_state='ISSUED_BY_OPERATOR'
    AND NEW.id IS OLD.id AND NEW.version_id IS OLD.version_id
    AND NEW.request_group_id IS OLD.request_group_id AND NEW.raw IS OLD.raw
    AND NEW.normalized IS OLD.normalized AND NEW.requested_qty IS OLD.requested_qty
    AND NEW.stock_flag IS OLD.stock_flag
)
BEGIN SELECT RAISE(ABORT, 'issued proposal groups are immutable'); END;

CREATE TRIGGER proposal_lines_guard_insert BEFORE INSERT ON proposal_lines
WHEN EXISTS(SELECT 1 FROM proposal_groups g JOIN proposal_versions v ON v.id=g.version_id WHERE g.id=NEW.group_id AND v.issued_utc IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'issued proposal lines are immutable'); END;

CREATE TRIGGER proposal_lines_guard_update BEFORE UPDATE ON proposal_lines
WHEN EXISTS(SELECT 1 FROM proposal_groups g JOIN proposal_versions v ON v.id=g.version_id WHERE g.id=OLD.group_id AND v.issued_utc IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'issued proposal lines are immutable'); END;

CREATE TRIGGER proposal_lines_guard_delete BEFORE DELETE ON proposal_lines
WHEN EXISTS(SELECT 1 FROM proposal_groups g JOIN proposal_versions v ON v.id=g.version_id WHERE g.id=OLD.group_id AND v.issued_utc IS NOT NULL)
AND NOT EXISTS(SELECT 1 FROM history_deletions d JOIN proposal_groups g ON g.id=OLD.group_id JOIN proposal_versions v ON v.id=g.version_id WHERE d.proposal_id=v.proposal_id)
BEGIN SELECT RAISE(ABORT, 'issued proposal lines are immutable'); END;

CREATE TRIGGER export_records_guard_update BEFORE UPDATE ON export_records
BEGIN SELECT RAISE(ABORT, 'export records are immutable'); END;
CREATE TRIGGER export_records_guard_delete BEFORE DELETE ON export_records
WHEN NOT EXISTS(SELECT 1 FROM history_deletions d JOIN proposal_versions v ON v.id=OLD.version_id WHERE d.proposal_id=v.proposal_id)
BEGIN SELECT RAISE(ABORT, 'export records are immutable'); END;

CREATE TRIGGER analog_links_validate_insert BEFORE INSERT ON analog_links
WHEN NEW.direction<>'FROM_TO' OR NEW.normalization_version<>'parts-number-v1'
  OR NEW.source_number_type NOT IN ('OEM','ARTICLE','ANALOG','SUPPLIER')
  OR NEW.target_number_type NOT IN ('OEM','ARTICLE','ANALOG','SUPPLIER')
  OR NEW.provenance NOT IN ('OPERATOR','LOCAL_STOCK','ONLINE_API','ONLINE_HTML')
BEGIN SELECT RAISE(ABORT, 'invalid analog link'); END;

CREATE TRIGGER proposal_events_no_update BEFORE UPDATE ON proposal_events
BEGIN SELECT RAISE(ABORT, 'proposal events are append only'); END;
CREATE TRIGGER proposal_events_no_delete BEFORE DELETE ON proposal_events
WHEN NOT EXISTS(SELECT 1 FROM history_deletions d WHERE d.proposal_id=OLD.proposal_id)
BEGIN SELECT RAISE(ABORT, 'proposal events are append only'); END;
CREATE TRIGGER history_deletions_no_update BEFORE UPDATE ON history_deletions
BEGIN SELECT RAISE(ABORT, 'history deletion authorization is immutable'); END;

