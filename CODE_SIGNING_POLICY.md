# Code Signing Policy

This policy describes how official Windows release binaries for **LeagueKit** (`https://github.com/Smilucifer/LeagueKit`) are built, verified, and signed.

> Free code signing is intended to be provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/) (application pending; once enabled, all official tag releases are signed automatically via GitHub Actions).

---

## Scope

- Only official Windows release artifacts built from source in `https://github.com/Smilucifer/LeagueKit` by the public GitHub Actions workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) are eligible for signing:
  - Windows NSIS installer: `LeagueKit_<version>_x64-setup.exe`
  - Windows portable executable: `LeagueKit_<version>_x64-portable.exe`
- No binaries from external projects or modified local builds outside GitHub Actions are ever submitted for signing.

## Team Roles

- **Committers / Authors**: `@Smilucifer`
- **Reviewers**: `@Smilucifer`
- **Approvers**: `@Smilucifer`

All accounts with commit, review, or signing approval privileges enforce multi-factor authentication (MFA) on GitHub and SignPath.

## Build & Signing Process

1. A release version tag (`v*`) is pushed to `https://github.com/Smilucifer/LeagueKit` (or triggered manually via `workflow_dispatch`).
2. GitHub-hosted `windows-latest` runners compile the Rust backend and Vue 3 frontend from source, run unit tests (`cargo test`), and package the NSIS installer + portable executable.
3. Unsigned build outputs are stored as a GitHub Actions workflow artifact (`unsigned-windows-release`).
4. When SignPath signing is enabled (`vars.SIGNPATH_ENABLED == 'true'`), the workflow submits the GitHub artifact to SignPath for Authenticode signing, requiring manual approval by an Approver before the signed release is published to GitHub Releases with `SHA256SUMS.txt`.

## Privacy Policy

**This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.**

Specifically:
- LeagueKit has **zero telemetry, zero analytics, zero crash-upload servers, and zero third-party tracking**.
- All match history cache, settings, and player notes are stored strictly locally on the user's machine (`%APPDATA%\LeagueKit`).
- Network requests occur only to:
  - Local loopback endpoints (`127.0.0.1`) exposed by the user's running League of Legends client (LCU / Live Client Data API).
  - Read-only public game metadata and statistics endpoints (Riot Data Dragon CDN, Tencent 101 / gtimg game data, and Riot SGP match history using the user's local client session) strictly to display match history, champion metadata, and build/augment statistics requested by the user.
- LeagueKit never reads game memory, never injects DLLs or code into game processes, and never modifies game client files.
