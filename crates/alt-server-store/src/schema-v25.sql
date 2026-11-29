-- Accounts have an id of their own, apart from the names and addresses they go
-- by. The step that goes with this version makes an account of every row of
-- alt_web_accounts between the two halves of this file, and points the sessions
-- at it.
-- An account is known by an id that is never changed and never given to another.
-- What it is called on the protocol, in credentials, grants, request keys and
-- signed receipts, is its actor id: the id itself, but for an account that was
-- there before accounts had ids, which keeps the text its tokens were issued to.
-- No row holds a name or an address of a person: those are in the tables after
-- this one, which may be emptied for an account while the facts about it stay.
CREATE TABLE alt_accounts (
  id text PRIMARY KEY CHECK (id ~ '^acct_[0-9a-f]{32}$'),
  actor_id text NOT NULL UNIQUE,
  kind text NOT NULL CHECK (kind IN ('human','agent','service','managed')),
  -- an agent stands under a person or under an organization, and nothing else does
  parent text REFERENCES alt_accounts(id),
  -- The organization an agent stands under, or the one a managed account
  -- belongs to. It refers to nothing yet: the table of organizations comes with
  -- them, and this column and the one of alt_names are given their foreign keys then.
  organization text CHECK (organization ~ '^org_[0-9a-f]{32}$'),
  state text NOT NULL DEFAULT 'active' CHECK (state IN ('active','read_only','disabled')),
  administrator boolean NOT NULL DEFAULT false,
  -- raised by whatever ends every session of the account at once
  generation bigint NOT NULL DEFAULT 1 CHECK (generation > 0),
  -- the account this one was merged into, as the merge facts have it
  merged_into text REFERENCES alt_accounts(id),
  successor text REFERENCES alt_accounts(id),
  closed_at bigint,
  created_at bigint NOT NULL,
  CONSTRAINT alt_accounts_agent_parent CHECK (CASE kind
    WHEN 'agent' THEN (parent IS NULL) <> (organization IS NULL)
    WHEN 'managed' THEN parent IS NULL AND organization IS NOT NULL
    ELSE parent IS NULL AND organization IS NULL END),
  CONSTRAINT alt_accounts_agent_administrator CHECK (kind <> 'agent' OR NOT administrator),
  CONSTRAINT alt_accounts_not_itself CHECK (parent IS DISTINCT FROM id AND merged_into IS DISTINCT FROM id AND successor IS DISTINCT FROM id)
);
CREATE INDEX alt_accounts_parent ON alt_accounts(parent) WHERE parent IS NOT NULL;
CREATE TABLE alt_account_profiles (
  account text PRIMARY KEY REFERENCES alt_accounts(id),
  display_name text NOT NULL CHECK (display_name <> '' AND length(display_name) <= 256)
);
-- Login names and the names of organizations are taken from one space. A name
-- that was given up stays with whoever had it and leads there: it is never free
-- for another to take. This table is derived: a row is what the facts of its
-- name in alt_name_events come to now, written in the transaction that adds a
-- fact, and the whole of it can be emptied and made of the facts again.
-- claimed_at is when the name was first taken, retired_at when it was last
-- given up, and none while its holder goes by it.
CREATE TABLE alt_names (
  name text PRIMARY KEY CHECK (name ~ '^[a-z0-9]([a-z0-9-]{0,37}[a-z0-9])?$'),
  account text REFERENCES alt_accounts(id),
  organization text CHECK (organization ~ '^org_[0-9a-f]{32}$'),
  claimed_at bigint NOT NULL,
  retired_at bigint,
  CONSTRAINT alt_names_one_holder CHECK ((account IS NULL) <> (organization IS NULL))
);
CREATE UNIQUE INDEX alt_names_account_current ON alt_names(account) WHERE retired_at IS NULL AND account IS NOT NULL;
CREATE UNIQUE INDEX alt_names_organization_current ON alt_names(organization) WHERE retired_at IS NULL AND organization IS NOT NULL;
CREATE INDEX alt_names_account ON alt_names(account) WHERE account IS NOT NULL;
-- Every text a token or a grant was ever issued to, kept for good. A credential
-- is removed some time after it ends; the text it bore is still no login name
-- for another to take, and this table is what says so.
CREATE TABLE alt_issued_actors (
  actor_id text PRIMARY KEY,
  first_at bigint NOT NULL
);
-- Names nobody is given: every fixed segment of a path the server answers, at
-- whatever depth, so that a path of a name is never one of its own; the first
-- segments the registry keeps for itself; and what reads as the instance itself.
CREATE TABLE alt_reserved_names (
  name text PRIMARY KEY
);
INSERT INTO alt_reserved_names(name) VALUES
  ('abandon'),('about'),('abuse'),('account'),('accounts'),('activate'),('admin'),('administrator'),('after'),
  ('all'),('alt'),('altd'),('anonymous'),('api'),('application'),('approve'),('archive'),('assemble'),
  ('assets'),('attributes-commits'),('audit'),('auth'),('callback'),('candidate'),('capabilities'),
  ('change-links'),('change-password'),('changes'),('channels'),('chunks'),('client-credentials'),('cloud'),
  ('code'),('commit'),('commits'),('config'),('confirm'),('content'),('delegations'),('delete'),('delivery'),
  ('device'),('display-name'),('docs'),('download'),('edit'),('emails'),('epochs'),('events'),('everyone'),
  ('evidence'),('explore'),('exporter'),('exports'),('favicon'),('freeze'),('ghost'),('git'),
  ('git-receive-pack'),('git-upload-pack'),('golia'),('health'),('healthz'),('help'),('hostmaster'),
  ('identity'),('imports'),('inbox'),('info'),('inspect'),('instance'),('integration'),('internal'),('json'),
  ('livez'),('local-operator'),('login'),('login-name'),('logout'),('mail'),('mappings'),('me'),('metrics'),
  ('navigation'),('new'),('no-reply'),('none'),('noreply'),('null'),('oauth'),('objects'),('operator'),
  ('org'),('organization'),('organizations'),('orgs'),('owner'),('password'),('path'),('portable'),
  ('postmaster'),('prepare'),('primary'),('principal'),('private'),('public'),('publish'),('reauthorize'),
  ('records'),('refs'),('register'),('remove'),('reopen'),('repairs'),('repo'),('repos'),('repositories'),
  ('repository'),('requests'),('retire'),('review'),('revoke'),('revoke-others'),('root'),('route'),
  ('runtime'),('search'),('security'),('self'),('session'),('sessions'),('settings'),('share'),('sign-in'),
  ('sign-up'),('signin'),('signup'),('source'),('start'),('state'),('static'),('status'),('support'),
  ('system'),('task'),('task-bindings'),('tasks'),('team'),('teams'),('text'),('token'),('tokens'),('tree'),
  ('undefined'),('unverified-emails'),('uploads'),('user'),('users'),('v1'),('v2'),('verify'),('web'),
  ('webmaster'),('well-known'),('withdrawals'),('www');
