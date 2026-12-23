## Context

Codex reads project overrides for trusted repositories. Automatic already reconciles confirmed profiles and writes Codex MCP servers into the same TOML file.

## Goals / Non-Goals

Use configured plugin IDs and support existing profiles without migration. Installation, authentication, live thread reload and global switches remain outside this change.

## Decisions

- Store a sparse ID-to-boolean map per profile and local contribution. Missing keys inherit. Enable wins when combining profiles so a specific profile can extend a disabled baseline.
- Only apply confirmed local profiles to projects using Codex. Resolve IDs from local profile files, never from repository-provided contribution values.
- Track the original enabled value in an inline TOML comment. Restore it or remove the generated field when the last provider goes away. Keep other plugin options and MCP configuration.
- Reuse Automatic's project path checks and sync pipeline. A profile with no plugin choices must leave unmanaged switches alone.

## Risks / Trade-offs

Global settings can still expose inherited plugins. Show global defaults in the picker. Removing the ownership comment makes a setting manual. Codex may need a new session. Managed workspace policy remains authoritative.
