# Publishing to a site (push v1, experimental)

A site is any catalog operator that accepts models over HTTP: tornad.ai is one, and anyone
can implement these four endpoints. The model itself never goes through the site. `push`
builds the manifest locally, keeps the files in the node store, sends only the manifest,
and serves the files from this node. A site may later fetch and seed its own copy.

## Sign-in from the browser

`tornad login --site https://example.org` uses a device code, so nobody copies a token.

1. `POST /v1/auth/device` with `{"name": "tornad on <hostname>"}` returns
   `{"device_code", "user_code", "verification_uri", "verification_uri_complete",
   "expires_in", "interval"}`.
2. The CLI prints `user_code` and opens `verification_uri_complete`. The person signs in
   there and approves.
3. The CLI polls `POST /v1/auth/device/token` with `{"device_code"}` every `interval`
   seconds: 202 while pending, then 200 with `{"token", "namespace"}` exactly once.

The token is saved in `<config>/credentials.json` (mode 0600 on Unix) with the site and
namespace. Revoking it on the site signs the device out.

## Push

`POST /v1/models/<namespace>/<model>/versions` with `Authorization: Bearer <token>`:

```json
{"manifest": "<canonical manifest JSON>", "task": "image", "tags": ["lora"],
 "formats": ["safetensors"], "readme_path": "README.md", "providers": ["<endpoint id>"]}
```

`manifest` is the string of the exact canonical bytes; the site hashes them and answers
`{"id", "url", "created"}`, 201 for a new version and 200 when these bytes were already
published. The CLI fails when the site's `id` differs from its own. `task`, `tags`,
`formats` and `readme_path` are optional catalog metadata; a site may only use them to
start the model's card. `providers` lists the nodes holding the bytes: this node for a
directory, the report's providers for a mirror. A site lists them so anyone can run
`tornad get tornad:<id> --from <provider>`, and merges new ones when the same bytes are
pushed again. 409 means the version label exists with other files, 429 carries
`Retry-After`, and other errors are problem JSON with a `detail`.

`tornad push DIRECTORY` names the model `<namespace>/<directory name>` unless `--name` is
given. The version label is the first 12 hex characters of a BLAKE3 over the sorted
`path`, `size` and `hash` of each file, so pushing the same files again changes nothing.
The license comes from the README header, `--license`, or a prompt. Files outside the
format policy of `mirror` (no pickle, archives or scripts) are left out with a warning.

`tornad push --report FILE` publishes every entry of a `tornad mirror` report. Mirrors
carry `upstream`, which the site may restrict to administrators. Mirroring stores the files
only, so the mirror node shares them with `tornad seed --report FILE`, which also serves each
manifest whose files are all in the store.

## Invitations

`tornad source invite studio` prints a share link and a native link. The web
form is `https://beta.tornad.ai/s/<public-key>?name=studio` and the native form
is `tornad://source/<public-key>?name=studio`. Only an explicit trust decision in
Studio or a CLI join saves the key. An alias collision fails without replacement.
A failed sync leaves the key installed. Run `tornad --source studio sync` again.

The publisher's HTTPS link may include a URL fragment
`#preview=<signature>.<payload>`. The payload is lowercase hex of UTF-8 JSON
`[sequenceString,count,[[name,version,sizeString],...]]`. The signature is Ed25519
over the UTF-8 string `tornad:preview:v1:` followed by the exact hex payload.
The fragment is a bounded snapshot at publication time. It can become stale.
It is never sent as part of the HTTP request. Clients use the key and signed
catalog for synchronization. A pasted alias is never a verified identity.

## Submitting an existing release

`source submit ALIAS ALIAS/MODEL` reuses the saved authenticated snapshot. Use
`--key-file` for keys kept outside this home. The new push fields are
`source_key` and `source_signature` in lowercase hex. The latter is Ed25519 over
`tornad:release:v1:` and the lowercase BLAKE3 manifest ID. No weights or private
key travel to the site. The signature binds a key to a manifest, without
certifying authorship, availability or the attached provider addresses. A site
must still enforce account or organization rights. Older servers may reject
these fields. Ordinary push is unchanged.

## Operating a replica

```sh
tornad --home ./seedbox source replicate studio/tiny --max-bytes 50000000000
```

Use a new dedicated home. The operator consents to public discovery and sharing
eligible verified releases. Only the pinned official catalog is accepted. Supply 1–100
model names. Every 15 minutes the worker pauses sharing, syncs and selects the
latest approved releases of those names. It verifies the downloads, then
resumes sharing. Add `--once` to install only. The quota counts logical bytes of
all installed versions. Budget separately for partial transfers and the cache.
The worker stops on failures, excess quota or unrelated or withdrawn versions.
Inspect the home before restarting. No old data is deleted automatically.
A replica must finish downloading before the initial publisher can go offline.