-- The keys addresses are digested with, by their numbers, and what each key
-- gives for one fixed text: a key file that holds another key under a number is
-- told by it. No key is in the database. A digest is kept with the number of
-- its key, so that it is still found once a later key makes the digests.
CREATE TABLE alt_email_digest_keys (
  id integer PRIMARY KEY CHECK (id > 0),
  proof text NOT NULL CHECK (proof ~ '^[0-9a-f]{64}$'),
  registered_at bigint NOT NULL,
  -- When the operator said the key is gone for good. The key file is held to
  -- it no longer, and no digest is made with it again; what was digested with
  -- it and has no address beside it is found by nothing from then on.
  lost_at bigint
);
-- An address is held in lower case. Its digest is what the facts name it by.
-- It is ASCII alone, and its domain letters, digits, hyphens and dots, so that
-- one mailbox is written one way: the rule names the characters it takes and
-- asks nothing of the locale of the database.
-- One that nobody verified holds nothing: it stands on the account that added
-- it, keeps no other account from adding the same one, and is removed after a
-- time. Verified, an address is of one account of the instance.
CREATE TABLE alt_account_emails (
  account text NOT NULL REFERENCES alt_accounts(id),
  email text NOT NULL CHECK (length(email) <= 254 AND email COLLATE "C" ~ '^[!-?\[-~]+@[a-z0-9]([a-z0-9.-]*[a-z0-9])?$'),
  email_digest text NOT NULL CHECK (email_digest ~ '^[0-9a-f]{64}$'),
  digest_key integer NOT NULL REFERENCES alt_email_digest_keys(id),
  added_at bigint NOT NULL,
  verified_at bigint,
  is_primary boolean NOT NULL DEFAULT false,
  is_public boolean NOT NULL DEFAULT false,
  -- a switch: while it is on, a commit signed with this address counts as the account's
  attributes_commits boolean NOT NULL DEFAULT true,
  PRIMARY KEY(account, email),
  CONSTRAINT alt_account_emails_primary_verified CHECK (NOT is_primary OR verified_at IS NOT NULL),
  CONSTRAINT alt_account_emails_public_verified CHECK (NOT is_public OR verified_at IS NOT NULL)
);
CREATE UNIQUE INDEX alt_account_emails_verified ON alt_account_emails(email) WHERE verified_at IS NOT NULL;
CREATE INDEX alt_account_emails_unverified ON alt_account_emails(added_at) WHERE verified_at IS NULL;
CREATE UNIQUE INDEX alt_account_emails_primary ON alt_account_emails(account) WHERE is_primary;
CREATE UNIQUE INDEX alt_account_emails_public ON alt_account_emails(account) WHERE is_public;
-- An account with a verified address has exactly one primary address, and one
-- without has none; held when the transaction commits, so that the primary can
-- pass from one address to another within it. The addresses are counted with
-- the account locked: whoever else changes them at the same time waits here,
-- and then counts what the first one committed. That is so in a transaction
-- that reads what is committed as it goes, and any other is refused.
CREATE FUNCTION alt_account_emails_primary() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  subject text;
  verified bigint;
  main bigint;
