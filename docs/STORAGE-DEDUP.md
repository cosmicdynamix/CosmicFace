# Skipping an already-present file in the store (size check)

> Added: 2026-12-12 · Code: `crates/cf-jobs/src/worker.rs`, step 3 of `process()`

## Behavior

Before a download job runs, the worker checks:

1. **Catalog record:** if there is a row in the `blobs` table for `files.blob_sha`,
   the file is ready (`file.stored`). No download happens; the file is only added
   to the version list (manifest).
2. **File already in the store (new):** if there is no catalog record but the file
   `blobs/sha256/<ab>/<cd>/<blob_sha>` exists in the store and **its size matches
   the file size in the catalog**, the file is considered ready: a record is added
   to the `blobs` table (`ensure_blob`), the download is skipped, and the log says
   `blob already in store, download skipped`.

If the size differs or the file is missing, a normal download runs.

## Why size only?

- A blob enters the store only via a **verified** write: the download goes to
  `_tmp/*.part`, sha256 (LFS) or git-sha1 (small files) is compared against the
  expected value, and on a match the file is moved under `blobs/` with an atomic
  `rename`. A partial or corrupted file never enters `blobs/`.
- The file name is a digest of the content; a file with the same name was written
  to carry the same content.
- For large files (10+ GB, over CIFS) a full sha256 read takes minutes; doing it
  at job start would defeat the purpose of the "skip ready file" path.

## Limits (known risk)

The size check does **not** catch:

- Wrong content placed under `blobs/` without verification from outside the store
  (manual `cp`, another tool).
- Corruption that occurs on the NAS later (bitrot, an interrupted manual copy) —
  as long as the size stays the same.

When copying manually, verify each file's digest after copying it (the
2026-12-12 gpt-oss-20b move was done this way: copy under a temp name → verify
sha256/git-sha1 → rename).

## Possible improvement (not implemented, awaiting approval)

**Background digest audit:** blobs skipped by the size check are marked
"unverified" in the `blobs` table; a low-priority background task reads them one
by one and computes sha256/git-sha1. A mismatching blob is moved to quarantine
(`_quarantine/`), the related files show as "missing" and the panel raises a
warning; re-downloading happens with user approval. The same task could also be
used for periodic bitrot audits if requested (PLAN.md Phase 4).