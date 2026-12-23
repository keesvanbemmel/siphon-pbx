-- Agents on a break: still in the queue, offered no caller. A table of its own beside `queue_agents`, because a
-- member who does not log in, and so never has a row there, takes breaks as well. No row means not paused.
-- `reason` is what the agent or their program gave, only stored and shown; it goes with the pause.
CREATE TABLE queue_agent_pauses (
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    queue_id uuid NOT NULL REFERENCES queues (id) ON DELETE CASCADE,
    extension text NOT NULL,
    paused_at timestamptz NOT NULL DEFAULT now(),
    reason text CHECK (reason <> '' AND char_length(reason) <= 100),
    PRIMARY KEY (queue_id, extension),
    FOREIGN KEY (tenant_id, extension) REFERENCES extensions (tenant_id, number) ON DELETE CASCADE
);
CREATE INDEX queue_agent_pauses_tenant ON queue_agent_pauses (tenant_id, extension);