BEGIN
  -- an address nobody verified is not counted, and a change of what an address shows changes no count
  IF TG_OP = 'INSERT' THEN
    IF NEW.verified_at IS NULL THEN RETURN NULL; END IF;
  ELSIF TG_OP = 'DELETE' THEN
    IF OLD.verified_at IS NULL THEN RETURN NULL; END IF;
  ELSIF OLD.account = NEW.account AND (OLD.verified_at IS NULL) = (NEW.verified_at IS NULL) AND OLD.is_primary = NEW.is_primary THEN
    RETURN NULL;
  END IF;
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION 'the addresses of an account are changed at read committed, not at %', current_setting('transaction_isolation') USING ERRCODE = '0A000', CONSTRAINT = 'alt_account_emails_read_committed';
  END IF;
  FOR subject IN SELECT DISTINCT moved FROM unnest(CASE TG_OP WHEN 'INSERT' THEN ARRAY[NEW.account] WHEN 'DELETE' THEN ARRAY[OLD.account] ELSE ARRAY[OLD.account, NEW.account] END) moved ORDER BY moved LOOP
    PERFORM 1 FROM alt_accounts WHERE id = subject FOR NO KEY UPDATE;
    SELECT count(*) FILTER (WHERE verified_at IS NOT NULL), count(*) FILTER (WHERE is_primary) INTO verified, main FROM alt_account_emails WHERE account = subject;
    IF (verified > 0) <> (main = 1) THEN
      RAISE EXCEPTION 'account % has % verified and % primary addresses', subject, verified, main USING ERRCODE = '23514', CONSTRAINT = 'alt_account_emails_one_primary';
    END IF;
  END LOOP;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER alt_account_emails_one_primary AFTER INSERT OR UPDATE OR DELETE ON alt_account_emails DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION alt_account_emails_primary();
