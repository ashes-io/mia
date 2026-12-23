-- An automation can wait for events too, and a precheck knows its project. The project of an old
-- one is unknown, so that automation is paused instead of running unchecked.
UPDATE automations SET data = json_set(
    json_remove(data, '$.schedule', '$.grace', '$.precheck'),
    '$.wake', json_object('At', json_object(
        'schedule', data -> '$.schedule',
        'grace', data ->> '$.grace'
    )),
    '$.paused', json(iif(data ->> '$.paused' OR data ->> '$.precheck' IS NOT NULL, 'true', 'false'))
);
UPDATE runs SET data = json_set(
    json_remove(data, '$.result.Failed'),
    '$.result.Failed', json_object('Precheck', data ->> '$.result.Failed.reason')
) WHERE data -> '$.result.Failed' IS NOT NULL;
