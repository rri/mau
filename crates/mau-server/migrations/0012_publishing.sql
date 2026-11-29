-- Sharing became Publishing: published items may also show the owner's
-- notes, like ratings, if they choose; the API's scopes are renamed.
ALTER TABLE shares RENAME TO publications;
DROP INDEX shares_user;
-- One of each kind (and tag) per person. The old check-then-insert could
-- let two quick requests both through; keep the first of any such pair.
DELETE FROM publications WHERE rowid NOT IN (
    SELECT MIN(rowid) FROM publications GROUP BY user_id, kind, COALESCE(tag, '')
);
CREATE UNIQUE INDEX publications_user ON publications(user_id, kind, COALESCE(tag, ''));
ALTER TABLE publications ADD COLUMN include_notes INTEGER NOT NULL DEFAULT 0;

-- Stored permissions use the new scope names (unknown names are dropped
-- when read, so without this apps would lose what they were allowed).
UPDATE oauth_grants SET scopes = replace(replace(scopes, 'shares:read', 'publishing:read'), 'shares:write', 'publishing:write');
UPDATE api_tokens SET scopes = replace(replace(scopes, 'shares:read', 'publishing:read'), 'shares:write', 'publishing:write');
