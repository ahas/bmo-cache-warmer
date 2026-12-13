# Boundary API

Every interface by which cache-warmer meets anything outside its own process: the HTTP routes it
serves, the event stream, the target-ping hook a consumer serves, the client, the schedule crate and
the harness plugin it publishes, and the commands of its one binary. Other services match against
this document and `docs/openapi.json`; the code is one realisation of them. How a pass runs and when
a target is due is `docs/warming.md`; what the store keeps is `docs/store.md`.

The warmer is a keepalive scheduler and nothing else. It knows no provider, no model, no account and
no caller. A consumer registers what to keep warm and on which clock, tells it each time a target is
used, and serves the hook the warmer posts to when a target is due; the warmer decides when to ask,
holds the switches and keeps the record of every ping. It calls two things only: the URLs consumers
registered, with its pings, and the account service where the settings name one (「Access」).

## Versioning

The version is the set's (bmo-chat's `docs/conventions.md`, 「Versions」): a release tags the commit
`v<version>` and makes no commit, and a build reads its version off the tag, which the testbed hands it as
`BMO_VERSION`. The health route, the MCP server and the command's `--version` answer it. The workspace's
version in the root `Cargo.toml`, which every member package inherits, and the OpenAPI document's
`info.version` are a placeholder that never moves. This document and `docs/openapi.json` change in the same
commit as the boundary they state, and no change moves a version.

- **Toward the next release,** a change to a contract an existing caller reads counts as a major step, an
  addition as a minor one, anything else as a patch.

## The contract

- **`docs/openapi.json` is the contract,** an OpenAPI 3.1 document written from the service's own
  types. A test fails where the committed document differs from what the code writes; the example
  `openapi` prints it again (`cargo run --example openapi`).
- **Its `x-tools` are the MCP server's tools,** each naming the route it calls; `x-harness` names the
  plugin, the command that starts its MCP server and what a harness does first with it; `x-events`
  lists the event kinds; `webhooks` states the target-ping hook.

## Wire format

- **Bodies are JSON with camelCase keys.** Times are one integer of epoch milliseconds and end in `At`;
  spans are milliseconds and end in `Ms`; counts end in `Count`. A field marked `?` may be absent or
  null.
- **Every route takes the bearer token,** `/health` included: `Authorization: Bearer <token>`. A
  request without it, or with another, is refused 401 `unauthorized`; where the settings name an account
  service (「The settings file」), another bearer is taken as the key of a unit (「Access」).
- **A name** (a consumer, a target, a subject, a group) in a path or a body is a non-empty UTF-8 string
  of at most 256 bytes, percent-encoded in a path, compared byte for byte. A target, a subject and a
  group belong to one consumer: the same name under two consumers is two things.
- **Each member also has an `id`,** a signed 64-bit integer the store gives it, which only grows. A
  path names a member by its names; a list pages by the ids.
- **A list is a page,** `{"items": [...], "more": boolean}`, in id order. `after` is the id of the last
  item read, and the page starts past it, at the first item where absent; `limit` is 1 to 1000, 100
  where absent. `more` says whether anything stands past the last item.
- **A kind word** is kebab-case: lower-case ASCII letters, digits and hyphens, beginning with a
  letter, at most 64 bytes.
- **A PATCH body is a JSON merge patch:** a field left out stays as it is, and a field given `null`
  returns to its unset state.
- **A refusal** is a status and a body of two keys: `code`, a kebab-case word listed under
  「Codes」, and `error`, one English sentence saying what was wrong. A caller matches on `code`,
  never on `error`.

## The things it holds

- **A consumer** is whatever has targets warmed: known by its name and the URL of its target-ping hook.
- **A target** is one cache prefix the consumer wants kept warm. The consumer names it and declares its
  clocks.
- **A subject** is what a switch turns on and off. Each target names its subject, its own name where it
  names none; several targets may share one. A subject exists once a target names it or a switch or
  pause is set on it.
- **A group** is a set of targets of which only so many are pinged in one pass. A target names the one
  group it is in, if any.
- **The round** is the one switch over every target at once, and the interval the pass comes round at.
- **The record** of a target is its last use, its last warmed ping, its last failed attempt, and its
  last attempt with its outcome.

## Routes

### GET `/health`

Answers 200 with `ready` (bool, true once the store reads), `reason` (string, null when ready: why
not) and `version`.

### GET `/events`

