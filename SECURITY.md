# Security Policy

## Reporting a vulnerability

Please **do not** open a public issue for security vulnerabilities.

Report privately via GitHub: use the repository's
"[Report a vulnerability](https://docs.github.com/en/code-security/security-advisories)"
feature (Security advisory → Draft a private security advisory), or contact the
maintainer through the GitHub profile. We aim to acknowledge reports within a few
days and to ship a fix or mitigation as soon as practical.

## Scope notes

CosmicFace stores and serves files; it does not run model inference. The most
security-relevant surfaces are:

- the HTTP API surface (HF-compatible `/api/...`, `resolve`, and Ollama `/v2/...`),
- authentication (Argon2 password hashes, HMAC session cookies, `cf_…` API tokens),
- path handling for repo names / revisions / file names,
- the SQLite catalog (kept off CIFS/SMB mounts; directory and DB files are
  created with `0700`/`0600` permissions).

## Deployment hardening checklist

- Put CosmicFace behind TLS (reverse proxy such as Traefik/Coolify).
- Set `COSMICFACE_REQUIRE_TOKENS=lan` or `all` on any instance reachable from
  the internet; `lan` assumes trusted-proxy CIDRs are configured correctly
  (`COSMICFACE_TRUSTED_PROXIES`).
- Keep the catalog DB on local storage; never point it at an SMB/CIFS mount.
- Run the container as the UID/GID that owns (or can write to) the models
  directory (`PUID`/`PGID`); never recursively `chown` a large NAS tree.
- Keep `COSMICFACE_ADMIN_PASSWORD` out of shell history and version control —
  prefer `COSMICFACE_ADMIN_PASSWORD_HASH` generated via `cosmicface hash-password`.