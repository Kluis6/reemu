-- amplia os tipos aceitos em alvanista_home_feed para incluir eventos cooperativos
-- publicos (event) e transmissoes ao vivo publicas (live) na secao Em destaque.
-- Referencia oficial SQLite (reconstrucao de tabela com CHECK atualizado):
-- https://www.sqlite.org/lang_altertable.html#making_other_kinds_of_table_schema_changes
CREATE TABLE alvanista_home_feed_new (
    id         TEXT NOT NULL,
    lang       TEXT NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('article', 'review', 'event', 'live')),
    title      TEXT NOT NULL,
    summary    TEXT NOT NULL DEFAULT '',
    image_url  TEXT,
    url        TEXT NOT NULL,
    starts_at  TEXT,
    ends_at    TEXT,
    sponsored  INTEGER NOT NULL DEFAULT 0,
    position   INTEGER NOT NULL,
    fetched_at INTEGER NOT NULL,
    PRIMARY KEY (lang, id)
);

INSERT INTO alvanista_home_feed_new (
    id, lang, kind, title, summary, image_url, url, starts_at, ends_at, sponsored, position, fetched_at
)
SELECT
    id, lang, kind, title, summary, image_url, url, starts_at, ends_at, sponsored, position, fetched_at
FROM alvanista_home_feed;

DROP TABLE alvanista_home_feed;

ALTER TABLE alvanista_home_feed_new RENAME TO alvanista_home_feed;

CREATE INDEX idx_alvanista_home_feed_lang_pos
    ON alvanista_home_feed(lang, position);

CREATE INDEX idx_alvanista_home_feed_id
    ON alvanista_home_feed(id);
