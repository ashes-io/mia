-- A bot can have a space in each project. What there was before is in the one without a project.
UPDATE sessions SET data = json_set(
    data, '$.role.Home', json_object('bot', data ->> '$.role.Home', 'project', NULL)
) WHERE data -> '$.role.Home' IS NOT NULL;
UPDATE sessions SET data = json_set(
    json_remove(data, '$.role.Worker.bot'),
    '$.role.Worker.space', json_object('bot', data ->> '$.role.Worker.bot', 'project', NULL)
) WHERE data -> '$.role.Worker' IS NOT NULL;
UPDATE sessions SET data = json_set(
    json_remove(data, '$.role.Run.bot'),
    '$.role.Run.space', json_object('bot', data ->> '$.role.Run.bot', 'project', NULL)
) WHERE data -> '$.role.Run' IS NOT NULL;

UPDATE items SET data = json_set(
    data, '$.owner', json_object('bot', data ->> '$.owner', 'project', NULL)
);
UPDATE automations SET data = json_set(
    json_remove(data, '$.bot'), '$.space', json_object('bot', data ->> '$.bot', 'project', NULL)
);

UPDATE messages SET data = json_set(
    data, '$.from.Bot', json_object('bot', data ->> '$.from.Bot', 'project', NULL)
) WHERE data -> '$.from.Bot' IS NOT NULL;
UPDATE messages SET data = json_set(
    data, '$.to.Bot', json_object('bot', data ->> '$.to.Bot', 'project', NULL)
) WHERE data -> '$.to.Bot' IS NOT NULL;
UPDATE events SET data = json_set(
    data, '$.entry.Act.Read.Bot',
    json_object('bot', data ->> '$.entry.Act.Read.Bot', 'project', NULL)
) WHERE data -> '$.entry.Act.Read.Bot' IS NOT NULL;

-- What a chain remembers is in lists: the words of the user, and what was sent last.
UPDATE chains SET data = json_set(
    data,
    '$.words', json((
        SELECT json_group_array(json(iif(
            value -> '$.to.Bot' IS NULL,
            value,
            json_set(value, '$.to.Bot', json_object('bot', value ->> '$.to.Bot', 'project', NULL))
        )) ORDER BY key)
        FROM json_each(data, '$.words')
    )),
    '$.recent', json((
        SELECT json_group_array(json(iif(
            sent -> '$.to.Bot' IS NULL,
            sent,
            json_set(sent, '$.to.Bot', json_object('bot', sent ->> '$.to.Bot', 'project', NULL))
        )) ORDER BY key)
        FROM (
            SELECT key, iif(
                value -> '$.from.Bot' IS NULL,
                value,
                json_set(
                    value,
                    '$.from.Bot', json_object('bot', value ->> '$.from.Bot', 'project', NULL)
                )
            ) AS sent
            FROM json_each(data, '$.recent')
        )
    ))
);
