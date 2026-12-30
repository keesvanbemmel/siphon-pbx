-- A Teams user's number may be a main number and an extension of it, `+15550100;ext=201`: how Microsoft Teams
-- tells users apart who share one main number. Written as `teams::check_number` writes it, `ext` in lower case.
--
-- The unique key (`teams_lines_number_key`) is on the whole value, so extensions of one main number are
-- different Teams users. That a bare main number is not bound beside extensions of it is `teams::bind`'s to
-- refuse and `teams::by_number`'s to survive, not a constraint's.
--
-- **Expanding.** Every number the release before writes is still taken. That release rings a line with an
-- extension correctly, and refuses a call from its Teams user, whose extension it does not read.
ALTER TABLE teams_lines DROP CONSTRAINT teams_lines_number_is_e164;
ALTER TABLE teams_lines ADD CONSTRAINT teams_lines_number_is_e164
    CHECK (number ~ '^\+[1-9][0-9]{1,14}(;ext=[0-9]{1,15})?$');