-- without a row here an account does not sign in with a password
CREATE TABLE alt_account_passwords (
  account text PRIMARY KEY REFERENCES alt_accounts(id),
  hash text NOT NULL,
  set_at bigint NOT NULL
);
CREATE FUNCTION alt_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION '% is only added to', TG_TABLE_NAME USING ERRCODE = '23514', CONSTRAINT = 'alt_append_only';
END $$;
-- What happened to an account, only ever added to. Whoever did it and whatever
-- it touched are named by id, an address by its digest: no fact holds a login
-- name, which the table of names keeps with the time it was taken.
CREATE TABLE alt_account_events (
  sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  account text NOT NULL REFERENCES alt_accounts(id),
  event text NOT NULL CHECK (event ~ '^[a-z_]+(\.[a-z_]+)+$'),
  -- Who did it: an account, by its id; an actor that tokens were issued to and
  -- that has no account, by that text; the operator, who has the database and
  -- the keys of the instance; or the server itself, as it runs. Only the first
  -- two have a name to give.
  actor_kind text NOT NULL CHECK (actor_kind IN ('account','principal','operator','server')),
  actor text,
  details jsonb NOT NULL,
  occurred_at bigint NOT NULL,
  recorded_at bigint NOT NULL,
  CONSTRAINT alt_account_events_actor CHECK (CASE actor_kind WHEN 'account' THEN COALESCE(actor ~ '^acct_[0-9a-f]{32}$', false) WHEN 'principal' THEN COALESCE(actor !~ '^acct_', false) ELSE actor IS NULL END)
);
CREATE INDEX alt_account_events_account ON alt_account_events(account, sequence);
CREATE TRIGGER alt_account_events_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON alt_account_events FOR EACH STATEMENT EXECUTE FUNCTION alt_append_only();
-- From when until when a holder went by a name, only ever added to: who went
-- by a name at a time is read here, whatever the holder took and gave up since.
-- These facts are what is so of names, and refer to no row made of them: each
-- has the name as text and the id of its holder. A name is of the one holder
-- it ever had, taken and given up in turn, and the first fact of a name takes
-- it; whoever writes a fact of the same name at the same time waits for the
-- other, and is held to what that one committed.
CREATE TABLE alt_name_events (
  sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  name text NOT NULL CHECK (name ~ '^[a-z0-9]([a-z0-9-]{0,37}[a-z0-9])?$'),
  account text REFERENCES alt_accounts(id),
  organization text CHECK (organization ~ '^org_[0-9a-f]{32}$'),
  event text NOT NULL CHECK (event IN ('taken','given_up')),
  occurred_at bigint NOT NULL,
  recorded_at bigint NOT NULL,
  CONSTRAINT alt_name_events_one_holder CHECK ((account IS NULL) <> (organization IS NULL))
);
CREATE INDEX alt_name_events_name ON alt_name_events(name, sequence);
CREATE INDEX alt_name_events_account ON alt_name_events(account, sequence) WHERE account IS NOT NULL;
CREATE TRIGGER alt_name_events_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON alt_name_events FOR EACH STATEMENT EXECUTE FUNCTION alt_append_only();
CREATE FUNCTION alt_name_events_in_turn() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  last alt_name_events%ROWTYPE;
BEGIN
  -- the last fact of the name is read as it is committed once the lock is held: a
  -- transaction that sees only what was there when it began is refused
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION 'the facts of a name are written at read committed, not at %', current_setting('transaction_isolation') USING ERRCODE = '0A000', CONSTRAINT = 'alt_name_events_read_committed';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended('alt_name_events ' || NEW.name, 0));
  -- numbered once the lock is held, so that the facts of a name are in the order they were let in
  NEW.sequence := nextval(pg_get_serial_sequence('alt_name_events', 'sequence'));
  SELECT * INTO last FROM alt_name_events WHERE name = NEW.name ORDER BY sequence DESC LIMIT 1;
  IF FOUND AND (last.account IS DISTINCT FROM NEW.account OR last.organization IS DISTINCT FROM NEW.organization) THEN
    RAISE EXCEPTION 'the name % is of another holder', NEW.name USING ERRCODE = '23505', CONSTRAINT = 'alt_name_events_holder';
  END IF;
  IF NEW.event = COALESCE(last.event, 'given_up') THEN
    RAISE EXCEPTION 'the name % is % twice in a row', NEW.name, NEW.event USING ERRCODE = '23514', CONSTRAINT = 'alt_name_events_in_turn';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER alt_name_events_in_turn BEFORE INSERT ON alt_name_events FOR EACH ROW EXECUTE FUNCTION alt_name_events_in_turn();
