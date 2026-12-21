# Security

## Reporting a problem

Please use GitHub's [private vulnerability reporting](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability)
on this repository rather than opening a public issue.

## Threat model

The app has no server and no accounts, and it never uploads documents. What remains is a malicious
document that tries to crash the parser, exhaust memory, or inject script into the page.

The design for handling that is in [section 7 of the design document](docs/design/2026-12-21-browser-audiobook-design.md).
Those defenses are being built alongside the parsers and are not all in place yet.
