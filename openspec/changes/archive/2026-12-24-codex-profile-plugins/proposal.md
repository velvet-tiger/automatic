## Why

A user who alternates between games, software development and documents has to toggle Codex plugins globally. A shared Automatic profile should keep those decisions local to its attached projects.

## What Changes

- List configured Codex plugin IDs in the profile editor and support enable, disable and inherit.
- Apply confirmed profile choices to each Codex project's configuration on sync, including after edits and detach.
- Keep unrelated settings and the user's global configuration intact.

## Capabilities

### New Capabilities

- `codex-profile-plugins` manages native Codex plugin switches through live profiles.

### Modified Capabilities

None.

## Impact

Profile storage, project contributions, the profile editor, project previews, Tauri command registration and Codex TOML sync. No plugin installation, credential access or client restart.
