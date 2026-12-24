# alt-server

Native task publication and Git smart HTTP use the same PostgreSQL publication
authority and immutable POSIX byte store. This is the new data-plane candidate;
it does not replace the legacy `altd-server` binary or imply that the hosted
platform, browser workbench, installation and recovery products are complete.

The `alt-server` binary includes explicit initialization, health, repository,
credential, grant, reviewer, collector-policy and bounded GC commands. Run
`alt-server --help` for their arguments. Every operator result is JSON. Secret
generation writes a private, fsynced file without printing its contents. Tokens
are registered only after their secret is saved; exact registration retries are
idempotent and never revive revoked tokens or change their claims.

Copy [example-config.json](example-config.json) into a private instance directory.
Choose stable installation/workspace IDs and bounds appropriate to that instance.
Relative paths resolve against the configuration file. A self-hosted instance
also names the file of its email key, `"email_key_file": "email.key"`, beside
`receipt_key_file`: the addresses of its accounts are digested with it (see the
account commands below). Supply the explicitly
named database environment variable with a dedicated PostgreSQL database and
role. The current operator accepts a Unix socket or literal loopback database
address, and listens on loopback behind an HTTPS edge.

The PostgreSQL server must be built with lz4 compression (`--with-lz4`), as the
official PostgreSQL images and distribution packages are: the publication
documents are stored compressed with it. `initialize`, `migrate`, `health` and
the service itself check this when they open the database and stop with a
message that says so, before anything is written. To check a server yourself:

```sql
SELECT 'lz4' = ANY(enumvals) FROM pg_settings WHERE name = 'default_toast_compression';
```

```sh
alt-server secret receipt-key --output receipt.key
alt-server secret email-key --output email.key
alt-server secret token --output admin.token
alt-server --config server.json initialize
alt-server --config server.json bootstrap owner \
  --secret admin.token --expires-unix-ms "$EXPIRY_UNIX_MS"
alt-server --config server.json --credential admin.token \
  repository-create repository --quota-bytes 4294967296
alt-server --config server.json health
alt-server --config server.json serve
```

`EXPIRY_UNIX_MS` is an explicit future Unix time in milliseconds. An administrator
still needs repository read/publish grants. For example, a grants file can contain:

```json
{"read":true,"publish_records":true,"grants":[{"refs":{"Namespace":"refs/"},"create":true,"update":true,"delete":false,"force":false,"paths":null}]}
```

Apply it with `alt-server --config server.json --credential admin.token grants
repository owner --file grants.json`. Reviewer grants and trusted collector keys
are separate capabilities. A historical Review never grants current server
approval. Local bootstrap/credential issuance is unavailable in Cloud mode.

Initialization refuses existing data unless `--resume` is explicit. Resume checks
the same persisted instance and receipt key. Where the database has an instance
and the root of the volume has no `instance.json`, both are refused and nothing
is written. The volume may not be mounted, `bytes_directory` may name another
directory, or the file alone may be gone from a volume that is there: look for
these in this order. Cloud initialization says the same of `provision.json` in
its directory. Only where the volume is lost restore a backup, which takes an
empty database and a volume directory that does not exist yet: what was
published after the backup is not in it. Where the directory cannot be read the
refusal says why. `instance.json` is a file of the user of the server that the
group and others have no permission for (`0600`); with any other mode the volume
is refused. Runtime opening never initializes,
migrates or falls back to another identity mode. A volume marker binds the byte
directory to its installation and key. Missing configuration, a different volume
or a changed mode fails closed. `build-info` distinguishes development builds from
packages that supply `ALT_BUILD_ID` at compilation.

Git endpoints are `/git/<repository>` and require protocol v2 for fetch. SHA-1,
atomic receive, incremental fetch, notes, tags, binary bytes and symlinks are
supported. Shallow/filter/SHA-256 combinations are rejected. Git push does not
acquire native durable replay semantics; an `Alt-Request-Location` response names
the server's recorded request when available.

The [native task workflow](../../docs/task-remote.md) describes explicit selection,
resumption, receipt verification and cross-workspace continuation. Database and
process tests run through `scripts/with-test-postgres.sh`; ignored database tests
belong to the closing corpus gate, not to an optional manual test category.

## Browser workbench

Build `workbench/` with its frozen Bun lockfile, then point the instance at the
resulting `dist` directory. Add a `browser` member to the instance configuration:

```json
{
  "public_origin": "https://alt.example.org",
  "assets_directory": "workbench/dist",
  "session_ttl_ms": 43200000
}
```

The origin must be canonical, without a trailing slash. HTTPS is required except
for literal loopback or localhost development. The edge must preserve this
browser origin. Forwarded client-address headers are read only behind the proxies
that `http.trusted_proxies` names (addresses or networks; none by default): the
address of a caller is then the last one in `X-Forwarded-For` that is not such a
proxy, and the direct peer otherwise. Sign-in attempts are counted for that
address, for the network around it and for each login at each address; when the
whole instance is busy with attempts, an address is held to a few a minute and
nobody is refused for the attempts of others alone. Asset files are frozen
at startup, bounded and restricted to regular files. Restart after installing a
new workbench build.

One address has no more than `http.connections_each` of the connections in use
at once, a quarter of `connections` by default. A peer that is neither on this
host nor a proxy named in `http.trusted_proxies` is counted by its connections,
and one beyond that is closed unheard. The clients of a named proxy are counted by their requests under
way, each for the address the proxy gives in `X-Forwarded-For`, and one beyond
that is answered `429` with `retry: same_request` and `Retry-After`; a request
the proxy names nobody for is the proxy's own and has no such limit. A clone, a
fetch or a push of Git has one request under way at a time, so the default lets
a quarter of `connections` such operations of one address go on at once and
leaves the rest to other addresses. An address many people or build jobs share
needs the key raised to what they do at once.

