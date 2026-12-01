# Working in bmo-cache-warmer

These rules hold every change to this repository.

## The documents come first

- `docs/` is the canonical statement of what the service does; the code is one realisation of it.
  Before changing code, read the document covering that area: `docs/api.md` for the routes, the ping
  hook and the codes, `docs/warming.md` for the pass and the due rule, `docs/store.md` for the
  tables, their migrations and the snapshot, and `docs/PERSONAL-DATA.md` for the personal data no
  file may hold and the check that reads every file for it.
- A change that would make a document wrong or incomplete repairs the document first, stating what is
  true now, and the code is written to match. A change to the boundary repairs `docs/api.md` in the same
  commit and moves no version (`docs/api.md`, 「Versioning」).
- A document states what is true now: no change history, no rationale told through an earlier
  design, no pasted source, signature or config fragment, and no file-and-line pins.

## Boundaries

- **It runs on its own.** Building, running and testing the warmer needs no context from another
  repository: no document, policy file or setting of another service, and no checkout beside it but the
  base's transport crate, whose road a call to a service standing on this machine travels.
- **Only documented APIs.** The warmer meets another service only through a contract that service's
  documents state, and offers others only what `docs/api.md` states.
- **References run one way.** A consumer depends on the warmer, never the warmer on a consumer. A
  policy value several services share is owned by the lowest of them, and each repository holds only
  what it uses.
- **The warmer calls no unit by name.** Consumers register with it and answer its target-ping hook; the
  pings to those registered URLs are the only calls it makes, and it knows no provider, model, account
  or service of theirs, and no name of a caller stands in its code or documents. A hook standing on this
  machine is reached on the road the base's transport gives its URL. Anything that differs per consumer
  or per kind of target is stated in the consumer's registration, never in a table here.
- **It is an upstream.** A harness can take it as its first entry point through its MCP server, with no
  other unit running; its API names nothing only one caller uses. It publishes its client and its
  harness plugin from this repository, both built on the one OpenAPI document `docs/openapi.json`.
- **The schedule rule is this repository's.** The due rule and the plan are the crate
  `bmo-cache-warmer-schedule` in `schedule/`, which has no dependency of any kind so that another
  repository may take it alone; the service re-exports it as its `schedule` module. The dependency
  check in `tests/` holds that it has none.
- **Dependencies:** crates from the registry pinned in the manifest, and among other repositories only
  the base library `bmo-app-transport`, whose road reaches a same-host service by its socket: nothing
  else by path out of the repository and nothing by git. The dependency check in `tests/` holds this.
- **No lookup table standing in for polymorphism.** A value that differs per member belongs to that
  member.
- **No hand-written parser for a general format.** TOML, JSON, command lines and their kin are read by
  a maintained library.

## Language

- Everything in this repository is English: code, comments, strings, tests, documents, commit messages
  and branch names. No Korean in code or tests; the Hangul check in `tests/` and the testbed's
  `korean` check hold this.
- What the service answers is an English sentence for a person, or a status and a kebab-case code for
  a machine. Words a person reads in another language are the web console's language packs.
- No personal data: no user names, home directories, machine names or names of any agent. Names the
  service needs at runtime come from its deployment's environment or arguments, never from the code.
  The testbed's `personal-data` check holds this over every tracked file, and `docs/PERSONAL-DATA.md` states
  the rule and the values it allows.

## Layout

- One Cargo workspace at the root, made of the service package at the root and the schedule crate in
  `schedule/`, each member inheriting the workspace's one placeholder version; no other build tool's manifest, and
  no directory named after its parent. The layout check in `tests/` holds these.
- Each package's tests live in its own `tests/`, never beside the code they test.

## The stages of a change

1. **Writing:** the only check is `cargo check --workspace --all-targets`.
2. **Review:** read the whole diff against the document governing it, then `cargo fmt --all --check`
   and `cargo clippy --workspace --all-targets -- -D warnings`.
3. **Verification:** the test targets touched, then `cargo test --workspace` once, output written to a
   file and the file read.

A change is not done before stage 3 has passed.
