## Why

Repeated launches can open multiple Automatic desktop windows on the same Windows session.

## What Changes

Keep one desktop instance and bring its existing main window to the foreground on relaunch.

## Capabilities

### New Capabilities

- `single-instance-windows` handles Windows desktop relaunches.

## Impact

Windows GUI startup and its Tauri plugin registration. No changes to CLI or MCP dispatch.
