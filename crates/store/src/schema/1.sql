-- Every entry is JSON, so it can gain fields without a change here. A column of its own is only
-- for what the database itself has to find, order or connect.

CREATE TABLE projects (id TEXT NOT NULL PRIMARY KEY, data TEXT NOT NULL) STRICT;
CREATE TABLE bots (id TEXT NOT NULL PRIMARY KEY, data TEXT NOT NULL) STRICT;
CREATE TABLE sessions (id TEXT NOT NULL PRIMARY KEY, data TEXT NOT NULL) STRICT;
CREATE TABLE items (id TEXT NOT NULL PRIMARY KEY, data TEXT NOT NULL) STRICT;
CREATE UNIQUE INDEX item_numbers ON items (data ->> 'number');
CREATE TABLE chains (id TEXT NOT NULL PRIMARY KEY, data TEXT NOT NULL) STRICT;
CREATE TABLE messages (id INTEGER PRIMARY KEY, data TEXT NOT NULL) STRICT;
CREATE TABLE automations (id TEXT NOT NULL PRIMARY KEY, data TEXT NOT NULL) STRICT;
CREATE TABLE settings (id TEXT NOT NULL PRIMARY KEY, data TEXT NOT NULL) STRICT;

CREATE TABLE runs (
    id INTEGER PRIMARY KEY,
    automation TEXT NOT NULL REFERENCES automations ON DELETE CASCADE,
    at TEXT NOT NULL,
    data TEXT NOT NULL,
    UNIQUE (automation, at)
) STRICT;

CREATE TABLE events (
    id INTEGER PRIMARY KEY,
    session TEXT NOT NULL REFERENCES sessions ON DELETE CASCADE,
    data TEXT NOT NULL
) STRICT;
CREATE INDEX events_by_session ON events (session);
