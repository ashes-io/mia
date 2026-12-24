-- Bots have portraits in place of faces. Each gets one of the people, in the order in which they
-- joined, so that no two are the same while there are enough.
WITH people (nth, name) AS (VALUES
    (0, 'headphones'), (1, 'star'), (2, 'pencil'), (3, 'elder'), (4, 'raincoat'), (5, 'beanie'),
    (6, 'straw-hat'), (7, 'suit'), (8, 'goggles'), (9, 'curls'), (10, 'headscarf'), (11, 'chef'),
    (12, 'hairband'), (13, 'red-beard'), (14, 'witch'), (15, 'astronaut'), (16, 'captain'),
    (17, 'twin-tails'), (18, 'detective'), (19, 'turban'), (20, 'flower'), (21, 'pearls'),
    (22, 'mohawk'), (23, 'doctor')
),
joined (id, nth) AS (SELECT id, row_number() OVER (ORDER BY rowid) - 1 FROM bots)
UPDATE bots SET data = json_set(
    json_remove(data, '$.face'),
    '$.portrait', json_object('Drawn', json_object('Person', people.name))
) FROM joined, people WHERE bots.id = joined.id AND people.nth = joined.nth % 24;
