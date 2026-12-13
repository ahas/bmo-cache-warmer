---
name: bmo-cache-warmer
description: How the bmo-cache-warmer tools keep a long prompt prefix's provider cache warm between requests: register the prefix as a target, record each use, and read when it is pinged next and what is switched on.
---

# bmo-cache-warmer

A provider keeps a prompt prefix cached for a while after its last read or write and then drops it. The cache
warmer is a keepalive scheduler: whoever owns a prefix registers it as a **target** under a **consumer** name,
records each use, and serves a hook at the URL the consumer registered; before the cache runs out, the warmer
posts a `target-ping` to that hook, and the consumer sends one cheap request on the prefix to keep it warm. The
warmer knows no provider and sends nothing itself: it only decides when to ask.

## What to do first

1. `warmer_consumers`: the consumers registered, each with the `url` its hook is served at. A target is
   registered under one of them; registering a consumer is its own service's work, through the service's API.
2. `warmer_target_put` with `consumerName`, `targetName` and `ttlMs`, the provider's cache lifetime for the
   prefix in milliseconds. Leave the rest out unless you know better: `idleMs` (how long it may stand idle
   before a ping) defaults to a share of the lifetime, `subjectName` to the target's own name. Give
   `warmByDefault: true` where the target should warm without a switch being thrown first; the warmer's
   default is off. Restating a target keeps its record.
3. `warmer_target_used` after each request that read or wrote the prefix, with `consumerName` and
   `targetName`. `at` (when the prefix was last written) and `startedAt` (when the work began) default to now.
   A use moves the target's clock, so the warmer does not ping a prefix that is in use.
4. `warmer_targets` to see each target's `nextPingAt`, whether it is `on`, and its `lastAttempt`; narrow it with
   `consumerName` or `subjectName`. `nextPingAt` is null while the target is off, paused, or past its lifetime
   until it is used again.

## Reading the switches

- `warmer_subjects` with `consumerName`: each subject's switch `on` (true, false, or null while unset), and its
  pause, `pausedUntil`, while one stands. A subject groups the targets switched together.
- `warmer_round`: the round's `intervalMs`, when the next pass runs (`nextAt`), and whether it is `running` at
  all. While it is not running, nothing is pinged.

Switching a subject, pausing it, and changing the round are the service's routes, not tools; a person's
screen or the consumer's own service makes those changes.

## Lists

A list answers `{"items": [...], "more": boolean}` in id order. Ask the next page with `after` set to the last
item's `id`; `limit` is 1 to 1000, 100 where absent.

## Refusals

A tool error's text is JSON with `status`, `code` and `error`, the service's English sentence. Match on
`code`:

| Code | What to do |
|---|---|
| `not-found` | No consumer or target has those names. List them again with `warmer_consumers` or `warmer_targets`. |
| `bad-request` | The arguments are not the tool's shape, or a name is empty or over 256 bytes. Fix what the sentence names and call again. |
| `invalid-clock` | `ttlMs` or `marginMs` is below 0, or `idleMs` or `pingBoundMs` is not above 0. Fix the value and call again. |
| `invalid-kind` | `kind` is not a kebab-case word. Fix it and call again. |
| `unknown-group` | `groupName` names no group of the consumer. Leave it out, or use a group the consumer's own service registered. |
| `unauthorized` or `forbidden` | Neither the server's key nor its token is taken. Report the sentence; do not retry. |
| no `code` | The service could not be reached. Report the sentence; do not retry in a loop. |

The routes behind each tool are stated in `docs/api.md` and `docs/openapi.json`, whose `x-tools` lists every
tool's input and output; when a target is due is `docs/warming.md`.