-- From when until when an address counted as an account's, only ever added to,
-- and kept when the address itself is gone: a commit of that time is still the
-- account's. An address that ended with one account is taken by another only
-- once the first has released it.
CREATE TABLE alt_email_attribution_events (
  sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  email_digest text NOT NULL CHECK (email_digest ~ '^[0-9a-f]{64}$'),
  digest_key integer NOT NULL REFERENCES alt_email_digest_keys(id),
  account text NOT NULL REFERENCES alt_accounts(id),
  event text NOT NULL CHECK (event IN ('began','ended','released')),
  occurred_at bigint NOT NULL,
  recorded_at bigint NOT NULL
);
CREATE INDEX alt_email_attribution_events_email ON alt_email_attribution_events(email_digest, sequence);
CREATE TRIGGER alt_email_attribution_events_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON alt_email_attribution_events FOR EACH STATEMENT EXECUTE FUNCTION alt_append_only();
-- One account merged into another, such a merge undone, or part of an account
-- split off into a new one: each a fact of its own, with every item it moved and
-- what that item was before, which is what undoing it puts back.
CREATE TABLE alt_account_merge_events (
  sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  event text NOT NULL CHECK (event IN ('merged','unmerged','split')),
  -- the account the items were taken from, and the one they were given to
  source text NOT NULL REFERENCES alt_accounts(id),
  target text NOT NULL REFERENCES alt_accounts(id),
  -- the merge this one undoes
  reverses bigint UNIQUE REFERENCES alt_account_merge_events(sequence),
  -- as in the facts of an account
  actor_kind text NOT NULL CHECK (actor_kind IN ('account','principal','operator','server')),
  actor text,
  occurred_at bigint NOT NULL,
  recorded_at bigint NOT NULL,
  CONSTRAINT alt_account_merge_events_actor CHECK (CASE actor_kind WHEN 'account' THEN COALESCE(actor ~ '^acct_[0-9a-f]{32}$', false) WHEN 'principal' THEN COALESCE(actor !~ '^acct_', false) ELSE actor IS NULL END),
  CONSTRAINT alt_account_merge_events_two CHECK (source <> target),
  CONSTRAINT alt_account_merge_events_reverses CHECK ((event = 'unmerged') = (reverses IS NOT NULL))
);
CREATE INDEX alt_account_merge_events_source ON alt_account_merge_events(source, sequence);
CREATE INDEX alt_account_merge_events_target ON alt_account_merge_events(target, sequence);
CREATE TRIGGER alt_account_merge_events_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON alt_account_merge_events FOR EACH STATEMENT EXECUTE FUNCTION alt_append_only();
CREATE TABLE alt_account_merge_items (
  event bigint NOT NULL REFERENCES alt_account_merge_events(sequence),
  ordinal integer NOT NULL CHECK (ordinal >= 0),
  kind text NOT NULL CHECK (kind ~ '^[a-z_]+$'),
  -- the id of what was moved: the digest of an address or of a credential, a name, a repository
  item text NOT NULL,
  before jsonb NOT NULL,
  PRIMARY KEY(event, ordinal)
);
CREATE TRIGGER alt_account_merge_items_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON alt_account_merge_items FOR EACH STATEMENT EXECUTE FUNCTION alt_append_only();
ALTER TABLE alt_web_sessions ADD COLUMN account text REFERENCES alt_accounts(id);
-- what signed in, as it named itself; none where it did not, or where the session is from before this was kept
ALTER TABLE alt_web_sessions ADD COLUMN device text CHECK (device <> '' AND length(device) <= 256);
-- written when a request finds it a minute old, not by every request
ALTER TABLE alt_web_sessions ADD COLUMN last_used_at bigint;
-- when whoever has the session last proved to be the account: at the sign-in, or since
ALTER TABLE alt_web_sessions ADD COLUMN confirmed_at bigint;
-- after the data step
ALTER TABLE alt_web_sessions ALTER COLUMN account SET NOT NULL;
ALTER TABLE alt_web_sessions ALTER COLUMN last_used_at SET NOT NULL;
ALTER TABLE alt_web_sessions ALTER COLUMN confirmed_at SET NOT NULL;
ALTER TABLE alt_web_sessions DROP COLUMN actor_id;
CREATE INDEX alt_web_sessions_account ON alt_web_sessions(account, expires_at);
DROP TABLE alt_web_accounts;
