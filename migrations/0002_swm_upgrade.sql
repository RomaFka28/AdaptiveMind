-- AdaptiveMind SWM upgrade (0002)
ALTER TABLE skills ADD COLUMN exception_handlers_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE skills ADD COLUMN postconditions_json TEXT NOT NULL DEFAULT '[]';
CREATE INDEX IF NOT EXISTS idx_memories_updated ON memories(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_world_transitions_project_action ON world_transitions(project_id, action);
