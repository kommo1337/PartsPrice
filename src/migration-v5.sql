ALTER TABLE drafts ADD COLUMN proposal_id BLOB;
ALTER TABLE drafts ADD COLUMN version_id BLOB;
ALTER TABLE drafts ADD COLUMN proposal_number TEXT NOT NULL DEFAULT '';
ALTER TABLE drafts ADD COLUMN version_number INTEGER NOT NULL DEFAULT 1 CHECK(version_number > 0);
ALTER TABLE drafts ADD COLUMN validity_hours INTEGER NOT NULL DEFAULT 24 CHECK(validity_hours BETWEEN 1 AND 720);
ALTER TABLE drafts ADD COLUMN payload BLOB NOT NULL DEFAULT X'';

CREATE TABLE proposal_events (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    proposal_id BLOB NOT NULL REFERENCES proposals(id),
    event_type TEXT NOT NULL CHECK(event_type = 'CONTACT_ANONYMIZED'),
    created_utc INTEGER NOT NULL
) STRICT;
CREATE INDEX proposal_event_history ON proposal_events(proposal_id, created_utc);

CREATE TABLE history_deletions (
    proposal_id BLOB PRIMARY KEY CHECK(length(proposal_id) = 16),
    created_utc INTEGER NOT NULL
) STRICT;

CREATE TABLE maintenance_state (
    key TEXT PRIMARY KEY,
    value INTEGER NOT NULL CHECK(value >= -1)
) STRICT;
INSERT INTO maintenance_state(key, value) VALUES('revision', 0), ('last_backup_revision', -1);

CREATE INDEX proposal_history_date_id ON proposals(created_utc DESC, id DESC);
CREATE INDEX proposal_history_state_id ON proposals(state, created_utc DESC, id DESC);
CREATE INDEX proposal_history_client_id ON proposals(client_name, created_utc DESC, id DESC);
CREATE INDEX proposal_history_active_version ON proposals(active_version_id);
