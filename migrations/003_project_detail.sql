-- 003_project_detail: long-form content + screenshot gallery for project detail pages.
-- Idempotent (IF NOT EXISTS) so it can run safely against the existing production DB.
-- Existing rows get content = '' and an empty screenshot gallery.

ALTER TABLE projects ADD COLUMN IF NOT EXISTS content      TEXT   NOT NULL DEFAULT '';
ALTER TABLE projects ADD COLUMN IF NOT EXISTS screenshots  TEXT[] NOT NULL DEFAULT '{}';
