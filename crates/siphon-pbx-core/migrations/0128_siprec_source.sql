-- A recording session another PBX sent (SIPREC) keeps the address of the recording client that sent it, so the
-- call log can say which PBX recorded it when the session's metadata names nobody with a number.
--
-- Null for every call a flow handled and for a session recorded before this was kept.
--
-- Expanding: a nullable column an older release neither reads nor writes. `compatible_from` stays at 127.
ALTER TABLE calls ADD COLUMN siprec_source inet;

COMMENT ON COLUMN calls.siprec_source IS
    'The recording client''s address for a SIPREC session; null for any other call and for a session recorded before it was kept.';