The service's one event stream (「Events」).

### GET `/consumers`

A page of consumers. Each:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | int | |
| `name` | string | |
| `url` | string | the absolute `http` URL its target-ping hook is served at |
| `createdAt` | int | when it was first registered |

### PUT `/consumers/{consumerName}`

Registers a consumer or moves its hook. Body: `url`, an absolute `http` URL; consumers are services on
the same host, so the warmer speaks plain HTTP only. Answers 201 with the consumer when it is new, 200
when it stood. 422 `invalid-url` when the URL does not parse or is not `http`.

### PUT `/consumers/{consumerName}/groups/{groupName}`

Declares a group or changes its limit. Body: `limit`, how many of the group's targets one pass may
ping, 0 or more. Answers 201 or 200 with the group:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | int | |
| `consumerName`, `name` | string | |
| `limit` | int | |
| `targetNames` | string[] | the targets that name it, by name |

A target joins a group by naming it in its own registration; the group lists them. A target in no group
is held by no group's limit. 404 `not-found` when the consumer is not registered.

### DELETE `/consumers/{consumerName}/groups/{groupName}`

Retires a group. 204. 404 `not-found`; 409 `conflict` while a target names it.

### GET `/targets`

A page of every target. Query `consumerName` and `subjectName` narrow it. Each:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | int | |
| `consumerName`, `name` | string | |
| `kind?`, `label?` | string | as registered |
| `subjectName` | string | as registered, or the target's own name |
| `rank` | int | its place in the pass: lower goes first |
| `groupName?` | string | as registered |
| `ttlMs`, `idleMs`, `marginMs` | int | its clocks as registered, or as the policy filled them in |
| `pingBoundMs?` | int | as registered |
| `warmByDefault` | bool | as registered, or the policy's default |
| `failureTouches`, `honoursIdleOverride` | bool | as registered |
| `on` | bool | whether it warms now: its subject's switch where set, else `warmByDefault` |
| `pausedUntil?` | int | when its subject's pause ends, while one stands |
| `usedAt?` | int | the record's last use |
| `warmedAt?` | int | when its last warmed answer arrived |
| `failedAt?` | int | when its last failed attempt ended, whatever came after it |
| `lastAttempt?` | object | `at`, `outcome`, `code?`, `reason?` of its last attempt |
| `nextPingAt?` | int | when it is next due by its own clocks; the moment of the answer when it was never touched; null when it is off, paused, past its lifetime until it is used again, or when its lifetime less its margin leaves no room for its idle stretch |

`nextPingAt` reads the target alone: a group's limit and the round may still pass it over.

### PUT `/consumers/{consumerName}/targets/{targetName}`

Registers a target or restates one. Restating changes what the registration declares and keeps the
record and the subject's switches; the clocks the next judgement reads are the restated ones.

| Field | Type | Meaning |
| --- | --- | --- |
| `ttlMs` | int | how long the provider keeps the prefix after its last touch, 0 or more |
| `idleMs?` | int | how long it may stand idle before a ping is due, above 0; the policy's share of its usable lifetime when absent; required where `ttlMs` less `marginMs` leaves none |
| `marginMs?` | int | taken off `ttlMs` before judging, 0 or more; 0 when absent |
| `pingBoundMs?` | int | a stretch the consumer keeps for its own reading of a ping, above 0, handed back in each ping as `boundMs`; the warmer bounds nothing by it |
| `subjectName?` | string | the subject it is switched by; the target's own name when absent |
| `groupName?` | string | the group it is in |
| `rank?` | int | its place in the pass; 0 when absent |
| `kind?` | string | the consumer's kind word for what this is; handed back in each ping |
| `label?` | string | a line a screen shows; the consumer's wording |
| `warmByDefault?` | bool | whether it warms while its subject's switch is unset; the policy's default when absent |
| `failureTouches?` | bool | whether a failed attempt counts as a touch; false when absent |
| `honoursIdleOverride?` | bool | whether a pass run with an idle override applies it here; true when absent |
| `usedAt?` | int | when it was last used, where the consumer knows; taken only where later than the record's |

Answers 201 on a new target, 200 on a restated one, with the target as listed. 404 `not-found` when
the consumer is not registered; 422 `unknown-group` when `groupName` names no group of the consumer;
422 `invalid-clock` when a clock is out of its range, or when `idleMs` is left out and `ttlMs` less
`marginMs` leaves nothing to take a share of; 422 `invalid-kind` when `kind` is not a kind word. A
lifetime no larger than its margin is accepted where `idleMs` is given: such a target is never due.

