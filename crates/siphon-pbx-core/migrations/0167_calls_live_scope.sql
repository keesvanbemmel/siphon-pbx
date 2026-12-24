-- An organisation's API token gains `calls:live`: a program that shows the calls that are up right now
-- (`GET /calls/live`). It reads; ending a call stays the console's, and switching translation keeps its own scope.
-- Operator tokens are unchanged: no operator token reads an organisation's calls.
--
-- **Contracting**, for the reason 0122 gives: the release before this reads a token's scopes into a closed enum
-- that refuses a value it does not know, so one token carrying `calls:live` fails its whole token list on an
-- older instance. `compatible_from` is 167.
ALTER TABLE api_tokens DROP CONSTRAINT api_tokens_scopes_check;
ALTER TABLE api_tokens ADD CONSTRAINT api_tokens_scopes_check CHECK (
    cardinality(scopes) > 0
    AND scopes <@ ARRAY[
        'flows:read', 'flows:write', 'flows:publish', 'calls:originate', 'recordings:read', 'calls:web',
        'calls:translate', 'cdrs:read', 'prompts:read', 'prompts:write', 'transfers:read', 'transfers:write',
        'queues:read', 'calls:live'
    ]::text[]
);
