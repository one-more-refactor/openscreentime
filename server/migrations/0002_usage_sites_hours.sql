-- Where the time went, in more detail: the sites a kid's browser history
-- shows ({site: seconds}) and the seconds in each hour of the day (24
-- numbers, or [] from an agent that doesn't send them). `apps` now also
-- holds apps outside the catalog, by the name their launcher has.
ALTER TABLE usage ADD COLUMN sites TEXT NOT NULL DEFAULT '{}';
ALTER TABLE usage ADD COLUMN hours TEXT NOT NULL DEFAULT '[]';
