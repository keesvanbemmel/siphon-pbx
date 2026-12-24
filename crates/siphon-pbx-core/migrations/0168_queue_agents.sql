-- Which agents are logged in to which queue. A queue's members, and which of them log in (`dynamic`), stay in the
-- queue's settings; this is only the part that changes through the day, kept apart so that saving a queue in the
-- console cannot undo a login made meanwhile. No row means logged out.
CREATE TABLE queue_agents (
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    queue_id uuid NOT NULL REFERENCES queues (id) ON DELETE CASCADE,
    extension text NOT NULL,
    logged_in_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (queue_id, extension),
    FOREIGN KEY (tenant_id, extension) REFERENCES extensions (tenant_id, number) ON DELETE CASCADE
);
CREATE INDEX queue_agents_tenant ON queue_agents (tenant_id, extension);

-- Both token kinds gain `queues:agents`: a program that logs agents in and out, such as an agent's desktop app.
--
-- **Contracting**, for the reason 0122 gives: the release before this reads a token's scopes into a closed enum
-- that refuses a value it does not know, so one token carrying `queues:agents` fails its whole token list on an
-- older instance. `compatible_from` is 168.
ALTER TABLE api_tokens DROP CONSTRAINT api_tokens_scopes_check;
ALTER TABLE api_tokens ADD CONSTRAINT api_tokens_scopes_check CHECK (
    cardinality(scopes) > 0
    AND scopes <@ ARRAY[
        'flows:read', 'flows:write', 'flows:publish', 'calls:originate', 'recordings:read', 'calls:web',
        'calls:translate', 'cdrs:read', 'prompts:read', 'prompts:write', 'transfers:read', 'transfers:write',
        'queues:read', 'calls:live', 'queues:agents'
    ]::text[]
);
ALTER TABLE operator_tokens DROP CONSTRAINT operator_tokens_scopes_check;
ALTER TABLE operator_tokens ADD CONSTRAINT operator_tokens_scopes_check CHECK (
    cardinality(scopes) > 0
    AND scopes <@ ARRAY[
        'organisations:read', 'organisations:write', 'voice-bot:write', 'organisations:bots',
        'trunks:read', 'trunks:write', 'trunks:secrets',
        'extensions:read', 'extensions:write', 'extensions:credentials',
        'numbers:read', 'numbers:write',
        'flows:write', 'calls:web', 'calls:originate', 'cdrs:read', 'prompts:read', 'prompts:write',
        'queues:read', 'queues:agents'
    ]::text[]
);