### DELETE `/consumers/{consumerName}/targets/{targetName}`

Retires a target and its record. 204. 404 `not-found`. A subject left with no target keeps its
switches.

### POST `/consumers/{consumerName}/targets/{targetName}/uses`

Records that the target's prefix was used. The body may be left out.

| Field | Type | Meaning |
| --- | --- | --- |
| `at?` | int | when the prefix was last written; the moment the report arrives when absent |
| `startedAt?` | int | when the work that used it began; `at` when absent |

The record's last use moves to `at` where that is later than it. A pause on the target's subject set
before `startedAt` is lifted; one set after it stands, so work already running when the pause was set
does not undo it. Answers 201 with the use: `consumerName`, `targetName`, `at`, `startedAt`. 404
`not-found`.

### GET `/consumers/{consumerName}/subjects`

A page of the consumer's subjects. Each:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | int | |
| `consumerName`, `name` | string | |
| `on?` | bool | its switch: true or false where set, null while unset |
| `pausedAt?`, `pausedUntil?` | int | when its pause was set and when it ends, while one stands |
| `targetCount` | int | how many targets name it |

404 `not-found` when the consumer is not registered.

### PATCH `/consumers/{consumerName}/subjects/{subjectName}`

Throws a subject's switch or sets its pause, as a merge patch:

| Field | Type | Meaning |
| --- | --- | --- |
| `on?` | bool | true or false throws the switch; null returns every target of the subject to its registration's default |
| `pausedUntil?` | int | pauses the subject from now until then, moving a pause already standing; null lifts the pause |

Answers 200 with the subject. A subject not yet named by any target is made, so a subject can be
switched before its first target is registered. 404 `not-found` when the consumer is not registered;
422 `invalid-clock` for a `pausedUntil` not after now.

Turning a subject off leaves its targets' records where they stood; turning it back on judges them
from those records.

### GET `/round`

Answers 200 with the round:

| Field | Type | Meaning |
| --- | --- | --- |
| `intervalMs` | int | how often a pass comes round: the one set, or the policy's tick while none is |
| `nextAt` | int | when the next pass of the ticker is due |
| `running` | bool | false while every warming is stopped at once |

### PATCH `/round`

