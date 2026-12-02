-- An outbound proxy for a trunk: a SIP URI every request of the trunk is sent to, while the trunk's host stays
-- the registrar and address-of-record domain (and the Request-URI), for a carrier whose domain has no DNS record
-- and whose requests must reach its SBC. NULL is none, which is every trunk that exists, so nothing changes.
-- The text is stored as the API normalised it (`sip:` or `sips:`, lower-case host, optional port and transport).
--
-- Expanding: one nullable column no older release reads. `compatible_from` stays at 127. IF NOT EXISTS, as 0119
-- and 0120 do, because a test that reads trunks before migrating that far adds the column itself.
ALTER TABLE trunks
    ADD COLUMN IF NOT EXISTS proxy text CHECK (proxy IS NULL OR (proxy <> '' AND length(proxy) <= 255));
