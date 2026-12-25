-- What stands on the board of a mission goes when the mission goes.
CREATE TABLE posts (
    id INTEGER PRIMARY KEY,
    data TEXT NOT NULL,
    mission TEXT NOT NULL AS (data ->> 'mission') STORED REFERENCES missions ON DELETE CASCADE
) STRICT;
CREATE INDEX posts_by_mission ON posts (mission);
