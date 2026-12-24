## Context

Desktop pages use inline English strings and shared lists of labels.

## Goals / Non-Goals

Switch without reloading or losing edits. Project content, CLI output, backend diagnostics and third-party content stay in their original language.

## Decisions

Use English source text as the fallback and bundle a Simplified Chinese catalog. Translate display strings at render time, with numbered substitutions for data. Keep IDs, paths and option values separate. Store the choice in webview local storage.

## Risks / Trade-offs

New English copy needs a matching catalog entry. Check placeholders in tests. If local storage is unavailable the choice lasts until exit.
