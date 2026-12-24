# single-instance-windows Specification

## Purpose
Keep one Windows desktop window and restore the user's current session on relaunch.

## Requirements
### Requirement: Reuse the Windows desktop window

Automatic SHALL maintain one Windows GUI instance per session and focus its existing window on subsequent launches.

#### Scenario: Already open

- **WHEN** the user opens Automatic again
- **THEN** the second GUI process exits and the original window and its state remain

#### Scenario: Minimized

- **WHEN** the user opens the shortcut while the original window is minimized
- **THEN** the original window is restored and focused

#### Scenario: Independent command

- **WHEN** the GUI is running and a CLI command starts
- **THEN** the CLI command can complete independently
