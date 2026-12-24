-- What the user says can have pictures beside the text.
UPDATE events SET data = json_set(
    data, '$.entry.User', json_object('text', data ->> '$.entry.User')
) WHERE json_type(data, '$.entry.User') = 'text';
UPDATE settings SET data = json_set(data, '$.drafts', json((
    SELECT json_group_object(key, json_object('text', value)) FROM json_each(data, '$.drafts')
))) WHERE id = 'window' AND json_type(data, '$.drafts') = 'object';
