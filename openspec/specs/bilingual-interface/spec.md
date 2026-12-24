# bilingual-interface Specification

## Purpose
Allow people to choose English or Simplified Chinese in the desktop appearance settings without changing their project data.

## Requirements
### Requirement: Desktop language
The desktop application SHALL offer English and Simplified Chinese only in Settings under Appearance, defaulting to Chinese for a Chinese device locale and English otherwise.

#### Scenario: Find the language control
- **WHEN** the user opens Settings and chooses Appearance
- **THEN** a language selector is available there, with no duplicate on the toolbar or in onboarding

#### Scenario: First launch
- **WHEN** there is no valid saved choice
- **THEN** the interface uses the device locale to choose the language

#### Scenario: Switch and restart
- **WHEN** the user changes language
- **THEN** the current screen updates in place and the choice persists on subsequent launches

### Requirement: Preserve configuration
Changing the language SHALL preserve project data, identifiers and unsaved inputs.

#### Scenario: Edit a profile
- **WHEN** the language changes during editing
- **THEN** the Codex plugin labels change while the identifiers, selected values and input text stay unchanged
