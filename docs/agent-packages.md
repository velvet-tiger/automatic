# Agent Plugin Packages

An Agent Plugin package is a folder in the [Agent Plugins](https://agent-plugins.org/specification) 1.0.0 or 1.1.0 format. Automatic can import one into its library in one step. The package's skills become library skills. Its MCP servers become library MCP servers.

Import only. Automatic does not export packages yet.

Portable hooks (`hooks.json`, added in 1.1.0) are never imported. When a package has a `hooks.json`, the preview and the result show a warning that its hooks were not imported. The skills and MCP servers still import. Hooks run commands on agent events, so importing them needs a separate security review.

## Where it is in the app

Skills → Import → Local File.

- **Select Folder** picks a folder. If the folder has `plugin.json` at its root, Automatic imports it as an Agent Plugin package. Otherwise it runs the normal skill import.
- **Select File** also accepts a `plugin.json` file. Automatic imports the folder that holds it.
- The dialog lists the packages found in `~/.agents/plugins`, one level deep. Each has an Import button.

Before anything is written, the dialog shows a preview. It lists the package name and version, and each skill. For each MCP server it shows the type, the full command and arguments (or the URL), the working folder, and the names of its environment variables and headers. Values are not shown. When a project already names a skill or server, the preview says which projects it will be added to. Items that conflict are listed under "Will not be imported" with the reason. Nothing is imported until the user clicks Import.

The preview and the import plan the import with the same function, so they agree on what is added and what conflicts. The preview also returns a SHA-256 digest of `plugin.json`, `mcp.json` and each skill's `SKILL.md`. The import is given that digest. If the package changed after the preview, the import refuses with "The package changed after the preview. Preview it again." Companion files are not in the digest; each skill is checked again just before it is copied.

The result lists the imported skills and servers, the items that were skipped with a reason, and any warnings.

Code: `src-tauri/src/core/agent_package.rs`. Tauri commands: `is_agent_package_dir`, `preview_agent_package`, `import_agent_package`, `list_installed_agent_packages`. All four run on a blocking thread.

## What is read

| Package part | Rule |
|---|---|
| `plugin.json`, `mcp.json`, `hooks.json` | Each is refused when larger than 1 MB. |
| `plugin.json` | Required. A closed object. `$schema` must be `https://agent-plugins.org/schemas/1.0.0/plugin.schema.json` or `https://agent-plugins.org/schemas/1.1.0/plugin.schema.json`. That choice sets the version the other files must use. 1.1.0 adds the optional string fields `displayName`, `privacyPolicyUrl` and `termsOfServiceUrl`; Automatic checks their type and does not use them. In a 1.0.0 manifest they are unknown fields. `name` is 1-64 characters from `a-z 0-9 . -`, starts and ends with a letter or digit, and has no `--` or `..`. |
| Unknown `plugin.json` field | Warning. The field is ignored. An inline `mcpServers` here is an unknown field and is not imported. |
| `extensions` that is not an object | 1.0.0: warning, and the field is ignored. 1.1.0: the whole package is rejected. In 1.1.0 every value in `extensions` must also be an object. Automatic never reads inside a namespace. |
| Any other `plugin.json` problem | The whole package is rejected. Nothing is imported. |
| `skills/` | Each immediate child folder with a regular file named exactly `SKILL.md` is one skill. There is no deeper search. `SKILL.md` must not be a symlink. A symlink anywhere in the folders the importer copies (`scripts`, `references`, `docs`, `assets`, `examples`, `templates`) or in a root `LICENSE`/`README.md` makes the skill invalid. A child folder without `SKILL.md` is skipped and reported. A `skills` file is reported, and the rest of the package still loads. |
| `mcp.json` | An object with only `$schema` and `mcpServers`. `$schema` must be the `mcp.schema.json` of the same version as `plugin.json` (`https://agent-plugins.org/schemas/<version>/mcp.schema.json`). Invalid JSON, a wrong or mismatched schema, or an extra field disables MCP for the package. Skills still import. |
| One `mcpServers` entry | Must match exactly one type. An unknown type, an unknown field, or a field from another type skips that entry only. In 1.1.0 every type may also have `extensions`, an object whose values are objects. It is checked and not stored. |
| `hooks.json` | Never imported. Its presence adds a warning. Only its `$schema` is read, so the warning can also say when it does not match the `plugin.json` version. |

Every path must resolve inside the package folder after following symlinks. A path that escapes is rejected.

## How servers are mapped

Automatic does not start servers. It stores each config in the library and writes it into agent config files. Each config must therefore work from any directory.

### `stdio`

| Package field | Stored as |
|---|---|
| `command` | A bare name is kept. A `./` path becomes the absolute path of the file inside the package. Any other form is rejected, including `.`, `..` and any text with `${`. |
| `args` | `${PLUGIN_ROOT}` and `${PLUGIN_DATA}` are expanded. |
| `env` | Names must match `[A-Za-z_][A-Za-z0-9_]*`. Values are expanded. `PLUGIN_ROOT` and `PLUGIN_DATA` keys are rejected. Automatic then sets both. |
| `cwd` | Resolved to an absolute path. `./...`, `${PLUGIN_ROOT}/...` and `${PLUGIN_DATA}/...` are accepted. The default is the package folder. |

- `${PLUGIN_ROOT}` is the absolute, symlink-resolved package folder.
- `${PLUGIN_DATA}` is `<Automatic data folder>/agent-packages/<package name>/data`. Import creates it and never deletes it.
- Expansion is one pass. Text produced by a replacement is not expanded again.
- The spec keeps any other `${...}` text literal. Automatic's sync would expand `${workspaceFolder}`, `${userHome}` and `${env:...}`, so it cannot keep that promise. A server whose args, env values or cwd hold any other `${` is skipped with a reason.

The stored config is `{"type": "stdio", "command", "args", "env", "cwd"}`.

**The package must stay where it is.** Stored stdio servers point into the package folder.

### `streamable-http` and `sse`

Stored as `{"type": "http" | "sse", "url", "headers"}`.

- `url` must be an absolute http or https URL with no user name, password or fragment.
- Plain `http` is allowed only for `localhost` or a loopback IP address.
- Header names must be HTTP tokens (RFC 7230). They are compared without case. The same name twice with different case is rejected.
- Header values must not hold control characters other than tab.
- The URL and header values must not hold `${`, because agents rewrite `${VAR}` in headers.

## Saving

- Skills go through the normal single-skill import, including its security scan and companion-file checks.
- Servers go through the same steps as a remote-source install: security scan, ciphertext blanking, and the registry save that encrypts env values. A Docker config the sync guard would block is skipped.
- Skill folder names must follow the Agent Skills name rule: 1 to 64 lowercase letters, digits and single hyphens, not at either end. Other folders are reported as invalid skills.
- Server names must use only ASCII letters, digits, `.`, `_` and `-`. The spec sets no rule here. This is Automatic's rule, because APFS folds some non-ASCII letters onto ASCII ones (`poſtgres` opens `postgres.json`), which would let a server reach a project the preview did not name. Other names are reported as invalid.
- A name that already exists in the library is skipped and reported as a conflict. It is never overwritten. Names are compared after Unicode NFC normalisation and lowercasing, including against the built-in `automatic`, and against earlier items in the same package.
- A name that differs only in letter case or Unicode normalisation from a name a project uses is a conflict. The reason names the project. Sync on a case-insensitive disk would otherwise give that project the new item without the preview showing it.
- Writes are create-only. A server file is opened with `create_new`. A skill folder is created with `create_dir`, and an existing folder is a conflict. On a file system that ignores case or Unicode normalisation (APFS, NTFS), a variant of an existing name therefore can never be written into. The name check catches the same variants first, so this is a second guard.
- Each skill is checked again just before it is copied. If the copy fails part way, the new library folder and its entry in `skill-scans.json` are removed.
- Imported skills are placed in a skill group named after the package.

## Limits

- Some agents ignore `cwd`. Automatic does not write it for OpenCode and Kilo, and Warp reads `working_directory` instead. Commands and paths are absolute, so most servers still work.
- Two packages with the same name share one `${PLUGIN_DATA}` folder.
- An empty env value is treated by Automatic as "inherit from the shell", as for any other server.
- Client extension folders and `extensions` contents are ignored.
- Re-importing a package does not update items that are already in the library.
