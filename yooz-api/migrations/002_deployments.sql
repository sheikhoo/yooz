ALTER TABLE deployments ADD COLUMN size_bytes INTEGER;
ALTER TABLE deployments ADD COLUMN previous_deployment_id TEXT;
CREATE INDEX IF NOT EXISTS idx_deployments_status ON deployments(status);
