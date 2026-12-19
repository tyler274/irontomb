# Portable Irontomb backup archive

This contract is the versioned, local archive used to move a workspace between
SQLite, IndexedDB and other offline stores. It is not a cloud backup format and
does not carry credentials, presence or live session state.

## Envelope

A current archive is a UTF-8 JSON object with exactly these fields:

| Field | Meaning |
| --- | --- |
| `format` | Literal `irontomb.backup`. |
| `version` | Integer `2` for this contract. |
| `schema` | Integer SQLite/store schema that produced the archive. Current value `2`. |
| `checksum` | Lowercase hex SHA-256 of the canonical `payload` bytes. |
| `payload` | Workspace snapshot described below. |

Unknown fields, truncated JSON, a checksum mismatch, a dangling relation or a
damaged asset digest are rejected. Readers must finish this validation before
replacing any destination state.

`payload` canonical bytes are `serde_json` serialization of the typed payload
with object keys in the order declared by this contract and arrays in stored
order. The checksum covers those bytes only, not the surrounding envelope.

## Payload

```
payload.workspace     nonzero workspace ID
payload.revision      workspace revision
payload.members[]     { user, role } with role owner|editor|viewer
payload.projects[]    { id, states[] }
payload.items[]       { id, project, author, title, description, state, rank, comments[] }
payload.comments      { author, body }
payload.relations[]   { id, kind, from, to } with kind blocks|blocked_by|related|duplicate
payload.assets[]      { id, name, media_type, sha256, bytes }
payload.receipts[]    { operation, actor, revision, command }
```

IDs are positive integers. Item, project, relation and asset IDs are unique in
the workspace. Every item `project` and `state` must exist. Every relation
endpoint must name a live item. Asset `sha256` is the lowercase hex SHA-256 of
the decoded `bytes`, which are standard Base64 without line breaks.

Receipts preserve I11 replay: `command` is the original operation command
object. Restoring an archive must keep IDs, relation endpoints and checksums
unchanged.

## Previous schema

Version `1` is the prototype board object `{ "version": 1, "issues": [...] }`
accepted by `Board::from_json`. Readers may import that object into a current
payload. They must not write version `1` as a current archive. Unsupported
versions, including `0` and any value other than `1` or `2`, are rejected.

A previous SQLite store is schema `1`: a single `board` row containing version
`1` JSON. Opening it migrates to schema `2` without changing issue IDs.

## Restore atomicity

Restore writes a complete next snapshot in one SQLite transaction, or replaces
the database file only after the new file is fully written and reopened. A
crash or rejected archive leaves the previous snapshot readable. Partial mixes
of old and new rows are not a valid recovered state.
