# Security

Report vulnerabilities privately via GitHub Security Advisories on this repository (not a public issue).

Design notes: updates are downloaded only from GitHub https hosts and must match the release `SHA256SUMS.txt`; the OAuth loopback listener binds to 127.0.0.1; the command bar refuses unknown URL schemes; no secrets are written to logs.