A request keeps no worker while its body is received. One caller may have
`http.receiving_each` bodies under way at once (an eighth of `connections` by
default; `429` beyond), and the instance holds `http.receiving_megabytes` of
bodies no worker has taken yet (four of the largest body by default; `503`
beyond), of which the bodies of one caller have a quarter between them (`429`
beyond; a caller's only body may be larger). A request whose body is whole waits for a worker for as long as a request
may run, and is answered `503` with `retry: same_request` when none comes free:
nothing of it was applied. Requests whose time to upload ran out are ended by the
running server, which gives back what they had reserved.

A peer may be as slow as its line. `http.body_timeout_ms` is the window the body
of a request and a response have to move in, not a time either has in all: they
go on for as long as they move, 1 KiB a second on average over each window, and a
peer that stalls is let go of within two windows. For a request body the windows
follow one another from when it began to come, and one that stalls is answered
`408`. For a response they are counted in the time the peer keeps the server
waiting to write, so the time the server takes to have the next piece is not the
peer's; a connection whose response is not taken is closed.
`http.connection_timeout_ms` is the time a connection has when nothing moves on
it and no request of it waits for its answer, counted again from every piece of
a request body that comes, from everything that is sent and from each answer.

The packs of pushes are verified in `http.indexing_megabytes` of memory between
them: 4096 by default, or what one pack that holds an object of
`limits.object_bytes` takes where that is more, which is also the least the key
may be set to. A pack has some of it for as long as it is verified: 268 bytes
for each entry, of as many entries as it says it has and its bytes can hold, and
88 more for each delta; what its entries inflate to while it is scanned, taken
as it is kept, up to 256 MiB, and not kept where others leave no memory for it;
the objects further deltas wait for, up to 96 MiB, beyond which they are kept in
files of their own up to 1536 MiB and beyond those made again; and 4 MiB for
each thread that resolves its deltas. A large object, of more than those 4 MiB,
has memory for the time it is there: four times the largest object of its pack
(as the base, the instructions of the delta, and the result twice), taken by the
thread that comes to it. What the largest object of a pack takes is only what
its sender says until the object is made, so nothing is taken for it
beforehand: room for the largest that any pack being verified may make is kept
free once for all of them, and the threads that come to a large object have it
in turn, or at once where the packs leave more free. A pack of ten million
small objects takes 2.5 GiB for its entries alone, and is refused (`index
memory`) where the key is set lower than what it needs. Packs that find no
memory wait in the order they came, and so do those that find no room for a
base among the files while they have none there; a pack that has room is let
in before one that waits for more, eight times at the most for each that waits.

One process serves an instance at a time. `serve` takes a lock of the database
(a session advisory lock, held by a connection of its own) and a lock on
`temporary` in `bytes_directory`; a second `serve` that reaches the same
database, on the same host or on another, waits two seconds for the first to
be gone and then ends with `another server serves this database`, and one that
reaches the same directory ends with `another server serves these bytes`. The
server looks at its session every five seconds. Where the database ended it (a
restart of the database, a failover), the server begins another and takes the
lock again; where another process has the lock by then, the server stops and
its exit says so. Between the end of a session and that look two processes may
serve for some seconds: a second `serve` is not to be started against a
database whose server may still run. A pooler between the server and the
database that hands one session to several clients (transaction pooling) does
not keep such a lock; the server needs sessions of its own.

What the serving process writes for a time is under `temporary` in
`bytes_directory`, on the disk of the stored bytes and not among the temporary
files of the host, which a container often keeps in memory: request bodies while
they are received, responses to fetches while they are sent, and the files of
the bases above under `temporary/bases`. The directory is the server's alone
(mode 0700) and is emptied whenever the server starts. The responses to fetches
that are written to files (those of more than 8 MiB that are not a whole
repository as it is stored) take no more than `http.sending_megabytes` between
them until they are sent: half of what is free on that disk when the server
starts where the key is absent. The responses to one address have a quarter of
that; a single response of an address may pass the quarter as far as half of
the room, one such response for each address and as many on the server as half
of `http.workers`, and one that is alone on the server is written whatever its
size. A response that would pass the quarter while those are taken waits for
its turn until its request's time is over, the addresses that wait taking turns.
While another waits, such a response is taken at
`http.large_sending_kib` KiB a second at the least (1024 where the key is
absent), counted over 30 seconds, and is let go of where it is taken slower. A
fetch whose response has no room is answered `503` with `Retry-After`. The files of bases of
all the packs verified at once take no more than `http.indexing_megabytes`
between them; a base that has no room there, or cannot be written, is made
again instead, which counts against what its pack may inflate to. A pack that
is verified when the caller is gone or its answer has been given up
(`http.work_timeout_ms`) is verified no further. A push that finds the memory taken waits
for half as long as a request may run (`http.work_timeout_ms`) and is then refused
with nothing applied: Git shows `the packs of other pushes are being verified;
push again`, and a client that reads no report is answered `503` with
`retry: same_request` and `Retry-After`. A push whose client has gone leaves the
line at once. What a pack inflates to counts its entries and the objects
its deltas make, an object again each time it has to be made again, and may be
128 times `limits.total_bytes`. The commits of one pack may name two parents for
each of its entries and 65,536 beside (`commit parents` beyond that).

A push that is refused publishes nothing, and Git shows what it was refused for
beside each of its refs. Four of these tell a push that is not taken for itself
from one the server did not take, and the server writes the last two to its log
(JSON lines on standard error, the event of a line in `fields.event`):

- `publication rejected; inspect current refs and policy`: the push is not one
  the repository takes as its refs and its policy are, a ref at an object
  neither the push nor the repository has for one. Nothing is logged beyond the
  request.
- `the repository was held by other work for as long as a push waits; push
  again`: another push, a merge of segments or a sweep held the row of the
  repository for `http.database_statement_timeout_ms`, or the database made the
  publication give way to another transaction (SQLSTATE `55P03`, `40P01`,
  `40001`). Nothing is wrong with what is stored, and nothing is logged beyond
  the request. Where pushes are told this time after time, look for what holds
  the row that long.
- `the server did not keep what this push wrote; push again`: the file of the
  segment the push wrote was not there when the push came to be published. The
  same push writes it anew. The log has a line of level `WARN` with the event
  `segment.gone` and the fields `repository`, `segment` and `trace_id`. A line
  that comes again tells that something removes the files of pushes under way,
  such as a sweep another process runs while pushes take longer than the age it
  leaves files alone at.
- `server storage failure; tell the administrator of the server`: the volume,
  the file system, the database, or a segment of the repository that does not
  give back what it holds. Pushing again finds the same until that is mended. The log has
  a line of level `ERROR` with the event `storage.failed` and the fields
  `repository`, `error` and `trace_id`, and `segment` where the failure was
  found in one segment. `error` begins `storage unavailable:` where the volume
  of the instance is not there or a directory on it is not fit to be used:
  nothing of what is stored is told to be lost by it, and `scrub` is not what to
  run. See that the volume is mounted, that `instance.json` at its root is there
  and readable, and that the directories below it belong to the user of the
  server and nobody else can write in them. It begins `storage I/O:` for the
  file system and `database:` for the database, with its SQLSTATE; anything else
  is what reading a segment ended in, for which `scrub` reads the repository
  through.

`trace_id` is that of the `response.ended` line of the request. A statement of
the server waits for a lock for `http.database_statement_timeout_ms` and may
run for a second longer than that: one the database ends for its own time
(SQLSTATE `57014`) waited for nothing, so it is told as a failure of the
server, not as a repository held by other work.

Enable the configured origin and make the first account explicitly:

```sh
alt-server --config server.json --credential admin.token browser-enable
alt-server --config server.json account-create --login owner --display-name Owner \
  --administrator --reserved-name --principal owner < owner.password
```

The account commands are done by whoever has the configuration, the receipt key
and the database of a self-hosted instance: they take no credential and are not
available over HTTP or in Cloud mode. Each prints the account it changed.

A password is read from standard input and from nowhere else: one line of 12 to
1024 bytes, without its line end. No argument, no variable of the environment
and no file names one, and a terminal as standard input is refused, since it
would show what is typed. It is not printed, not in the instance audit and not
in the log.

An account has an id, `acct_` and 32 hexadecimal digits, that never changes and
is never given to another account. Its login name, its display name and its
addresses can change; its tokens, grants and sessions belong to the id. What the
account is called in a token, a grant, a request and a signed receipt is its
`actor_id`, which is the id itself. `--principal owner` is for the account of an
actor that tokens and grants were already issued to, as the first token of an
instance is: the account then goes by that actor, and what was issued to it is
the account's.

One text names one identity. A login name is never a text another actor goes
by: `account-create` refuses a name that is what another account is called on
the protocol, or that tokens or grants were issued to, and `--principal`
refuses an actor that is the login name of another account; a new actor
without an account is refused the login name of an account, also one that was
given up. Where a command takes an actor (`grants`, `review-grant`,
`token-issue`, `recover-local-token`) or an account, the text is the id of an
account, the login name an account has now, or what an actor is called on the
protocol, whichever it is; a text that is none of them is, for the commands
that take an actor, a new actor of its own, without an account. Write
`id:acct_…`, `name:alice` or `principal:ci` to say which is meant. A text that
is the login name of one account and the actor of another identity, which only
tables written by hand hold, is refused with both named and nothing is done
until it is written one of these ways. A text that begins like an account id
and is none is `unknown account`, not a new actor. `local-operator` is the name
the instance audit keeps for these commands: no token is issued to it and no
account is made of it.

A login name is 1 to 39 lower-case letters, digits and hyphens, with no hyphen
at either end. A name that was ever taken is not given to another account, and
the names in `alt_reserved_names` are given only by this command with
`--reserved-name`: every fixed segment of a path the server answers, at
whatever depth (`web`, `v1`, `git`, `commits`, `tree`, `emails`, …), the first
segments of the pages of the package registry (`explore`, `search`, `share`,
`v2`, …), and what reads as the instance itself (`admin`, `owner`, `root`, …).
What a request says beside its path, the name of an argument of a query or a
kind of content (`after`, `path`, `json`, …), is no segment and is not held
back. The list holds back names that are taken from now on: an account that
has one of them already keeps it.

`--kind` is `human` (the default), `service` or `agent`. An agent account stands
under the account of a person, named with `--parent`, and has no password and is
no administrator; `--no-password` makes an account that does not sign in with a
password, and then nothing is read. `managed` accounts belong to an
organization, and this version has no organizations: none can be made.

```sh
alt-server --config server.json account-email-add example-user --verified < address
alt-server --config server.json account-email-verify example-user < address
alt-server --config server.json account-email-primary example-user < address
alt-server --config server.json account-email-public example-user < address
alt-server --config server.json account-email-public example-user --none
alt-server --config server.json account-kind owner service
alt-server --config server.json account-state example-user read_only
alt-server --config server.json account-list --limit 100
alt-server --config server.json account-show example-user --private-emails
```

`account-list` prints a page of up to `--limit` accounts (1 to 100, 50 where
none is given) and, as `next`, what to give as `--after` for the page that
follows, where one does.

An address is read from standard input like a password, so that it is in no
argument a process list shows. Only ASCII is taken: a name of printable
characters, one `@`, and a domain of letters, digits, hyphens and dots, with an
internationalized domain written in its `xn--` form. It is held in lower case.
An address with a letter outside ASCII, a space or a character that is not
shown is refused, and the refusal says so: the server has no rule yet that
makes one form of the ways such an address is written, and without it one
mailbox could be verified by two accounts under two spellings.

An address nobody verified holds nothing: any number of accounts may add the
same one, and none is told whether another has it. Verified, an address is of
one account of the instance; when one account verifies it, what the others had
of it is removed, each with a fact. An address that stays unverified is removed
seven days after it was added. `--verified`, and
`account-email-verify` for an address added before, count it as verified on the
word of the operator, which the facts of the account say; this is how an
address is verified on an instance that sends no mail. The first verified
address of an account is its primary one, and an account with a verified
address always has exactly one primary address, which the database holds also
between two changes made at once. The public address is the one
the account shows to everyone; `--none` shows none. An account is signed in to
by its login name or by any verified address, in whatever case it is typed.

Sign-in attempts are counted twice. What is told to whoever attempts is the
count for the text that was typed and the address it comes from: past ten a
minute from one address the answer is 409 with `Retry-After`, whether or not
the text names an account. The attempts on one account, by its login name and
every address of it together, are counted as well and told to nobody: past the
same numbers an attempt is answered exactly like a wrong password, with a 401,
after its password was checked, and opens no session even where the password
was the right one. Were that count told, ten attempts by a login name followed
by one by an address would say whose address it is. The price is paid by the
owner: for the minute in which someone else has used up the attempts on an
account, its owner signing in from the same address or network with the right
password is told that the password is wrong, not to try again later. The
server logs `sign_in.held`, without the account, each time it fails a sign-in
this way.

An address that is not the public one of its account is told by
`account-show --private-emails` to the operator, by `GET /web/account/emails`
to the account itself, and by the two lists of `/web/users` to super
administrators; a commit page tells the account and super administrators what
a commit object says. No other command, no other response of the server, no
line of the log, no entry of the instance audit and no fact of an account has
one: the facts name an address by a digest, and name an account by its id
alone, never by a login name. A backup has every address, in the database dump
that is encrypted to the recipient of the backup; its manifest and what
`backup` and `restore` print have none.

The digests are keyed with the email key of the instance, a key of its own in
the file the configuration names as `email_key_file`; `secret email-key` makes
one. It is not the receipt key, so that the receipt key can be replaced one day
without the facts losing what they name. The file has a line for each key, its
number and 64 hexadecimal digits, and each digest is kept with the number of
its key: a later key, added as another line with the next number, makes the
digests from then on, and the earlier lines stay so that earlier digests are
still found. An instance without an email key adds and verifies no address,
and says so. A file that holds another key under a number the instance has
digested with is refused; `secret email-key --number N` makes a file whose key
has the number `N`. `backup` takes the email key as an entry of its own
in the encrypted archive, and `restore` writes it to the `email_key_file` of
the target configuration, which must name one and whose file must be absent; a
backup without an email key is restored to a configuration that names none.

Where the email key file is gone, put it back from a backup: every backup
made while the file was there has it. `backup` prints `"email_key": true` for a
backup that holds the key. One made while the file is gone holds none: it
succeeds, prints `"email_key": false`, and says so in a line on standard error.
Until the file is back the instance is opened and served as before: `health`,
`account-list`, `account-show`, `account-state`, `recover-local-token`,
`recover-local-administrator`, `backup` and sign-in need no digest and go on.
Commit pages do not: they would show what accounts do not show, and are
refused until the key is there. Whatever changes the addresses of
an account is refused and says what to do. Where no backup has the key, it is
lost for good, and the instance is told so:

```sh
alt-server secret email-key --output email.key --number 2   # above every number the instance had
alt-server --config server.json email-key-lost 1
```

`email-key-lost` marks the key lost, with an `email_key.lost` record in the
instance audit, takes the new key, and digests every address an account has
anew with it, with an `email.digest_changed` fact that names the old and the
new digest. It prints how many addresses that were (`addresses`) and how many
facts are left that name an address no account has any more
(`history_unmatched`). Those stay as they are and are found by nothing from
then on: an address that was removed from an account is no longer kept from
other accounts, and a commit by such an address is no longer counted as that
account's. Run again, the command changes nothing. A key that was marked lost
makes no digest again, even if its file is found. Then restart the service: it
reads the key file once, when it starts, and until it is restarted it refuses
every change of an address with the keys it read before.

`account-state` makes an account `active`, `read_only` or `disabled`. A
read-only account keeps what it may read and changes nothing: it begins no
publication and uploads nothing, a push of it is refused before its body is
taken, it decides no review, and it administers nothing. It still signs in and
out, and an agent it hands a credential to can read and no more. A disabled
account has every token and session revoked and signs in to nothing. Every
change of state ends the sessions of the account. The last administrator
account that can act cannot be disabled or made read-only. An agent account is
no more than the account of the person it stands under: while that account is
read-only the agent only reads, and while it is disabled the tokens of the
agent are refused; they are not revoked, and are good again when the person is
active again. `account-kind` ends the sessions of the account and revokes its
tokens, which say what kind it was. A command that asks for what is so already
changes nothing and records nothing.

A password must contain 12 to 1024 bytes. The account must receive separate
repository grants. After enablement, removing the browser configuration
prevents the service from starting; it cannot silently rebind existing sessions
to another origin.

The workbench uses HttpOnly, host-only sessions and exact Origin plus CSRF checks
for mutations. Passwords are not Git HTTPS credentials. Users can inspect their
signed-in devices and sign them out from Settings; signing out revokes the
current session. Disabling an account, or an administrator resetting its
password, revokes its existing credentials, including CLI/agent tokens. Changes are recorded in the
instance audit. The explicit administrative reset command, with the password
on standard input:

```sh
alt-server --config server.json --credential admin.token account-password-reset owner \
  < replacement.password
```

If all administrator credentials are lost or revoked, an operator with physical
access to the configured database and receipt key can recover an **existing**
local administrator. This operation is unavailable over HTTP and in Cloud mode:

```sh
alt-server --config server.json recover-local-administrator owner \
  --reason "Recovered a locked administrator" < replacement.password
```

Recovery re-enables that account, advances its account generation, revokes its old
credentials, and records the reason under `local-operator`. It never creates a
Cloud login or claims another account by matching an email address.

#### Settings of an account

A signed-in account manages itself in the workbench. Each page has an address
that does not change and can be linked to and bookmarked:

| Address | Page |
|---|---|
| `/#settings/account` | id, login name, display name, kind, state; change the display name and the login name |
| `/#settings/password` | change the password; `/.well-known/change-password` redirects here |
| `/#settings/emails` | the addresses of the account and their marks |
| `/#settings/sessions` | signed-in devices; sign one out, or all others |
| `/#settings/tokens` | terminal credentials and agent credentials, with revocation |
| `/#settings/accounts` | super administrators: accounts, their states, addresses waiting for verification |
| `/#settings/instance` | super administrators: instance status and operation history |

`/#settings` is the account page. The pages call these endpoints, all under the
session cookie, and with the origin and CSRF checks where they change something:

| Endpoint | What it does |
|---|---|
| `GET /web/account` | the account, until when its identity counts as confirmed, and the ways to confirm it |
| `POST /web/account/display-name` `{display_name}` | change the display name |
| `POST /web/account/login-name` `{login_name}` | change the login name (confirmed) |
| `POST /web/account/confirm` `{method:"password",password}` | confirm identity |
| `POST /web/account/password` `{current_password?,new_password}` | change the password |
| `GET /web/account/emails` | every address of the account, with its marks |
| `POST /web/account/emails` `{email}` | add an address, unverified (confirmed) |
| `POST /web/account/emails/remove` `{email,release}` | remove an address (confirmed) |
| `POST /web/account/emails/primary` `{email}` | make a verified address the primary one (confirmed) |
| `POST /web/account/emails/public` `{email}` | show a verified address publicly, or none with `null` (confirmed) |
| `POST /web/account/emails/attributes-commits` `{email,attributes_commits}` | switch whether commits signed with the address count as the account's (confirmed) |
| `GET /web/sessions`, `POST /web/sessions/{id}/revoke` | list devices; sign one out (another than the asking one: confirmed) |
| `POST /web/sessions/revoke-others` | sign out every other device (confirmed) |
| `GET /web/users`, `POST /web/users`, `POST /web/users/{id}/state` `{state}` | super administrators: list accounts with their primary address, make one, set `active`, `read_only` or `disabled` |
| `GET /web/users/unverified-emails?after=`, `POST /web/users/{id}/emails/verify` `{email}` | super administrators: a page of the addresses that wait (`items`, and `next` to ask the following page after), and marking one verified |
| `GET /web/accounts/{login name or id}` | what an account shows of itself; see "Commits and accounts" |

An address is never part of a path: it is in the body of the request.

**Confirming identity.** What whoever took over an open session could not undo
is done only within 15 minutes of the session proving to be its account: the
endpoints marked "confirmed" above, and approving a terminal login, which makes
a credential. Signing in is such a proof. Later the endpoint answers `428`, the
workbench asks for the password and repeats the request. A wrong password is
answered `403`. The attempts are counted for the account and the address the
session asks from, ten a minute, apart from the sign-in attempts: no count of
the sign-ins is read or written, so nobody who is not signed in to an account
keeps it from confirming by guessing at its login. Past the number the answer
is `409` with `Retry-After`; whoever is told is signed in to the account. `GET /web/account` lists the ways to confirm in `confirmation`, the one
to offer first at the front; a password is the only one now, and the `method`
field of the request is where another is named once accounts have one.

**Password.** A password is changed with the current one, or without it inside
the 15 minutes, five times an hour at most either way: the sixth is answered
`409` with `Retry-After`. Every other session of the account ends at once and the one
that made the change stays. Tokens are not revoked: each was issued for a use
of its own with an expiry of its own, is listed and revoked on the tokens page,
and a client holding one would otherwise stop working for no reason it could
tell. (An administrator's `account-password-reset` and the operator's recovery
do revoke everything: they are for an account someone else may have got into.)
The forms carry the `autocomplete` values password managers go by: `username`
and `current-password` on the sign-in and confirmation forms, and `username`,
`current-password` and `new-password` on the change form.

**Login name.** A new login name follows the rules of a new account: its form,
the reserved names, and that no other identity of the instance goes by the
text. The earlier name stays with the account: nobody else is given it, it does
not sign in, and the account can take it back. Because every name an account
had is its own for good, an account takes another name twice in 30 days at
most; the third time is answered `409` with `Retry-After`, the seconds until it
may. Each time a name is taken or given up is a row of `alt_name_events`, which
is only added to and has the name and the id of its holder in it: who went by
a name at a time is read there. The rows of `alt_names` are derived from
these facts and can be emptied and made of them again.

**Addresses.** An address an account adds is unverified, and five of one
account wait at once: a sixth is refused until one is verified or removed. This instance sends no
mail, so the page says that it waits for an administrator: a super
administrator sees it under `/#settings/accounts` and marks it verified, and
the `email.verified` fact names the administrator who did. The primary address
cannot be removed. Removing a verified address ends what it counted for in the
attribution history and keeps it from every other account, unless the account
releases it with the removal. An address that is not the public one of its
account is returned only by `GET /web/account/emails` to the account itself and
by the two super-administrator lists; no other response, error, log line, audit
entry or fact has one.

Each verified address has a switch, "counts for commits" (`attributes_commits`,
on unless switched off), and the page says what it means. On: a commit signed
with the address is shown as the account, which is also how anyone who can push
a commit to a repository they can read learns that the address belongs to the
account, public or not (see "Commits and accounts"). Off: no commit signed
with the address is shown as the account's, whatever time the commit says it
was signed at; while the account holds the address and does not show it, the
address is left out of those commits for everyone else ("Email not public").
The switch goes by what it is set to now: switched on again, every commit by
the address is the account's as before. Each switch is a fact of the address
for good, so an address is switched four times in 24 hours at most; the fifth
is answered `409` with `Retry-After`.

#### Pages of a repository

Every route below is a `GET` under `/web/repositories/{repository}`, answered
to a signed-in session whose account reads the repository: `401` without a
session, `403` for an account that does not read it. A commit is named by its
40 hexadecimal digits, and one no ref the caller reads leads to is answered
`403`, as one that does not exist is. A path is the hexadecimal digits of its
bytes, so a name that is no text is asked for like any other; the root is the
empty path. A path nothing is at, a ref of a name nothing has, and a page past
the end are answered `409`. `display_path` is the path for a person to read,
what is no text in it written as `\xNN`. In every name, path and first line
written for a person to read, a control character and a character that turns
the direction text is shown in (U+061C, U+200E, U+200F, U+202A to U+202E,
U+2066 to U+2069) is written as `\u{…}`, so that a name is not shown as
another than it is. The lines of a hunk are the content of a file as it is:
a page shows them as text and makes such characters visible itself.

What a commit changed, the last changes of a directory and a history asked
for by a path or an author take work. Each answer is bounded in what it
reads, does and writes whatever the repository holds, as told below, and one
account has two of them made at once, all accounts together half of
`http.workers`, of which one account leaves one to the others wherever there
are two: one beyond that is answered `503` with `Retry-After: 2`, a place
being free again once a page is made. A page that asks for several of these
asks for them one after another, or two at a time at the most.

| Route | Answer |
|---|---|
| `commits?after={commit}&path={path}&author={who}` | a page of first-parent history |
| `commits/{commit}` | one commit |
| `commits/{commit}/changes?after={n}` | the files the commit changed, a page at a time |
| `commits/{commit}/changes?brief=1&after={n}` | the same files, with nothing of what changed in them |
| `commits/{commit}/changes?path={path}&after={lines}` | one changed file, from a line of its hunks on |
| `tree?commit={commit}&path={path}&after={n}` | a page of a directory |
| `tree/commits?commit={commit}&path={path}&after={n}&more={cursor}` | the commit that last changed each entry of a directory |
| `source?ref={name}&path={path}&after={n}` | what a branch, a tag or a commit has at a path |
| `objects/{id}?commit={commit}&path={path}` | the beginning of a file as text; `/download` for all of it |
| `source/content?commit={commit}&path={path}` or `source/content?ref={name}&path={path}` | the bytes of a file, for a browser to show as an image or as plain text |

**History.** `commits` answers `{"items": [...], "next": "commit or null"}`,
forty commits to a page from the default branch down its first parents; `after`
is the commit a page begins at, which the `next` of the page before gives.
With `path`, the page holds the commits that have at that path something else
than their first parent has (a file, or anything under a directory), which are
the commits `git log --first-parent -- <path>` names. With `author`, it holds
the commits whose author a page shows as that account, named by its id or its
login name, or with that address. Only what the page shows is asked by: an
address an account holds and does not show finds nothing, for anyone. Both may
be given. One answer does 8000 steps of work, a commit a step and each tree
looked into for its path a step, which is about 2000 commits of a path one
directory down; and it reads 400 commits to ask whose they are. A page that
did not fill by then, even an empty one, has a `next` all the same, and the
history is at its end only where `next` is null.

**What a commit changed.** `commits/{commit}/changes` compares the commit with
its first parent, a merge too, and a commit without a parent with nothing:

```json
{"commit": "…", "parent": "… or null", "files": 12, "files_truncated": false,
 "similar_renames": true, "next": "100 or null",
 "changes": [{
   "path": "hex", "display_path": "src/lib.rs",
   "previous_path": "hex or null", "previous_display_path": "… or null",
   "kind": "added | deleted | modified | renamed", "similarity": 97,
   "before": "blob id or null", "after": "blob id or null",
   "before_mode": 33188, "after_mode": 33261,
   "before_bytes": 1204, "after_bytes": 1310,
   "uncompared": "identical | link | binary | size | lines | unasked, or null",
   "compared": {
     "additions": 3, "deletions": 1,
     "before_unterminated": false, "after_unterminated": false,
     "hunks": [{"old_start": 7, "old_lines": 7, "new_start": 7, "new_lines": 9,
                "section": "fn main() { or null",
                "lines": [" both have it", "-the old one has it", "+the new one has it"]}],
     "hunks_next": "2000 or null", "byte_marks": false}}]}
```

`files` counts every file that changed and was found. What is found is
bounded whatever the commit holds: 50,000 files, no file of a path longer
than 4096 bytes (the longest a request asks for one by) nor anything under a
directory of such a path, 8 MiB of paths in all, and 16 MiB of trees read.
Where something was left out for one of these `files_truncated` is true, and
the files are those found first in the order of the tree. What a commit
changed is found once and kept for its pages, for 64 commits and up to 64 MiB
at once.
A page holds 100 files, or fewer where what is written of them comes to 2 MiB
or where the versions of its files have 400,000 lines between them;
`next` is the `after` of the page that follows. Files are in the order of the
tree, a renamed file where its new path is. Renames are found as Git finds
them by default (half of the content kept, `similarity` in hundredths),
within bounds: where the removed files times the added ones are more than
40,000, where comparing them would come to more than 512 MiB (for each pair
the sizes of its two files, as the index has them before a file is opened),
where a file is larger than 1 MiB, or once 4 MiB of files were read, a file
is renamed only where another has its very content, and `similar_renames` is
false. Modes are numbers, as the
review of a request has them (`33188` is `100644`).

`compared` tells what changed inside a file of text: every line added and
removed counted, and the hunks with three lines of context. A line of a hunk
begins with a blank, `-` or `+` and has no line end. A byte that is no UTF-8
is written as the character U+F700 plus the byte (U+F7E9 for `e9`), of an
area no script has characters in, so that two lines that differ in such a
byte alone are told apart; `byte_marks` (beside `hunks_next`) is true where a
line told here has one, and a page shows these characters as the bytes they
stand for only then. `old_start` and `new_start` are the number of the first
line of each version in the hunk, or of the line that would follow where the
hunk has none of that version. Where `compared` is null, `uncompared` says why,
each reason by a word of its own:

| `uncompared` | The file |
|---|---|
| `identical` | has the same content before and after: its mode alone changed |
| `link` | is a link to a commit of another repository |
| `binary` | is no text: a version has a NUL in its first 8000 bytes. Only the two sizes are told |
| `size` | has a version larger than 1 MiB that is not seen to be binary by its first bytes (one stored as a delta of more than 8 MiB is not opened to see) |
| `lines` | has more than 100,000 lines between its two versions |
| `unasked` | is on a page asked for with `brief=1`, which opens no file: its path, kind, ids, modes and sizes are told and nothing else |

The two versions of a file that is not compared are had by
`objects/{id}/download`. One answer tells 2000 lines of the hunks of a file,
or fewer where they come to 256 KiB; `hunks_next` is then how many lines were
told, and `changes?path={path}&after={hunks_next}` answers the same file from
that line on, in the same form, the hunk it begins inside saying the lines it
begins at.

The review of a request (`…/requests/{actor}/{request}/review`) tells each of
its changes through the same comparison: beside `patch`, the two whole
versions, it has `compared` as above, and `uncompared` where that is null:
`binary` for a version that is no text, held to be that as the page of a
commit holds it (a NUL in its first 8000 bytes), `size` where the versions
were left out for the room of the review, `lines` where the change has more
than 100,000 lines or the changes before it had the 400,000 a review compares.
A change said to be `binary` has no `patch`; a version of text that is no
UTF-8 is given and compared with each byte that is not written as its mark,
as above, and the change has `byte_marks` true where its `patch` holds one.
The two versions take of the 2 MiB a review has for them what they are
written in, a mark three bytes. The hunks
of one review come to 2 MiB at the most, and `compared_truncated` is true
where they were cut or left out for their lines; `changes_truncated` says what
it said before, that a change was left without its two versions or left out.

**Directories.** `tree` answers a page of 500 entries, `next` the `after` of the
following page:

```json
{"commit": "…", "path": "hex", "display_path": "…", "parent": "hex or null",
 "next": "500 or null", "entries_truncated": false,
 "entries": [{"name": "…", "path": "hex", "display_path": "…", "oid": "…",
              "kind": "tree | blob | symlink | gitlink", "bytes": 1204}]}
```

`bytes` is the size of a file, and of a link in the tree the length of where
it leads; it is null for a directory and for a link to another repository.
An entry whose path is longer than 4096 bytes, the longest a request asks for
one by, is left out of every page of a directory, `tree`, `source` and
`tree/commits` alike, and the page has `entries_truncated` true, as the page
of what a commit changed has `files_truncated`. So an entry is written in a
hundred kilobytes at the most, and a page in that beyond what it is bounded
to. A page goes through 20,000 entries at the most, those it leaves out
counted: where they are all left out it has fewer entries than a page holds,
or none, and `next` says where the following page begins.

`source` answers what `ref` has at `path` without the directories above being
asked for one by one. `ref` is a branch or a tag by its short name (a branch
first), any ref by its whole name (`refs/…`), a commit by its 40 digits, or
nothing for the default branch. Forty hexadecimal digits are always a commit:
a branch of such a name is asked for by its whole name:

```json
{"commit": "…", "reference": "refs/heads/main or null", "path": "hex",
 "display_path": "…", "parent": "hex or null",
 "kind": "tree | blob | symlink | gitlink", "oid": "…", "mode": 33188,
 "bytes": 1204, "entries": null, "entries_truncated": false, "next": null,
 "object_url": "/web/repositories/…/objects/{oid}?commit=…&path=…"}
```

A directory has `entries` and `next` as `tree` has them, and `after` asks for
its following pages; a file has `bytes` and `object_url`, where its content is
asked for; a link to another repository has neither.

**The bytes of a file.** `source/content` answers the file a commit has at a path, or a
ref (a branch or a tag by its short or whole name, the default branch where
`ref` is empty): exactly one of `commit` and `ref` is given, and `path` is in
hex as everywhere here. It is held to what its caller is shown as `source`
is, through the same function. The answer is the bytes and no JSON:

| Header | Value |
|---|---|
| `Content-Type` | `image/png`, `image/jpeg`, `image/gif` or `image/webp` where the file begins as one; `text/plain; charset=utf-8` where all of it is UTF-8 and it has no NUL in its first 8000 bytes; else `application/octet-stream`. An SVG and a page of HTML are text |
| `Content-Disposition` | `inline` for an image and for text, `attachment` for the rest, with `filename*=UTF-8''` and the last part of the path |
| `X-Content-Type-Options` | `nosniff` |
| `Content-Security-Policy` | `sandbox; default-src 'none'`: nothing in the file runs or loads anything |
| `ETag` | the id of the blob, in quotes |
| `Cache-Control` | `private, max-age=31536000, immutable` asked for by `commit`, `private, no-cache` asked for by `ref` |
| `Accept-Ranges` | `bytes` |

`If-None-Match` with that `ETag` is answered `304` and the file is not read.
`Range` with one run of bytes (`bytes=0-99`, `bytes=100-`, `bytes=-100`) is
answered `206` with `Content-Range`, `416` with `Content-Range: bytes */{size}`
where the run begins past the end, and with the whole file where it asks for
several runs, is written as none is, or comes with an `If-Range` that names
another `ETag`. A file larger than 16 MiB is not given here, whole or in part
(`413`): it is downloaded by `objects/{id}/download`. A directory, a symbolic
link, a link to a commit of another repository, a path with nothing at it, and
a path with an empty part or `.` or `..` in it are answered `409`. The file is
read into memory for its answer and takes no place among the pages that take
work, nor of the room downloads have on disk.

**Last changes.** `tree/commits` answers apart from the directory, which is
shown before it comes:

```json
{"commit": "…", "path": "hex", "display_path": "…",
 "entries": [{"name": "…", "path": "hex", "commit": "…"}],
 "entries_truncated": false,
 "commits": [{"commit": "…", "summary": "the first line of what it says, or null",
              "at": "seconds or null"}],
 "pending": 2, "more": "cursor or null", "next": "200 or null"}
```

An entry was last changed by the commit `git log -1 -- <entry>` names: the
nearest one below `commit` that has it otherwise than each of its parents, the
search going on from a merge to the first parent that has it the same. Each
commit is told once, in `commits`, whatever number of entries it changed:
`summary` is the first line of what it says up to 200 bytes of it, which is a
line of a list, and null for a commit larger than 8 MiB, which is not read.
One request searches for 200 entries of the directory, from the one after the
first `after` on, and `next` is the `after` of the following 200. One answer
does 8000 steps of work: a commit, each of its parents, and each tree looked
into or gone through for them are a step each, so a history without merges
is gone down about 2000 commits and one of wide merges less. An answer is
written in 512 KiB. `entries` holds the entries found and told by then;
`pending` counts those that were not, and the same request with `more` as the
answer gave it goes on from where that answer ended and answers the entries
found since. `more` names commits and entries, and is held to commits the refs
lead to that have those entries as `commit` has them (`403`, `409`). Holding
it to them reads their trees down to the directory again, within 64 MiB of
its own, and no answer says more to go on from than that reads: an answer
ends before the commits it would be at take more, and where the latest of
them cannot be gone past for that, the others are gone through first. So what
an answer gave to go on from is not refused for what it takes to read. A
commit that cannot be gone through within the work of one answer, which takes
thousands of parents or parents whose trees come to more than an answer
reads, is answered `413`.

A directory whose entries are not in the order Git writes them, which a push
may bring, is searched as any other: it is gone through once for the entries
sought in it, a step for each 1024 of them, and sorted where it is looked
into again.

#### Commits and accounts

The commit list (`GET /web/repositories/{repository}/commits`) and the page of
one commit (`GET /web/repositories/{repository}/commits/{id}`) show who a
commit is by through one function. `author` and `committer` are each

```json
{"name": "…", "email": "… or null", "at": "seconds or null",
 "email_withheld": true,
 "account": {"id": "acct_…", "login_name": "… or null", "disabled": false},
 "written": {"name": "…", "email": "…"}}
```

Where the address of the line counted as an account when the line was signed,
`name` is the display name of the account, `email` its public address (null
where it shows none), and `account` leads to its page. Nothing in the response
is what the object says then, neither the address nor the name, except
`written`, which is there only for the account itself and for super
administrators. Where the address counts as no account, `name` and `email` are
what the object has, and `account` is null. One case apart: an address that
counts as no account and that some account holds verified and does not show
now is not handed out either. `name` is what the object has, `email` is null,
`email_withheld` is true (the field is absent everywhere else), and `account`
is null: neither the address nor whose it is is told. The account itself and
super administrators are shown such a line as the object has it. Once the
account removes the address, it is no address of the account and is shown as
the object has it.

The `author` and `committer` lines are read as Git reads them, so that the
page and `git log` name the same person: the last line of the headers that
begins with `author ` or `committer `; the name up to the first `<`, the
address between that `<` and the first `>` after it, with no blanks removed;
the time after the last `>`, counted only where digits are followed by a zone
that begins with `+` or `-` and a digit. A line that does not say when has
`at` null and is asked about as one signed before anyone had its address.

Which account an address counts as is decided in two steps. First, what the
account that holds the address has set now: while "counts for commits" is off
for a verified address, the address counts as no account, for every commit,
whenever the line says it was signed. Otherwise it is read from the attribution
history (`alt_email_attribution_events`), by the time of the line:

- within a period in which an account had the address verified: that account;
  before the first such period of the address: the account of that period,
  since an address is verified after the commits it signed. The time the
  switch was off in between is no gap once it is on again;
- after the account removed the address: no account, until an account has it
  again. What was signed before the removal stays the account's, whatever the
  switch was set to when the address was removed: that is what "the commits
  it counted for stay yours" means. An address that was released and verified
  by another account counts as that one from then on;
- an account that removed an address and verifies it again: who the time in
  between counts as depends on whether another account had the address
  verified meanwhile. Where none had, that time is the account's too, as the
  time the switch was off is. Where another had, its period is its own, and
  the time from each removal to the next verification is no account's;
- a disabled account is still whose its commits are, shown by its names and
  without its public address. So is an account that goes by no login name any
  more: `login_name` is null and its page is asked for by its id;
- an address is compared in lower case; one with a character outside ASCII
  is no account's, and neither is one digested only with a key that was marked
  lost.

What attribution tells of an address. A verified address counts for commits
whether the account shows it or not, and the time in a commit is whatever its
writer put there. So an account that may push to any repository it can read
can write a commit with an address it guesses as the author, push it, and
open the commit list: where the address counts for an account the line is
shown as that account, with a link to its page, and otherwise as written.
That answers "is this address a verified address of an account here, and of
which one" for public and private addresses alike, as often as it is asked,
with no rule set on the repository. It is how verified addresses work on other
forges too, and it is what switching "counts for commits" off for an address
stops: the address then counts for no commit, whatever time the guess puts in
the commit, and a guess at it is answered as an address of nobody is, except
that it is left out (`email_withheld`), which says that some account holds it
and not which.

An address an account removed is another matter. What it counted for before
the removal stays the account's by the attribution history, so whoever knows
the address can still write a commit with it, dated before the removal, and
be shown whose it was. Releasing the address with the removal does not change
that: it lets another account verify it. Cutting that last tie would take
removing the stretch of the attribution history that names the account, by a
super administrator, after the account released the address. This version has
no such operation.

Attribution changes what is shown, and no object. What hiding an address on
the pages does not hide:

- A clone has every commit with the name and the address it was written with,
  and so does whoever may read the repository through Git or the `/v1/` content
  endpoints, and every mirror the repository is pushed to. Taking an address
  out of a history takes rewriting the history. For the same reason the
  workbench does not hand out a commit object as a download (`409`); trees and
  files are downloaded as before.
- The id of a commit is the hash of its bytes, addresses included. The pages
  show the id, the tree, the parents, the time and the whole message; what is
  missing of the object is the name, the address and the zone of two lines. A
  guess at those is checked against the id without asking the server: hiding
  the address keeps it from being read off a page, and not from being
  confirmed by someone who already suspects it.
- The message of a commit is shown as it is written. A trailer in it
  (`Signed-off-by:`, `Co-authored-by:`) with an address shows that address to
  everyone who is shown the commit.

An account has a page at `/#account/<login name>` (`/#account/<account id>`
leads to the same page), from `GET /web/accounts/{login name or id}`: its login
name, display name, kind and public address, and whether it is disabled; no
address it does not show. A name the account gave up leads to it. An account
that is not there is `{"account": null}`; what is neither a login name nor an
account id by its form, `acct_` followed by anything but 32 hexadecimal digits
included, is answered `409`. Whoever is signed in may ask; nobody else is told
anything, as with every other page of the workbench.

**Rules for pushes.** A ref policy (`branch-policy`) may set two rules, both
off unless set:

```json
[{"refs": {"Namespace": "refs/"}, "allow_force": true, "allow_delete": true,
  "require_review": false,
  "committer_is_pusher": true, "no_private_addresses": true}]
```

- `committer_is_pusher`: every commit the refs come to reach is committed
  with a verified address of the account that pushes, public or not. A token
  of an actor without an account has none.
- `no_private_addresses`: no commit the refs come to reach has as its author
  or committer address, and no annotated tag as its tagger address, a verified
  address that any account of the instance holds and does not show.

A rule of a policy is asked about what the refs under that policy come to
reach by the update and did not reach before it: every commit reachable from
the new value of a ref the update creates or moves under the policy, and not
from any ref under the same policy as it was before the update, and every
annotated tag such a ref comes to name. It does not matter which push brought
the objects: a commit pushed first to a ref no rule holds is asked about when
a ref under the rule is moved to it, although that push carries no object.
What the refs under a policy reached before is not asked about again, so the
first push after a rule is set on a repository with a history is held to what
it adds, and the history as it was stays. A deleted ref comes to reach
nothing. The commits are found by the commit graph the segments keep, without
reading the history that was already reached; the walk is bounded by the
`walk_steps` limit of the instance. A refused push changes no ref.

Two things follow from asking by policy, and say where to set a rule. A rule
on a policy over the tags alone (`refs/tags/`) asks about the whole history
the first tag that names an existing commit comes to reach, since no ref
under that policy reached it before, and refuses the tag for any commit in it
by someone else: `committer_is_pusher` fits a policy over the branches, or
over `refs/` as a whole. And where the last ref
under a policy is deleted and made again, or renamed, nothing under the policy
reached its history any more, and all of it is asked about again. Each
annotated tag under the policy is read at every push to a ref under it, to
find the commit it names: a policy with rules over thousands of annotated
tags costs every such push that many reads.

Git shows the object and the rule, and no address:

```
remote: error: object 3f…: its committer address is not a verified address of the account that pushes (rule committer_is_pusher)
 ! [remote rejected] main -> main (a commit is refused by a rule of this repository)
```

A publication over the native protocol is held to the same rules and is
rejected with the same sentence. Whoever may push to a repository that sets
`no_private_addresses` can find out by pushing whether an address is a private
address of some account: that is what the rule refuses. The refusal does not
say whose; the commit pages do, to anyone who may push to a repository they
can read, wherever the address counts for commits (see "What attribution tells
of an address" above). The rule is not counted or slowed for that reason: the
pages answer more, to the same people.

Both rules read the address of a line as Git reads the line (see above), and
a commit or a tag a push brings is refused where one of these lines is not as
Git writes one, with what `git fsck` says of it: `missingEmail`, `badName`,
`badEmail`, `missingNameBeforeEmail`, `missingSpaceBeforeEmail`,
`missingSpaceBeforeDate`, `badDate`, `badDateOverflow`, `zeroPaddedDate`,
`badTimezone`, `nulInHeader` and `multipleAuthors`, all of which Git counts as
errors, and a second `committer` or `tagger` line, which Git takes and which
each tool then reads its own way. A `tagger` line is held to this wherever it
is among the headers of its tag: `git fsck` looks for it right after the `tag`
line alone, and takes a tag that has it further down with the warning that it
has no tagger, while `git for-each-ref` and `git show` read it from there. So
a line with two addresses in angle brackets, which different tools would read
as two different people, does not enter a repository by a push. Neither does a commit without its `author` or
its `committer` line where Git looks for it, after the tree and the parents
and in this order (`missingAuthor`, `missingCommitter`), nor one whose headers
do not end (`unterminatedHeader`); a tag without a `tagger` line is taken, as
Git takes it with a warning. As with the names of trees, this holds for the
objects a push brings: what a repository already holds is kept and read as
Git reads it. There is no setting that lets such an object in.

**What a client is offered to commit as.** `GET /v1/identity`, with a token,
answers `{"identity": {"login_name", "name", "email"}}`: the display name and
the public address of the account of the token (`email` null where it shows
none, `login_name` null where it goes by none any more; `identity` null for an
actor without an account). `alt` asks it where a commit is refused because
nobody is named, with the credential of a server the repository is connected
to: `alt auth login` notes, in `credentials.json` under `$XDG_CONFIG_HOME/alt`
(or `~/.config/alt`), the credential file of the last login at each server by
its origin, and a repository names its servers under `alt task remote
connect`. `ALT_SERVER_CREDENTIAL`, where set, names the credential file
instead. `alt` then adds the two `alt config` commands to the refusal. It
waits two seconds for the answer at most; where there is no such credential,
no account, or no answer in time, the refusal is what it is without it. It
writes no configuration. `credentials.json` is only how this hint is found:
where `alt auth login` or `alt auth logout` cannot read or write it, the login
or the logout is done all the same, with its own status, and one line on the
standard error says that the record was not updated.

Repository and task pages expose published content only. Review pages separately
show original provenance and the current policy decision; approval binds the
inspected request, target refs and policy generations. A limited preview always
retains an authenticated original download. If an approval response is lost,
refresh the same review to query the persisted approval before acting again.
Document addresses retain repository, revision and request identity; opening a
shared link independently checks the receiving user's access.

### Terminal login

`alt auth login` works outside a repository. It prints a verification URL and a
short terminal code; open the URL, sign in, compare the code and explicitly
authorize the terminal. Cloud instances use their configured platform account;
self-hosted instances use their local browser account. The approval grants the
account's current authority, including instance administration if held, and never
adds repository access. The credential expires within eight hours and no later
than the approving browser session's expiry.

```sh
mkdir -m 700 "$HOME/.alt-credentials"
alt auth login --server https://alt.example.org \
  --credential-file "$HOME/.alt-credentials/example.json"
alt auth status --credential-file "$HOME/.alt-credentials/example.json"
export ALT_SERVER_CREDENTIAL="$HOME/.alt-credentials/example.json"
```

The destination must be new. Its parent directory must already exist; keep it
private. The CLI saves owned mode-0600 files without printing their secrets and
rejects symlink credential files. Native task remote commands consume
`ALT_SERVER_CREDENTIAL`; do not also set `ALT_SERVER_TOKEN`. The operator's
`--credential` option accepts this file after checking its origin, installation
and receipt key. A browser password is never a substitute for this credential.

If login stops or its outcome is unconfirmed, repeat the same command with
`--resume`. The adjacent `.login` directory contains private recovery state;
retain it until completion. `--no-wait` saves the request and returns the public
URL/code immediately; `--resume` later finishes that same authorization. Device
requests expire after five minutes. An approved request is exchanged for its
credential once; a response lost on the way means starting another login. A
credential already saved in the journal
can still be finalized after its device request expires. An expired request with
no saved credential requires checking Settings for an approval before starting
another login at a new destination.

Settings lists terminal credentials and supports explicit revocation. Browser
sign-out leaves separately approved terminal credentials in place; account
revocation and Cloud authority checks still apply. To revoke and remove the
private local file, run:

```sh
alt auth logout --credential-file "$HOME/.alt-credentials/example.json"
```

If revocation is unconfirmed, the file is retained for a retry. Loopback HTTP is
available only with explicit `--allow-loopback-http` and a literal loopback IP.

### Portable repository migration

Cloud and self-hosted servers use the same signed portable archive. It carries
repository objects, refs, task history, original publication signatures and
explicit historical identity mappings. Passwords, sessions, tokens, private
keys and current review approvals are excluded. The target retains its own
installation identity, signing key and current authorization policy. Archives
contain original repository contents in plaintext: keep them and the private
resume journals in protected storage.

Fresh installation templates enable the `portable` configuration block. Older
configurations without that block keep the API disabled; restarting Cloud
initialization preserves their frozen configuration. An operator can explicitly
enable it in a reviewed runtime configuration. The example budgets allow 16 MiB
of catalog metadata, one million entries, 100,000 publications, 256 MiB per blob,
4 GiB of contents, 32 GiB of verification reads and ten million read operations.
Receiving imports expire after one hour. These are resource ceilings, not a
throughput guarantee. Repository/Cloud quotas and current permissions also
apply. Budget private scratch space and review HTTP timeouts for the expected
archive size; changing a client limit cannot enlarge server limits.

Use an authenticated human administrator with repository read access at the
source and full import authority at an empty destination repository. Create
destination accounts/grants explicitly. An identity mapping records historical
attribution; it does not grant access or copy an old approval. Obtain each
endpoint's credentials with `alt auth login`. Obtain the source installation,
repository ID, recovery epoch and receipt public key through a trusted source
connection, independently of an archive received from someone else.

```sh
alt portable export --credential-file source.json --journal source-export \
  --repository example --output snapshot.altportable --json
alt portable export-status --credential-file source.json --journal source-export --json
```

The journal's verified `envelope.json` contains `catalog.identities` and
`catalog.source`. Supply exactly one mapping for every listed identity, using
both source installation and actor ID. For example, `mappings.json` can contain:

```json
[
  {"installation_id":"source-installation","actor_id":"owner","target_actor":"new-owner"},
  {"installation_id":"source-installation","actor_id":"former-member","target_actor":null}
]
```

`null` explicitly preserves attribution without linking to a current target
actor. A non-null actor must already exist at the destination. Review the
actual catalog rather than copying these illustrative IDs.

```sh
alt portable import --credential-file target.json --journal target-import \
  --repository example --archive snapshot.altportable --mappings mappings.json \
  --source-installation SOURCE_INSTALLATION --source-repository SOURCE_REPOSITORY \
  --source-epoch SOURCE_EPOCH --source-key SOURCE_RECEIPT_PUBLIC_KEY --json
alt portable import-status --credential-file target.json --journal target-import --json
alt portable freeze-source --credential-file source.json --journal source-export --json
alt portable activate-import --credential-file target.json --journal target-import --json
```

Import verifies the complete archive locally before staging and uploads missing
whole blobs; activation is a separate atomic operation. A source freeze succeeds
only if its refs, policies and watermark still match the export. If the source
advanced, abandon the old receiving import, create a new export and new import
journals, then stage and freeze that snapshot. Already stored matching bytes can
be reused. This is a maintenance-window cutover, with no automatic endpoint
switch. Verify the target receipt, original task history and an independent Git
clone before updating client endpoints. Preserve the source for the chosen
observation period. Replaying an accepted import returns its original receipt
and leaves later target writes intact.

After interruption or an unconfirmed response, keep the same journal and query
`export-status` or `import-status`. Repeat the original export/import command
with the same arguments to resume; do not replace its identity mappings or make
a fresh request merely because a reply was lost. An expired receiving import
must be abandoned before staging a new intent. Old-scope unknown results after
recovery require inspection; they are not proof that nothing happened.

```sh
alt portable abandon-import --credential-file target.json --journal target-import --json
alt portable reopen-source --credential-file source.json --journal source-export --json
alt portable retire-export --credential-file source.json --journal source-export --json
```

These are explicit disposition commands, not an automatic final step. Reopening
allows source writes again; retirement releases snapshot retention and requires
the source to be reopened first. Neither command deletes the local archive.
Keep a cut-over source externally fenced if retiring its snapshot. The workbench
offers the same migration operations from repository administration, with an
immutable browser journal and explicit file reselection after a reload.

### Physical backup, upgrade and recovery

`backup` creates a **disaster recovery backup**, including the receipt signing
key, the email key, password hashes and credential records. It is distinct from portable
migration. `age` (an X25519 recipient and identity, or a post-quantum ML-KEM-768 + X25519
one, which age-keygen makes by default from age 1.4 and age 1.3 or later reads) and PostgreSQL `pg_dump`/`pg_restore`
matching the database major version must be on the operator's `PATH`. Keep the
age private identity off the server, and retain the receipt public key from
`health` independently of the backup. The current acceptance tools are
PostgreSQL 18.6 and age 1.3.2.

```sh
alt-server --config server.json backup --recipient age1... --output /backup/new-snapshot
alt-server backup-verify --input /offsite/snapshot --identity /private/backup.agekey \
  --trusted-receipt-key RECEIPT_PUBLIC_KEY_HEX --maximum-bytes 1099511627776
```

The output directory must not exist. Publication, credential updates and GC
wait behind the same instance barrier while metadata and byte contents are
exported. `manifest.json` is a signed completion marker; a missing marker is an
incomplete backup. The tar payload is age encrypted, including the SQL archive,
configuration and signing key. The signed manifest contains plaintext instance
IDs, repository IDs, refs, snapshot watermarks, file sizes and hashes: protect
both output files as confidential backup material. Copy **both** files to
independent storage. Verification checks signatures, ciphertext and every
archive entry, but reports `restored:false`; it is not a restore drill.

Operator scratch space is private and may temporarily contain plaintext SQL
and decrypted files. Use an encrypted filesystem or a private tmpfs for
`TMPDIR`. A killed process can leave its scratch directory behind; retain the
operation's isolated scratch directory until investigation finishes, then
remove that exact directory. Do not expose scratch or backup directories through
the web server.

This release upgrades from schema 18, 19, 20, 21, 22, 23 and 24, and backs up
and restores schema 18 to 24 and the current schema 25. A backup of an instance
that is not yet upgraded requires its schema explicitly, `--schema 18` to
`--schema 24`. Stop
the old service, save and verify its backup, then upgrade, naming the schema the
instance is at:

```sh
alt-server --config server.json migrate --from-schema 19 --output-config server-next.json
alt-server --config server-next.json health
```

The old version reads `server.json` until the new one is in use, and knows
none of the keys this version added: add them to the configuration `migrate`
writes, not to the one it reads. Where the old configuration names no proxy in
`http.trusted_proxies`, `migrate` writes those the environment variable
`ALT_TRUSTED_PROXIES` names (addresses or networks with commas between, as the
package gives its application container), and none where the variable is not
set.

`migrate` refuses the configuration of a Cloud instance, whose schema moves with
its platform generation. From schema 18 every version in between is applied in the same transaction.
An instance at schema 17 or older is first upgraded to schema 18 with the last
release that carries the migrations for schemas 1–17, and backed up again
there. This release refuses such an instance, and a backup taken at schema 17
or older, with a message that names this step; it changes nothing. A new
instance is created directly at the current schema.

The next config is synced before the database transaction. Repeating the same
migration with that exact output file reconciles a committed upgrade after a
lost response. It does not advance the generation twice. Keep the old binary
and config for diagnosis; the old binary is fenced after migration and cannot
open the new schema. An upgrade rollback restores a backup into an isolated
instance, rather than pointing an old binary at the upgraded database.

From schema 18 the same transaction moves published Git objects out of
the content store: objects no pack segment holds are written to a new segment
per repository, every content-store copy of a published Git object is released,
and each repository's stored bytes are counted again from its pack segments and
retained content. Uploads in progress keep their content and continue under the
new generation. The released copies leave the disk with the next garbage
collection.

`collect <repository> [--limit N]` is the only thing that removes content from
the content store: up to `N` contents (100 by default, 1000 at most) that no
publication or upload retains, and the segments they leave empty. The server
does not run it. Without it the uploads that were abandoned, expired or refused
stay on disk; run it for each repository on a schedule, and repeat while
`removed` equals the limit.

`scrub [repository] [--mend]` reads every object of the live pack segments, of
one repository or of all, the way a fetch reads it, and holds what it reads
against the object id. It answers with the count of segments and objects read
and, for each segment that does not give all of its objects back, the first
sixteen of them with what their read ended in; `unread_objects` counts those
that are still not read when the command ends. With `--mend` such a segment is
replaced by its own pack with an index made anew, in one transaction as a merge
replaces segments, and is then read again; a segment whose pack does not verify
is left in place and named with `kept_because`. Versions before this one could
take in a pack whose index then led reads of some objects down a delta chain
longer than is read; run `scrub` once after upgrading from them. A repository
that cannot be read through does not keep the others from being read: they are
told of as above, the ones that failed are listed under `failed` with why, and
the command ends with status 1 (75 where the outcome of a replacement is not
known). A name that is no repository of the instance fails so, and is not told
of as a repository without unread objects. A pack is indexed anew within
`http.indexing_megabytes`; a segment whose pack takes more stays, with
`kept_because`. A segment is read through with each delta applied to its base
once, whatever the length of its chains; the objects kept for the deltas made of
them take 256 MiB at the most.

`reserved-repositories` lists the repositories named as a path this version
answers for itself (`help`, `settings` and the like: a name kept for a page
after the repository was created). It changes nothing and needs no
credential, and reads an instance of an older schema, so that it is run with
the new version before an upgrade. The pages of such a repository are not
reached under this version; Git at `/git/{name}` and the API at
`/web/repositories/{name}` answer for it as before. `next` says what there is
to do: to give it pages, create a repository under another name and push its
refs there. `serve` starts either way, and says the same names in one line of
its log (`repositories.without_pages`, a warning) each time it starts.

`refused-objects [repository]` reads the trees, commits and tags of the live
pack segments, of one repository or of all, and lists those a push is now
refused for. A tree: a name that is `.git` or `.alt` (in any case, and as NTFS
and HFS+ read a name), `.`, `..`, empty or holding `/`, a name twice in one
tree, or a mode of more than sixteen digits. A commit or a tag: an `author`,
`committer` or `tagger` line `git fsck` counts as an error, a `tagger` line
further down that it would count as one where it looks, a second `committer`
or `tagger` line, or a missing line Git requires (see "Rules for pushes"). Each is told under `refused` with its `repository`, `segment`,
`object` id, `kind` (`tree`, `commit` or `tag`) and the `reason` in the words
of `git fsck`; `refused_objects` counts them all and `refused_trees` the trees
among them. It changes nothing. Where there are any, or a repository could not
be read, the command ends with status 1. Versions before this one took such
objects in; run it before upgrading, with the new version against the
instance as it is: it needs no credential, and reads nothing of the database
that schema 21 does not have. What it lists is still served, cloned and
pushed on top of. A tree it lists makes a portable export of its repository
fail, and `scrub --mend` cannot index anew a segment that holds it. A commit
or a tag it lists is exported as it is, and the export is refused by the
instance that imports it, to which every object of it is new. The command
was called `refused-trees` while it listed trees alone, and still answers to
that name.

`backup` reads the instance through in the same way before it copies anything.
Where a segment does not give all of its objects back it makes no backup, ends
with status 1 and tells under `unread` which repository, which segment, how
many objects and the first of them: run `scrub --mend` and back up again. A
segment that stays unread after that (`kept_because`) does not keep the rest of
the instance from being backed up: `backup --with-unread` makes the backup as
the instance is, and its manifest names those segments under `unread`.
`restore` reads what it restored before it activates it. Segments the manifest
names are restored as they are and told of again in the answer. Where it finds
unread objects the manifest does not name (a backup made by a version that did
not read the objects), it restores nothing, unless `--with-unread` is given: the
instance is then restored as it is, the segments are told of, and `scrub --mend`
is run on the restored instance.

While `scrub`, `backup` and `restore` read the objects they write a line to
standard error every ten seconds, such as `scrub: 204800 of 414247 objects of
example read`; a reading that is done sooner writes none. What the command found
is on standard output as before.

From schema 19 the transaction changes how a committed publication is stored.
That version kept the whole publication four times: in the request, in the
receipt of the request's stored result, in the audit record and in the outbox
event. Now the request holds it once and the audit record stays whole; the
stored result and the outbox event keep the receipt without the publication,
and every read puts it back from the request. Receipts, their signatures and
every response are byte for byte what they were. The upgrade rewrites the
existing rows and checks each one: a row that would not read back as the
document it replaces fails the command, and the database stays as it was. The
four columns that hold these documents are compressed with lz4 for values
written from then on; values already stored are not rewritten. The upgrade
needs the lz4 support described above and refuses a server without it. The
space of the shortened rows is returned by PostgreSQL's own vacuum afterwards.

From schema 24 every browser account becomes an account with an id of its own.
The actor its tokens, grants and requests were issued to stays what the account
is called in them (`actor_id`): no credential, no grant, no request, no receipt
and no audit record is written or changed, a token issued before the upgrade is
good after it, and a browser session that was open stays open. The login name
is the one the account signed in with. Login names now are 1 to 39 lower-case
letters, digits and hyphens: a name that is that already stays as it is, and in
any other every run of other characters becomes one hyphen, hyphens at the ends
are dropped and what is left is cut to 39 characters (`bob.smith` becomes
`bob-smith`; where that is taken, `bob-smith-2`). `account-list` shows the
names after the upgrade; tell the owners of the ones that changed. A login name
that is among the reserved ones, as `owner` is, is kept, and the upgrade does
not fail for it; a name that comes out of the rewriting as a reserved one is
given a number like one that is taken (`admin.` becomes `admin-2`). The password
of an account is kept. The upgrade is one transaction: if it fails nothing has
changed, and it is run again.

From this version one text names one identity, and the upgrade makes it so.
Earlier, the actor of one account could be the login name of another, and a
token could be issued to a text that was somebody's login name; `grants`,
`review-grant`, `token-issue` and `recover-local-token` then took such a text
as the actor. Now they take it as the account that goes by it. So that no text
is two things after the upgrade, a login name that is what another account is
called on the protocol, or that tokens or grants were issued to, is given a
number as well (`ci` becomes `ci-2`), and the account signs in by that. The
accounts whose name the upgrade changed:

```sql
SELECT a.id, a.actor_id, n.name FROM alt_account_events e
  JOIN alt_accounts a ON a.id = e.account
  JOIN alt_names n ON n.account = a.id AND n.retired_at IS NULL
  WHERE e.event = 'account.migrated' AND (e.details->>'renamed')::boolean;
```

A token that was issued to the actor `local-operator`, the name the audit
keeps for the operator, is revoked by the upgrade, with a
`credential.operator_name` record; a browser account of that actor makes the
upgrade fail before it changes anything.

The addresses of accounts are digested with the email key (above). Make one
before the upgrade and name it to `migrate`, which writes it into the new
configuration:

```sh
alt-server secret email-key --output email.key
alt-server --config server.json migrate --from-schema 24 \
  --output-config server-next.json --email-key-file /absolute/path/to/email.key
```

Without `--email-key-file` the upgrade is the same and the new configuration
names no key: the instance then adds no address until `email_key_file` is
added to its configuration.

From schema 20 the transaction removes the foreign key from a ref to its
repository. The database checked it once for every ref a push created, while a
ref is only ever written under the lock of its repository's row and no
repository is removed. No row changes.

From schema 23 the transaction holds, by a unique index, that no two live pack
segments of a repository have one sequence. The segments of a repository are
read in the order of their sequences, and a delta is made of what the segments
before its own hold. An instance that was upgraded from schema 18 may have two
live segments at one sequence: that upgrade gave the segment it wrote the
sequence of the last transaction of the repository. Where a repository has
such segments, each is given a sequence of its own before the index is built:
they stay in the order they were read in, by sequence and then by id, unless
one of them is made of another that came after it, which then goes before it;
a segment that moves takes the next sequence, the segments after it move on as
far as makes room, and the repository counts its transactions up to the last
sequence given. The files of the segments are read for this. No segment is
written anew; one whose bytes its row still holds is written out to its file.
A repository whose live segments each have a sequence keeps them as they are.
One that has counted fewer transactions than the sequence of a live segment
of it, which no version of the server leaves behind, is made to have counted
to that sequence: its next publication takes the one after it.
Where the count of a repository moves, a portable export of it that was
captured before the upgrade and not yet frozen is refused by
`alt portable freeze-source` with `source changed; capture a new portable
export`: capture it again. Receipts,
audit records and outbox events are not written or changed, so a repository
may have counted a transaction that has none of them, as it does after a
change link was recorded.

From schema 22 the transaction adds two indexes, over what the manifests of
committed requests and of archived publications name: the native content route
asks them whether a published publication of records names an object no ref
leads to, which read every manifest of the repository without them. Building
them reads each committed request once; no row changes.

From schema 21 the transaction adds the moment a request ended and the moment a
credential was revoked, and three indexes. A revoked credential is given the
moment of the upgrade there. No request row is written: building the indexes
reads each once, and the table keeps its size. The statements of `migrate` are
not held to `database_statement_timeout_ms`. The running server gives the
finished requests their moment afterwards, 1000 rows in a transaction and 20
transactions every half minute, with a vacuum of the table after each round: a
committed request the moment in its receipt, a rejected or expired one the
moment the server comes to it. A request without its moment is not removed, so
nothing is removed sooner than it would have been. `health` counts the requests
still waiting as `requests_awaiting_settled_at`; it is 0 on an instance that
was created at this schema and on one where the server is done.

## Retention

The running server removes what is over, a bounded number of rows at a time:

| What | Kept |
|---|---|
| A request that was committed, rejected or expired | 30 days from that moment. For as long, a repeated request ID is answered with what became of the request; after that the same ID is a new request. A request whose publication carried task records is their history and is not removed, and neither is one a stored content segment still names |
| A request left unfinished by an epoch before a restore | until 30 days after its time to upload ran out. While it is there, asking for it answers that its outcome is unknown |
| Browser sessions, device and platform credentials, delegations, review approvals | 30 days after the session or the credential under it expired or was revoked |
| Device codes and platform logins | until they expire |
| A credential | 90 days after it expired, or 90 days after it was revoked once it has also expired, and only when no row above still names it. The row of a revoked credential that has not expired is what keeps its token refused, so it stays |
| Instance and repository audit records | not removed |

For disaster recovery, externally stop and fence the old service first. Create
a dedicated empty PostgreSQL database and a new config pointing to **absent**
byte-volume, receipt-key and email-key paths (the last where the backup has an
email key, and not named where it has none). Preserve the source installation/workspace
and deployment mode. Select a runtime generation greater than every historical
repository epoch and at least two greater than the backup's runtime generation.
Keep the service isolated from clients throughout the drill.

```sh
alt-server --config restored.json restore --input /offsite/snapshot \
  --identity /private/backup.agekey --trusted-receipt-key RECEIPT_PUBLIC_KEY_HEX \
  --maximum-bytes 1099511627776 --source-fenced
alt-server --config restored.json health
```

`--source-fenced` records an operator prerequisite; a command against a new
local database cannot fence a different machine. Restore refuses existing
volumes/keys or a nonempty database. It checks the SQL catalog and every stored
byte before activation, upgrades a schema 18 backup, raises runtime
and repository epochs, and revokes old credentials and browser sessions. It
preserves committed receipts. An old request that was unfinished at the backup
watermark remains **unknown**, even after GC; the source might have committed
it after the snapshot. Do not automatically replay it under a fresh request ID.

A restore that fails before it activates the instance takes away what it
wrote (the data directory, the receipt key, what the archive made in the
database), ends with status 1 and `restoration failed at <stage>; nothing is
left of it in the destination`, and can be run again against the same
destination. A restore that fails at the activation or after it, or that could
not take away what it wrote, reports its failed stage and an unknown outcome
(status 75), and so does one whose process was killed: keep
that isolated destination for inspection. `health` with the new config refuses
the database until activation commits. If `health` succeeds after a lost
response, inspect the retained `instance.restore` audit and verify the refs and
objects before admitting traffic. Do not overwrite the target or restore an
older snapshot over newly accepted writes. To retry after an unknown outcome,
use another empty database and new absent volume/key paths.

For a pre-browser backup or lost administrator token, the physical operator
can recover an **existing local human administrator** using a new private token
file and an expiry no more than one hour in the future:

```sh
alt-server secret token --output recovered.token
alt-server --config restored.json recover-local-token owner --secret recovered.token \
  --expires-unix-ms EXPIRY_IN_MILLISECONDS --reason 'isolated recovery'
```

This revokes that actor's old credentials and records the reason. Repeating the
same unrevoked secret and expiry is idempotent. It cannot create an actor or
activate local credentials in Cloud. Use the recovered administrator to issue
normal credentials or create the first browser account, then revoke the short
recovery token. Existing browser administrators can instead use the password
recovery command above.

Operator acceptance includes a schema 18, a schema 19, a schema 20 and a schema 21 instance, each
upgraded in place and restored from the backup taken before its upgrade,
encrypted backup verification and isolated restoration. Hosts without Docker can select an
isolated native PostgreSQL installation with
`ALT_SERVER_TEST_POSTGRES_BIN=/absolute/path/to/bin`; the existing
`scripts/with-test-postgres.sh` entrypoint then starts a private Unix-socket-only
cluster and removes only that cluster afterward.

Use [agent delegation](../../docs/task-remote.md#agent-credentials) for short,
explicit repository capabilities. Native clients register and inspect them under
`/v1/delegations`; browser Settings provides owner-only inspection and revocation.

Cloud disaster recovery uses a versioned `RecoverySpec` issued by the regional
control plane. It retains the organization, workspace, installation and public
origins, and supplies a higher generation and fresh runtime/database credentials.
The encrypted archive retains the receipt signing key and historical records.
The regional executor must stop and fence the old incarnation before invoking:

```sh
alt-server cloud-restore --spec recovery.json --directory /private/new-instance \
  --assets /opt/alt/workbench --input external-backup --identity backup.agekey \
  --source-fenced
```

The spec fixes the authenticated backup digest, trusted receipt public key and
maximum extracted size. Decryption keys stay with the operator. The target
directory must already exist with mode 0700; its database comes from
`ALT_SERVER_DATABASE` or the explicit `--database-environment` setting. This
command uses the same archive verification and restoration as `restore` above.
Cloud binding replacement, epoch advancement and credential revocation commit
atomically. Fresh account and service authority must be obtained afterward.

Repeating the same completed recovery verifies its persistent receipt and leaves
later target writes intact. An incomplete target is preserved and refused;
repetition does not overwrite it. A restored generation can only start through
`cloud-initialize` when its frozen intent and completed recovery receipt match.
The control plane's independent readiness challenge includes the backup digest,
so merely starting an empty database cannot complete recovery. Regional fencing
and readiness do not replace verification of the restored repository contents.


## Sentori connections

[Delivery associations](../../docs/change-links.md) describes reciprocal operator
pairing, current credentials, explicit install/disable, CLI and workbench flows,
and the distinction between repair requests, actual Tasks and runtime evidence.
