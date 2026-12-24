## Context

The Windows shortcut points directly to Automatic. The same executable also serves CLI and MCP calls.

## Goals / Non-Goals

Keep the original window and its state. Leave other platforms and headless processes unchanged.

## Decisions

Register Tauri's single-instance plugin first in the Windows GUI builder. Forward deep links and show, restore if minimized, then focus the main window. Use the existing application identifier.

## Risks / Trade-offs

Windows controls foreground activation. Test the packaged executable via the shortcut, both visible and minimized. Existing copies built before this change do not participate.
