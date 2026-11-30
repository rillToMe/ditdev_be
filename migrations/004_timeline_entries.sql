CREATE TABLE timeline_entries (
    id SERIAL PRIMARY KEY,
    category VARCHAR(16) NOT NULL CHECK (category IN ('education', 'work')),
    title VARCHAR(200) NOT NULL CHECK (LENGTH(TRIM(title)) > 0),
    institution VARCHAR(200) NOT NULL CHECK (LENGTH(TRIM(institution)) > 0),
    period VARCHAR(120) NOT NULL CHECK (LENGTH(TRIM(period)) > 0),
    location VARCHAR(200) NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    employment_type VARCHAR(80) NOT NULL DEFAULT '',
    tags TEXT[] NOT NULL DEFAULT '{}',
    status VARCHAR(16) NOT NULL CHECK (status IN ('ongoing', 'completed')),
    color VARCHAR(7) NOT NULL CHECK (color ~ '^#[0-9a-fA-F]{6}$'),
    icon VARCHAR(16) NOT NULL CHECK (icon IN ('flag', 'crown', 'star', 'scroll')),
    sort_order INTEGER NOT NULL DEFAULT 0 CHECK (sort_order >= 0),
    created_at TIMESTAMP NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP NOT NULL DEFAULT NOW()
);

CREATE INDEX timeline_entries_category_order_idx
    ON timeline_entries (category, sort_order, id DESC);

INSERT INTO timeline_entries
    (category, title, institution, period, location, description, employment_type, tags, status, color, icon, sort_order)
VALUES
    ('education', 'Vocational School', 'SMK NEGERI 4 PAYAKUMBUH', '2024 — PRESENT',
     'Payakumbuh, Sumatera Barat',
     'Software engineering, game development and web technologies. Active in the school tech community.',
     '', ARRAY['Game Development', 'Software Engineering', 'Web Dev'], 'ongoing', '#4f8cff', 'flag', 0),
    ('education', 'First Descent', 'MTs Negeri 3 Kab. Lima Puluh Kota', '2021 — 2024',
     'Guguak VIII Koto, Sumatera Barat',
     'Started self-learning programming. Built the first HTML project during this stretch.',
     '', ARRAY['Self Learning', 'HTML', 'CSS', 'Web Dev'], 'completed', '#00d4ff', 'star', 1),
    ('work', 'SEO / Digital Marketing', 'PT Punca Media Digitala', '30 Nov 2026 — 16 Apr 2027 (planned)',
     '', 'School internship (PKL) program.', 'Internship / PKL', ARRAY[]::TEXT[],
     'ongoing', '#4f8cff', 'flag', 0);
