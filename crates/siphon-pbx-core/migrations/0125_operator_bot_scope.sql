-- The scope that lets an operator token read, set and remove an organisation's own voice bots.
--
-- **Contracting**, for the reason 0122 gives: the release before this reads a token's scopes into a closed enum
-- that refuses a value it does not know, so one token carrying `organisations:bots` fails the operator's whole
-- token list on an older instance. `compatible_from` is 125.
ALTER TABLE operator_tokens DROP CONSTRAINT operator_tokens_scopes_check;
ALTER TABLE operator_tokens ADD CONSTRAINT operator_tokens_scopes_check CHECK (
    cardinality(scopes) > 0
    AND scopes <@ ARRAY[
        'organisations:read', 'organisations:write', 'voice-bot:write', 'organisations:bots',
        'trunks:read', 'trunks:write', 'trunks:secrets',
        'extensions:read', 'extensions:write', 'extensions:credentials',
        'numbers:read', 'numbers:write',
        'flows:write', 'calls:web'
    ]::text[]
);
