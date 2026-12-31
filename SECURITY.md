# Security Policy

## Supported versions

Talon is pre-1.0. Security fixes are provided for the latest published release and the current `main` branch. Older releases are not guaranteed to receive fixes.

## Reporting a vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Report vulnerabilities privately using GitHub's private vulnerability reporting:

1. Open the repository's **Security** tab.
2. Select **Report a vulnerability**.
3. Include a description of the issue, affected versions or commit, impact, reproduction steps, and any suggested fix.

If private vulnerability reporting is unavailable, contact the maintainer privately through GitHub ([@KarpiskoJedne](https://github.com/KarpiskoJedne)) to arrange a secure channel.

Please avoid including secrets, access tokens, or personal data in reports.

## What to expect

- The maintainer will acknowledge the report and investigate as capacity allows.
- Valid reports will be fixed and disclosed in a coordinated way after a fix is available.
- Talon does not currently operate a bug bounty program.

## Scope

Security reports may cover the Rust runtime, the Ruby asset pipeline, tracked assets, build configuration, or GitHub Actions workflows in this repository. Vulnerabilities in third-party dependencies should also be reported to the relevant upstream project.
