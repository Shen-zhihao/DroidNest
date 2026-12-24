# Security Policy

## Reporting a vulnerability

Please do not open a public issue for a security vulnerability. Use GitHub private vulnerability reporting when it is enabled for this repository. Until then, contact the maintainers through the repository owner's verified GitHub account and include only the minimum reproduction details needed to triage the issue.

Reports should include the affected commit or release, macOS version, Apple Silicon model, APK source, and a short reproduction description. Do not attach personal data or untrusted APKs unless the maintainer requests them through a secure channel.

## Security goals

- Keep imported APK data in an app-specific container.
- Require explicit user action before importing or removing an APK.
- Avoid granting imported apps unrestricted access to the user's files.
- Keep runtime services behind narrow internal interfaces.
- Treat APK metadata and app output as untrusted input.