Changes the round, as a merge patch: `intervalMs?` (above 0; null returns it to the policy's tick)
and `running?`. Answers 200 with the round. A new interval moves the next pass to the last pass's
time plus the new interval, or now where that has passed. A pass already running sees `running`
before its next ping. 422 `invalid-clock` for an interval not above 0.

### POST `/passes`

Runs one pass now, beside any pass already running, and answers once it ends: once every consumer
line it claimed has come back, however long their hooks take (`docs/warming.md`, 「The pass」). A stop
ends each line after the ping it has out, within the drain deadline (「The service」). The body may be
left out: `idleOverrideMs?`, used instead of `idleMs` for every target that honours it, above 0; a
pass with none, and a target that does not honour it, go by the target's own `idleMs`.
Answers 201 with the pass:

| Field | Type | Meaning |
| --- | --- | --- |
| `at` | int | when it ended |
| `pingedCount` | int | how many pings went |
| `stopped` | bool | whether it found the round stopped or the service stopping, at its start or before one of its pings, so what remained was not pinged |
| `attempts` | object[] | one per ping, each consumer's in the order they went, the consumers in the order of their first target in the pass: `consumerName`, `targetName`, `at`, `outcome`, `code?`, `reason?` |

422 `invalid-clock` for an override not above 0.

## Events

`GET /events` is the one stream, as server-sent events. Each event's SSE `event` is its kind, its
`id` the event's number, and its `data` `{"id", "kind", "at", "data"}`, the inner `data` being the
member as a route answers it.

| Kind | When | `data` |
| --- | --- | --- |
| `target.changed` | a target is registered or restated, a use is recorded, a ping's attempt is recorded | the target |
| `target.deleted` | a target is retired | its `id`, `consumerName` and `name` |
| `subject.changed` | a subject's switch or pause is set, or a use lifts its pause | the subject |
| `round.changed` | the round is changed | the round |
| `pass.created` | a pass ends, the ticker's or one asked for | the pass |

- **A reader resumes** with `Last-Event-ID` or `after`, the number of the last event read, and
  narrows with `kinds`, a comma-separated list, every kind where absent. The stream sends what stands past the cursor, then
  each event as it is published, and a comment line every fifteen seconds. A reader that gives no
  cursor reads from the start of the window.
- **The stream ends when the service stops,** so an open stream never holds the stop back. The events
  published while the service drains are kept like any other, and a reader that resumes with its
  cursor once the service is back reads them.
- **The window:** events are kept for the policy's `event_days`. A resume from before the window is
  refused 410 `gone`, and the reader reads the collections again.
- **A page:** a request asking `Accept: application/json` is answered a page of events past `after`,
  by `limit`, for a caller that polls.

## The target-ping hook

The one contract the warmer consumes, stated under `webhooks` as `target-ping`. To warm a target, the
warmer posts to its consumer's `url` directly, through no proxy, and follows no redirect:

| Field | Type | Meaning |
| --- | --- | --- |
| `consumerName`, `targetName` | string | |
| `subjectName` | string | as registered |
| `kind?` | string | as registered |
| `dueAt` | int | when the target fell due |
| `boundMs?` | int | the target's `pingBoundMs`, where it registered one |

A ping carries the warmer's key as its bearer where the settings name an account service (「Access」).

The warmer waits for the answer however long the consumer takes: no clock ends a ping. The consumer
does the warming, puts the ping on the line the target's work runs on, and answers 204 when the
prefix was read and written again, or 200 with:

| Field | Type | Meaning |
| --- | --- | --- |
| `outcome` | string | `warmed`, `busy`, `skipped` or `failed` |
| `code?` | string | for `skipped`, required: a kind word saying why; for `failed`, optional |
| `reason?` | string | for `failed`, required: an English sentence |

- **`warmed`,** or 204: the prefix was read and written again. The record's last warmed time becomes
  the moment the answer arrived; this is the only answer that restarts the target's clock.
- **`busy`:** work was running on the target, which keeps the prefix warm itself, so no ping went.
- **`skipped`:** the consumer chose not to ping now. The `code` is the consumer's own word; the warmer
  stores it unread.
- **`failed`:** a ping went and did not warm. The reason is cut to the policy's length, counted in
  UTF-16 units.

Busy and skipped answers move nothing but the last attempt. A failed one moves the target's touch
only where it registered `failureTouches` (`docs/warming.md`).

When the hook cannot be reached, breaks off before its answer, answers another status, or answers a
body that does not read as above, the warmer records `failed` with one of these codes and an English
reason of its own:

| Code | Meaning |
| --- | --- |
| `hook-unreachable` | the hook URL could not be connected to, or the request broke off before an answer came, the hook's host gone included |
| `hook-status` | the hook answered a status other than 200 or 204, a redirect included |
| `hook-answer` | the hook's body did not read as an answer, or a skipped answer carried no kind word as its code, or a failed one no reason |

## The holder line

The warmer tells every agent when to reach for it in one line of their brains, the `cache-warmer` holder's one lesson
in `deploy/brain-holder.toml`: a long prompt prefix to keep warm is registered as a target and each use recorded;
how each tool is called is the `bmo-cache-warmer` skill's, which the agency's tool brief hands with the first call.
Every deployment declares the line with the brain's `holder declare` once the service is up, and the removal
withdraws it with `holder withdraw` (the brain's `docs/boundary-api.md`, 「Declarations and holders」); a machine with
no brain passes both.

## Access

- **A unit calls under its key.** Where the settings name an account service, a bearer that is not the token is
  the key of a unit, and the account service says whether that unit holds the relation the route asks: `viewer`
  for a read and `editor` for any other method, on the consumer the path or the query names, or on the kind as
  a whole where it names none. The objects are `cache-warmer/consumer:*`, `cache-warmer/round:*`,
  `cache-warmer/pass:*`, `cache-warmer/event:*`, `cache-warmer/health:root` and `cache-warmer/registry:*`.
  A key the service does not know, or whose unit holds no such relation, is refused 403 `forbidden`; where the
  service does not answer nothing is let in, 503 `not-ready`.
- **A unit holding `editor` on `cache-warmer/registry:*` registers consumers.** Where `PUT /consumers/{name}`
  names a consumer that does not stand, such a unit is let in and written as the owner of
  `cache-warmer/consumer:{name}`, which holds every relation on it from then on. A consumer already standing is
  changed only by a unit holding `editor` on it.
- **The warmer's design is `relations.toml`** at the repository root, which the binary carries. It declares the
  file to the account service under its own key, `env/identity/cache-warmer.token` of the platform's data root,
  as it starts, asking again until the service answers; a refusal is said once.
- **The MCP server's key.** `bmo-cache-warmer mcp`, run by a harness, asks under agency's key
  (`env/identity/agency.token` of the platform's data root), and once more under the client's token where the
  service refuses the key 401 or 403; with no key it asks under the token alone.
- **A ping carries the warmer's key** as its bearer, beside the token a hook's URL may carry, so the hook can ask
  the account service that the call is the warmer's. A hook is therefore a unit the deployment trusts with it:
  only a unit holding `editor` on the consumer sets its URL.

## Codes

| Code | Status | Meaning |
| --- | --- | --- |
| `bad-request` | 400 | the body, the query or a name in the path is not the shape the route takes |
| `unauthorized` | 401 | the bearer token is missing or wrong |
| `forbidden` | 403 | the key is no unit's the account service knows, or its unit holds no relation to the route |
| `no-route` | 404 | no route answers this method and path |
| `not-found` | 404 | nothing stands at the names the path gives |
| `conflict` | 409 | a target still names the group |
| `gone` | 410 | the events past the cursor asked for are no longer kept |
| `invalid-url` | 422 | the hook URL does not parse or is not `http` |
| `invalid-clock` | 422 | a span or a time is out of its range |
| `invalid-kind` | 422 | the kind is not a kind word |
| `unknown-group` | 422 | the registration names no group of the consumer |
| `failed` | 500 | the store could not be read or written |
| `not-ready` | 503 | the account service did not answer, so a key could not be checked |

## The client

The module `client` of the package is the service's client: one method for each route, sending and
reading the bodies `docs/openapi.json` states, a refusal read back as its status, code and sentence.
It carries the contract and no caller's policy. It is built with the address and the token, and
reaches the service through no proxy. A call waits for its answer however long the service takes, a
pass asked for included; it ends short of one only where the connection is refused or breaks.

## The schedule crate

The crate `bmo-cache-warmer-schedule`, in `schedule/`, is the schedule rule as a library of its own:
when a target is due, in what order a pass pings its targets, the switches as values and the reason
cut (`docs/warming.md`). It has no dependency of any kind, reads no clock, store or policy, and judges
only from what it is handed, `now` included. A consumer that takes it builds the rule alone, so none
of the service's dependencies or their features reaches that consumer's build. The service package
depends on it and re-exports it as `schedule`, so `bmo_cache_warmer::schedule` names the same items.

## The harness plugin

The plugin `bmo-cache-warmer`: the MCP server `bmo-cache-warmer mcp` starts on standard input and
output, and the skill `plugin/skills/bmo-cache-warmer/SKILL.md`, which tells a harness how to use
it.

- **Its tools** are `warmer_consumers`, `warmer_targets`, `warmer_target_put`, `warmer_target_used`,
  `warmer_subjects` and `warmer_round`, each a thin call of one route through the client. Each input
  takes the route's path names, query and body as one object; each output is the route's answer.
- **A refusal is a tool error** whose text is JSON: `status`, `code` and `error` as the service
  answered them, `code` `bad-request` for arguments that are not the tool's shape, and `error` alone
  where the service could not be reached.

## The binary

`bmo-cache-warmer` with no subcommand is the service. Each setting is given as an argument or, where
the argument is absent, in the environment, or, where neither names it, in the settings file
(「The settings file」).

| Command | Argument | Environment | Meaning |
| --- | --- | --- | --- |
| the service, `mcp`, `health` | `--settings` | `CACHE_WARMER_SETTINGS` | the settings file; `settings.toml` in the folder above the one holding the binary when absent |
| the service | `--listen` | `CACHE_WARMER_LISTEN` | the IP address and port to listen on, on loopback; the settings' `listen` when absent |
| the service | `--store` | `CACHE_WARMER_STORE` | the path of the store's SQLite file (`docs/store.md`), created where missing; the settings' `store` when absent |
| the service | `--token-file` | `CACHE_WARMER_TOKEN_FILE` | the file holding the bearer token every route takes; the settings' `token_file` when absent |
| `mcp`, `health` | `--address` | `CACHE_WARMER_ADDRESS` | the service's address; `http://` and the settings' `listen` when absent |
| `mcp`, `health` | `--token` | `CACHE_WARMER_TOKEN` | the bearer token itself |
| `mcp`, `health` | `--token-file` | `CACHE_WARMER_TOKEN_FILE` | the file holding the token, where no token is given; the settings' `token_file` when absent |
| `snapshot` | `--store` | `CACHE_WARMER_STORE` | the store's SQLite file to copy |
| `snapshot` | `--into` | `BMO_BACKUP_SNAPSHOT_DIR` | the directory the copy and its manifest are written into, made where missing |
| `verify` | `--from` | `BMO_BACKUP_SNAPSHOT_DIR` | the directory holding a snapshot to check |

### The settings file

The settings file is TOML with six keys, each optional: `listen`, the IP address and port the
service listens on and `mcp` and `health` reach it at; `store`, the store's SQLite file;
`token_file`, the file holding the bearer token; `account_url`, the account service's address, which the
service declares its relations to and asks whom a key belongs to, none where absent; `account_token_file`,
the file holding the token it asks the account service with, required where `account_url` is set; and
`platform_data_root`, the platform's data root whose `env/identity` folder holds the service's key,
`BMO_DATA_DIR` where absent. A path is read as it is written. A key it does not
name refuses the file. The service, `mcp` and `health` read the same file, so a command reaches the
service at the address the service was told to listen on, with the token it was told to take.

- **A file `--settings` or `CACHE_WARMER_SETTINGS` names must read,** or the command stops with a
  sentence saying why.
- **The file beside the release is read only where it stands:** `settings.toml` in the folder above
  the binary's own, the binary's path read with every link resolved, so the binary linked under
  another name reads its release's settings too. Where it stands nowhere, every setting comes from the
  arguments and the environment alone.

### The service

None of its settings has a default. A setting missing or not read, an address not on loopback, a
token file that does not read or holds nothing, a store that does not open or a port that cannot be
bound stops the service before it serves anything, with an English sentence on standard error and a
non-zero exit. Once the store is open and the port bound, the routes are served and the ticker starts
(`docs/warming.md`, 「The pass」).

The service stops on SIGTERM or SIGINT by draining, and exits 0 once the drain ends:

- **It takes nothing new.** The port closes, so a new connection is refused, and a connection that
  stands idle is closed. The ticker starts no further pass, and every running pass ends each of its
  lines before that line's next ping, as it does on a stopped round (`docs/warming.md`, 「The pass」).
- **What is in flight finishes.** A call already received is answered, a ping already posted is waited
  for and recorded, and each running pass then records its end. The event stream ends at once
  (「Events」).
- **Within the policy's drain deadline** (`drain_seconds`, `docs/warming.md`, 「The policy」), counted
  from the signal, or until a second SIGTERM or SIGINT, which cuts the drain at once. What has not
  finished by then is cut as the process exits: a caller's call breaks off, and a ping still out is
  never recorded, so its target is judged again by the first pass after the service is back. The
  service says on standard error when the stop begins and, where the drain was cut, that it was.

### `mcp` and `health`

- **`mcp`** serves the harness plugin's MCP server on standard input and output until its input ends.
- **`health`** asks `GET /health` and exits 0 when the service answers ready, with one English sentence
  on standard output; anything else exits 1 with a sentence on standard error saying what it found.
- **Neither starts without an address and a token:** no address given and no `listen` in the
  settings, neither `--token` nor `--token-file` given and no `token_file` in the settings, or a token
  file that does not read or holds nothing, is refused with a sentence and a non-zero exit.

### `snapshot` and `verify`

What a snapshot holds and how it is judged is `docs/store.md`, 「The snapshot」.

- **Each exits 0 when it has done what it says,** with one English sentence on standard output.
- **Anything else exits non-zero** with an English sentence on standard error saying what failed: a
  store that does not open or is not a migrated store, a directory already holding a snapshot, a
  copy that cannot be written; for `verify`, a missing or unreadable manifest, a missing copy, or a
  copy that does not hold to its manifest. A setting missing or not read is refused with the command
  line's usage and exit code 2.
- **Neither serves nor warms, and neither changes the store:** `snapshot` opens it without creating it
  or moving its shape, and `verify` opens the copy read-only.

## The deployed service

- **Its settings are the file `settings.toml` in its data root,** which each release links as its own
  `settings.toml` (「The settings file」), so the unit, `health` and `mcp` read one address, one store and
  one token file. An install writes the file with the port it chose for the warmer, the store and the
  token file in the data root, and writes the same port into each caller's settings. A deployment that
  finds no settings file in the data root writes one naming `127.0.0.1:9023`, the warmer's preferred
  port, and that store and token file. Its `account-settings` step then appends `account_url`,
  `account_token_file` and `platform_data_root` where the file lacks them, from `env/web.env` and
  `env/web.token` of the platform's data root; no key that stands is changed.
- **It runs as the user unit `bmo-cache-warmer.service`,** the repository's one service, from the
  release binary in its deploy tree under `~/.local/share/bmo-cache-warmer`. A deployment links the
  binary into the folder holding `bmo`, so `bmo-cache-warmer mcp` starts by its name.
- **Its store is `warmer.sqlite` in its own data root,** `~/.local/share/bmo-cache-warmer/data`, inside
  no checkout and no release, so a release leaves it alone. The unit makes the folder where it is
  missing, and the backup reads the store there.
- **Its bearer token is the file `token` in the data root.** A deployment makes it once where none
  stands and keeps it across deployments; a caller is given the same token through its own settings.
  A token it makes is `sk-bmo-` followed by 64 random hex digits, so a secret scan finds it by its
  prefix; a token made without the prefix keeps working, since the token is compared whole.
- **The token is rotated by hand,** since a deployment of the live commit lays nothing down and so makes
  none, and the testbed verbs run no single deployment step:
  1. Make a new one as the `make-token` step of `testbed.toml` does, removing the old file only once
     64 random hex digits were read:
     `hex="$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')" && [ "${#hex}" -eq 64 ] && rm ~/.local/share/bmo-cache-warmer/data/token && (umask 077 && printf 'sk-bmo-%s' "$hex" > ~/.local/share/bmo-cache-warmer/data/token)`.
  2. Restart the unit: `systemctl --user restart bmo-cache-warmer.service`.
  3. Give the copy the install wrote the new value: the `CACHE_WARMER_TOKEN` line of the line file
     `install.toml` declares, under the install's data root. `bmo install --rotate` does not reach it, as it
     rotates declared tokens alone, so the line is set by hand.
  4. Restart the unit reading that file.
- **A deployment takes a backup before anything changes,** into
  `~/.local/share/bmo-cache-warmer/backups`, outside the data root. The backup holds a consistent
  snapshot of the store, taken by the live release binary's `snapshot` and held to its manifest by
  that binary's `verify`, beside the rest of the data root packed as it stands. The store file and the
  journal files SQLite keeps beside it are left out of that pack, since a copy read while the service
  writes could be torn; the snapshot is the store's copy in the backup. A deployment that finds no
  release binary, as the first does, takes no snapshot, and its backup passes only while no store
  stands either. Putting a snapshot back is `docs/store.md`, 「Putting a snapshot back」.
- **A deployment waits on the binary's `health`** answering ready before it watches the service stay
  up. systemd supervises the unit.
- **A stop waits for the drain.** systemd sends one SIGTERM and waits with no clock of its own for
  the service to end, which the service's drain deadline bounds (「The service」); it never escalates
  to a kill.

The unit in `deploy/systemd/`, the testbed declaration's `[deploy]` table and the install declaration
state these. Tests in `tests/` hold the unit and the health to the release's settings and no address of
their own, the deployment's settings and the install's to one store and token file, the health to the
address its settings name, and the backup to the unit's binary and the settings' store.

## What stays the consumer's

Anything that differs per consumer or per kind of target is stated in the consumer's registration or
answered through its hook, never held here:

- **Which targets exist,** their clocks, their ranks, their groups and which warm by default.
- **Providers and accounts.** A ping on a provider or an account the consumer will not use now
  answers `skipped`.
- **Locks.** The consumer takes whatever lock keeps a ping off running work, without waiting, and
  answers `busy` when it is held.
- **What a ping says and where it goes.** The prompt, the line it goes into and the login it goes out
  on are the consumer's; the warmer only asks.
- **An expired record.** A target past its lifetime is never due; the consumer forgets its own record
  and retires the target when it reads the record expired.
- **Wording.** Every line a person reads about a target is the reading screen's; the warmer holds only
  the consumer's `label` and codes.
- **Cache lifetimes and alerts.** What a provider publishes is the consumer's declaration; watching
  cache reads is not the warmer's.
