# CLI output contract v1

`--json` suppresses prompts, colors and progress bars. Successful finite commands
write one JSON line to stdout: `{"v":1,"data":...}`. Runtime errors write
`{"v":1,"error":{"message":"..."}}` to stderr and exit 1. Argument errors use
clap's diagnostics and exit 2; `--help` and `--version` use their conventional text
output. Seeding with `--verbose` or `-v` emits browser samples on stderr as
`{"v":1,"event":{"type":"webrtc","stats":{...}}}`. A verbose detached worker
includes a `webrtc` array in verbose status results only. See
[browser statistics](network-testing.md#browser-upload-statistics).
Other commands with `-v` and all commands with `-vv` may emit tracing text on stderr.

Search, list, remove and source management commands return arrays. Info and get
return objects. `source keygen` returns the public key and key file path. `source publish` returns a signed catalog pointer. With `--serve`, the pointer is emitted
before the serving events. `source add --sync` saves the key before it tries to
sync. Retry a failed sync with `tornad --source ALIAS sync`. Network sync returns `{"synced":true}` only if all requested sources
succeeded. Offline sync returns the accepted pointer. Failed multi-source sync may
have successfully refreshed other sources; per-source events describe this.

Search/info records contain `source`, `id` and `entry`. Entry has `manifest`,
`providers`, `published`. Get/list/remove records contain `id`, `manifest`, `path`,
`managed`. Source records contain `name`, `public_key`, `enabled`, `priority`.
All raw hashes and keys use lowercase hex without a `tornad:` prefix.

Long operations emit JSON lines to stderr:
`{"v":1,"event":{"type":"started","name":"weights.gguf","size":123}}`.
File event types: `started` (`name`, `size`), `progress` (`name`, absolute `bytes`),
`cached` (`name`), and `finished` (`name`). Up to four files overlap; consumers must
key progress by `name`. Events are ordered per file and bytes never decrease.
`finished` denotes verified transfer completion, before atomic install publication.
Other event types: `synced` (`source`, `seq`), `published` (`name`, `id`, `url`, `created`),
`serving` (`id`, JSON-encoded `address` string), and `warning` (`message`). Foreground seed is a stream ending on SIGINT/SIGTERM; it has no final
result object. Use its serving address with `get --from` for direct connections.

Installed objects include `files` only when a part of the model is installed: the paths
that are, in manifest order. `manifest` always describes the whole model.

Installed objects include an optional `shared` boolean. Missing means a legacy
record excluded from automatic sharing. This field records eligibility, even
while paused. `get` starts sharing after installation by default. A worker
startup failure emits a warning and leaves the installed result intact.
Explicit `--seed` or `--discoverable` requests instead return an error on
startup failure. `--no-seed` saves `shared: false` for this content ID.
`seed --background`, `seed --status` and `seed --stop` return one status object.
A stopped result includes `state: "stopped"` and `auto_seed`, which is false
when sharing is paused for this home. Running states are `starting`,
`sharing` and `paused` with `pid`, `local_only` and `discoverable`.
Only `sharing` includes the public `endpoint` ID. It also includes an encoded
loopback `address` for `--from` when `local_only` is true. The PID is diagnostic.
`problems` lists, as sentences, what sharing left out, such as a damaged model. It is
absent when there is nothing to report.
Use `seed --stop` on the same home to request shutdown.
`upload-limit` returns `{"upload_limit":2500000}`, in bytes per second for all
peers together, or `null` without a limit. `"restart_needed":true` means that the
background worker comes from another version and may ignore the limit until it is
restarted. Running states name that `version`, except from workers up to 0.2.0.

`mirror DIRECTORY --report FILE` returns `{"mirrored","skipped","failed"}` counts and
appends one line per `<author>/<repo>` to the report: `{"v":1,"id":...,"entry":...,"refused":[{"path","reason"}]}`
or `{"v":1,"repo":...,"error":...}`. Entries carry `published: 0`; the importer assigns
the order. Only formats that run no code on load are kept (safetensors, gguf, onnx, text,
images, video); pickle, archives and scripts are listed in `refused`. Reruns skip
repositories already mirrored at the same revision. The store must be on the same volume
as DIRECTORY, because files are hard-linked rather than copied.

`login` returns `{"site","namespace"}` once the browser approves; the code to approve comes
as a `warning` event. `push DIRECTORY` emits `published`, then `serving`, and returns the
pushed record (`name`, `published` with `id`, `url`, `created`, and `refused`) when sharing
stops; `--no-share` returns at once. `push --report FILE` returns `{"created","unchanged","failed"}`
and reports each refused entry as a `warning`. See [push](push.md) for the site API.

The default `tornad <query>` is interactive only when stdin/stdout are terminals
and JSON is disabled. Otherwise it behaves like search. Place global options
before the query, e.g. `tornad --json qwen`; explicit subcommands accept global
options on either side. For names colliding with command names, use `search`.
