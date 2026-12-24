# codex-profile-plugins Specification

## Purpose
Keep Codex plugin switches in sync across projects attached to a confirmed Automatic profile without changing the global defaults.

## Requirements
### Requirement: Profile editor

The editor SHALL show configured native Codex plugin IDs with global defaults, allow explicit on/off or inheritance, and retain saved IDs missing from the current inventory.

#### Scenario: Edit and save

- **WHEN** a user enables one plugin, disables another and clears a third
- **THEN** the saved profile contains only the two explicit choices and preserves unrelated fields

#### Scenario: Local discovery

- **WHEN** global Codex configuration contains plugin entries and other settings
- **THEN** discovery returns only valid IDs and enabled defaults without changing the file

### Requirement: Project synchronization

Automatic SHALL apply confirmed profiles only to their associated Codex projects. An enable takes precedence over a disable across active profiles.

#### Scenario: Save and switch

- **WHEN** a profile changes, is attached or is detached
- **THEN** the linked project switches reflect the remaining choices, unrelated projects stay unchanged, and the last removal restores previous settings

#### Scenario: Pending profile

- **WHEN** a repository names a profile not confirmed on this machine
- **THEN** no switch from that profile is applied

### Requirement: Preserve configuration

Sync SHALL preserve user configuration and refuse invalid plugin input or malformed managed TOML without overwriting it.

#### Scenario: Repeated sync

- **WHEN** managed switches are synced twice alongside MCP entries, user comments and other plugins
- **THEN** the second output is identical and unrelated content survives

#### Scenario: Invalid input

- **WHEN** an invalid ID or a malformed configuration is encountered during plugin management
- **THEN** Automatic reports an error and leaves the affected configuration unchanged
