# Agent Update Checks

State file for the `weekly-automatic-check` scheduled task. One row per agent,
recording the date its vendor sources were last reviewed and a one-line log of
what that review found.

Prior full audit: [upstream-audit-2026-07-30.md](./agents/upstream-audit-2026-07-30.md),
remediated through 2026-08-11 (see
[agent-gap-remediation-plan.md](./agents/agent-gap-remediation-plan.md)).
Z Code and Kimi Code were added 2026-08-17 and were not part of that audit.
Global MCP discovery paths were corrected 2026-08-26.

| Agent | Last checked | Findings |
|---|---|---|
| Claude Code | 2026-12-20 | 2.1.347 to 2.1.353 (Dec 14-18): with `CLAUDE_CONFIG_DIR` set, `~/.claude` instructions and rules stop loading (2.1.347), which affects extra agent plans. Behavioral, VEL-752. `$N` in commands is one digit; skills over MCP generally available (VEL-742). No other action.
| Codex CLI | 2026-12-20 | 0.178.0, 0.179.0 (Dec 15, 17): opt-in `includeWorkspaceRoots` on hooks (#66725), `skills.list` covers all sources. Gap noted, no ticket.
| Cursor | 2026-12-20 | No changelog entry after Dec 7. No relevant change.
| Kiro | 2026-12-20 | CLI 3.10.3 to 3.13.0, IDE 1.7.43 and 1.7.54, Crew 0.16.0 (Dec 14-18): V3 `postToolUse` hooks can send findings to the model; `--workspace-trust=untrusted` skips workspace config. Behavioral, no ticket.
| Gemini CLI | 2026-12-20 | v0.74.0, v0.74.1, v0.75.0-preview.1 (Dec 15-17). No relevant change.
| GitHub Copilot | 2026-12-20 | CLI 1.0.126 to 1.0.129 (Dec 14-18), VS Code 1.151 (Dec 15): CLI also loads `.copilot/skills/` and `.copilot/mcp-config.json` in trusted workspaces, adds `auth.redirectPath`, and supports Agent Plugins 1.1 (VEL-753). Local harness removal still Feb 2027.
| Cline | 2026-12-20 | v4.1.29, v4.1.30, CLI 3.0.77 (Dec 16): folder trust prompt; headless runs in untrusted folders exit 1. Behavioral, VEL-754.
| Kilo Code | 2026-12-20 | v7.9.0, v7.10.0 (Dec 15, 18): organization MCP and shell policy, autocomplete removed. No relevant change.
| Junie | 2026-12-20 | All 51 docs pages now carry the date Dec 15, so no change can be dated. Documented MCP paths match `junie.rs`. No relevant change found.
| Kimi Code | 2026-12-20 | CLI 2.10.1, Desktop 1.7.1 (Dec 15): MCP config changes apply automatically, `[[skills.config]]` disables skills in the user `config.toml`. No action.
| Warp | 2026-12-20 | No release after 2026.12.10. MCP paths unchanged. No relevant change.
| Goose | 2026-12-20 | v1.64.0 (Dec 17): `PostToolUse` hooks get the tool result and error; skill discovery skips hidden folders below each root. No relevant change.
| OpenCode | 2026-12-20 | v2.6.0 to v2.6.5 (Dec 17-19): MCP server skills on by default, subagent nesting depth 2, GUI plugins rewritten. No relevant change.
| Droid | 2026-12-20 | v1.33.0 (Dec 12): older MCP tool names accepted again, untrusted workspace settings cannot allowlist commands. No relevant change.
| Antigravity | 2026-12-20 | App v2.40.1 to v2.42.0, CLI 1.5.30 (Dec 12-17): MCP paths unchanged. No relevant change.
| Z Code | 2026-12-20 | 4.2.1 (Dec 15): fixes only. MCP docs match `zcode.rs` (`mcp.servers`). No relevant change.
| ThinkRail | 2026-12-20 | v0.6.0-nightly.11 to .16 (Dec 13-18): UI work, pi 1.10.0. Nightly only. No action.
| Pi | 2026-12-20 | No pi release after v1.10.0 (Dec 11) and no adapter commit since Nov 21. No relevant change.
| Zed | 2026-12-20 | v1.33.0, v1.34.0-pre (Dec 16). No `context_servers` change. No relevant change.

## Run 2026-12-20 (window 2026-12-13 to 2026-12-20)

Tickets: **VEL-752** (new, Claude Code extra plans lose `~/.claude` instructions, Medium), **VEL-753** (new, Agent Plugin import refuses 1.1.0 packages, Medium), **VEL-754** (new, Cline folder trust, Low).

Comment candidates, not posted because this routine only creates tickets: **VEL-728** (existing plans are affected too, see VEL-752), **VEL-742** (skills over MCP are now generally available in Claude Code 2.1.353 and on by default in OpenCode 2.6.0), **VEL-397** (target Agent Plugins 1.1.0).

## Spec corrections needed, 2026-12-20

- `automatic-meta/general/agents/claude-code.md`: `CLAUDE_CONFIG_DIR` replaces `~/.claude` for instructions and rules (VEL-752).
- `automatic-meta/general/agents/agent-plugins.md`: spec is now 1.1.0, with `hooks.json` (VEL-753).
- `automatic-meta/general/agents/cline.md`: folder trust and `CLINE_TRUST_WORKSPACE` (VEL-754).
- `automatic-meta/general/agents/github-copilot.md`: `.copilot/skills/` and `.copilot/mcp-config.json` in trusted workspaces (CLI 1.0.129).
- `automatic-meta/general/agents/codex-cli.md`: `includeWorkspaceRoots` hook field (0.178.0).
- Task baseline table: Warp project MCP is written to `.warp/.mcp.json`, and Z Code uses the nested `mcp.servers` key. The code already does both.

## Sources unreachable or limited, 2026-12-20

- Research used `gh api` release bodies and PR text, and direct downloads of vendor pages. Long release notes were filtered by keyword, not read in full: Claude Code, Codex, OpenCode, Kilo, Copilot CLI, Zed, Cline, Gemini CLI.
- Not read: item lists behind "Improvements" and "Fixes" on the Kiro and Antigravity changelogs, Copilot post bodies (titles only), Cursor docs on docs.grok.com, Codex alphas (no notes), Goose docs, most Junie pages.
- The claims behind all three tickets were checked against vendor text and Automatic's code. None was tested in a live agent.
- agent-config.com Week 51 (Dec 14) covers releases up to Claude Code 2.1.346 and Codex 0.177.4, which the last run covered.

## Run 2026-12-13 (window 2026-12-06 to 2026-12-13)

Tickets: **VEL-687** (new, Codex skill descriptions hidden by default, Low), **VEL-688** (new, Junie stdio `timeout` dropped, Air shared MCP file, docs moved, Low). VEL-688 cannot be dated to this window, because every Junie page carries one date.

Comment candidates, not posted because this routine only creates tickets: **VEL-400** (Kiro Crew 0.15.0 refuses checkout agent specs with MCP servers or hooks, Crew sessions only).

## Spec corrections needed, 2026-12-13

- `automatic-meta/general/agents/codex-cli.md`: record `omit_skill_descriptions` on by default (VEL-687).
- `automatic-meta/general/agents/junie.md`: `timeout` in milliseconds, Air `~/.jetbrains/mcp/mcp.json`, project server approval, `.junie/rules/*.md` and `.junie/playbook.md`, `ModelResolve` hook (VEL-688).
- `automatic-meta/general/agents/claude-code.md`: 64 KB frontmatter limit (2.1.339).
- `automatic-meta/general/agents/droid.md`: subagents fire `SubagentStop`, not `Stop` (v1.29.0).
- `automatic-meta/general/agents/github-copilot.md`: multi-root Agents sessions read instructions from the default folder only (VS Code 1.150).
- Task source list: Junie MCP page is now `junie.jetbrains.com/docs/junie-cli-mcp-configuration.html`.

## Sources unreachable or limited, 2026-12-13

- Research used `gh api` release bodies and PRs, the raw Claude Code CHANGELOG, raw `vscode-docs` release notes, and WebFetch summaries elsewhere. Codex #65812, the Kiro Crew notice and the Junie `timeout` text were re-read verbatim and checked against code.
- Not read or truncated: Antigravity changelog past 100K of 557K (CLI, IDE and SDK sections), Warp changelog past 100K of 232K, Droid release notes past 100K of 229K, Kimi CLI changelog past 100K of 151K, Claude Code docs pages, Codex docs at learn.chatgpt.com, Cursor docs on docs.grok.com, Zed and Z Code MCP pages, Kiro and Kimi MCP pages, goose-docs.ai.
- agent-config.com Week 50 (Dec 7) items date from Nov 30 to Dec 7 and were covered by the last run or this one.

## Run 2026-12-06 (window 2026-11-29 to 2026-12-06)

Tickets: **VEL-604** (new, Claude Code `Interrupt` hook event, Low), **VEL-605** (new, Codex `PreModelRequest`/`PostModelRequest` and `onFailure`, Low), **VEL-606** (new, Cursor docs moved to Grok Build, Low). The Codex model request events date from 0.171.0 (Nov 20) and are an older mismatch found while checking.

Comment candidates, not posted because this routine only creates tickets: **VEL-461** (Junie docs now name `oauth.clientId`, `oauth.callbackPort`, `useHostedCallback`), **VEL-479** (Junie EAP hooks in `~/.junie/config.json`, project hooks ignored by default), **VEL-400** (Kiro CLI 3.7 hook can stop a prompt), **VEL-496** (skills over MCP in Kiro CLI 3.7 and OpenCode 2.4.3/2.4.4).

## Spec corrections needed, 2026-12-06

- `automatic-meta/general/agents/cursor.md` and the task source list: Cursor docs are now at `docs.grok.com/build/agents-window/` (VEL-606).
- `automatic-meta/general/agents/junie.md`: record OAuth keys and the EAP hooks location.
- Task source list: Codex docs are at `learn.chatgpt.com/docs`; Droid docs at `docs.factory.com`; Goose releases at `aaif-goose/goose`; Z Code changelog at `zcode.z.ai/en/changelog`; Pi MCP docs at `earendil-works/pi` `packages/coding-agent/docs/mcp.md`.

## Sources unreachable or limited, 2026-12-06

- Research used `gh api` release bodies, the raw Claude Code CHANGELOG, raw docs source where available (OpenCode, Pi, VS Code), and WebFetch summaries elsewhere. Key claims were re-checked by grep against code and raw pages.
- Not read or truncated: Claude Code docs pages past 100K, Codex alphas (no notes) and some release pages (HTTP 502), Antigravity CLI/SDK/IDE changelog sections, Droid changelog past 100K (in-window entries were in the first part), Copilot "November 2026 releases" post body, goose-docs.ai config syntax, Kilo docs (no file paths shown), Cline docs repo.
- Junie docs carry one uniform 2026-12-04 date, so no page change could be dated.
- agent-config.com Week 49 (Nov 30) items predate this window and were covered by the last run.

## Run 2026-11-29 (window 2026-11-22 to 2026-11-29)

Tickets: **VEL-478** (new, Cline `http` vs `streamableHttp`, Medium), **VEL-479** (new, Junie loads `.agents/commands/` as subagents, Medium), **VEL-480** (new, Antigravity SSE and `url` handling, Low), **VEL-481** (new, Droid SSE rewritten as `http`, Low), **VEL-482** (new, Claude Code `PreSkillShellCommand`, Low), **VEL-483** (new, Kilo/OpenCode `cwd` dropped, Low). VEL-478, VEL-480 and VEL-481 are older mismatches found while checking, not changes from this window.

Comment candidates, not posted because this routine only creates tickets: **VEL-400** (Kiro CLI 3.6.0 adds V3 `SubagentStop` hook), **VEL-166** (Z Code 4.0.0 `/workflow` prompting).

## Spec corrections needed, 2026-11-29

- `automatic-meta/general/agents/junie.md`: native skills, subagents, commands and EAP hooks are now documented (VEL-479).
- `automatic-meta/general/agents/antigravity.md` and the `antigravity.rs` doc comment: `~/.agents/skills` global discovery, `url` alias, SSE unsupported (VEL-480).
- `automatic-meta/general/agents/droid.md`: record `sse` type and `oauth` keys (VEL-481).
- `automatic-meta/general/agents/pi.md`: name the agent repo (earendil-works/pi) and the 1.x version line; it still cites Pi 0.99.
- Task source list: Warp MCP docs are at `docs.warp.dev/agents/capabilities/mcp/`; Antigravity changelog is `antigravity.google/docs/changelog`; Junie pages via `junie.jetbrains.com/docs/sitemap.xml`; Kimi via the docs changelogs (`MoonshotAI/kimi-cli` is a different product); add `gh api repos/earendil-works/pi/releases`.

## Sources unreachable or limited, 2026-11-29

- Research used `gh api` release bodies, npm publish dates for Claude Code, and WebFetch summaries (not verbatim). Key code claims were re-checked by grep.
- Not read or truncated: Codex MCP docs (404), Codex alpha builds (no notes), Claude Code hooks/MCP/skills pages past 100K, Warp changelog past 100K of 212K, Junie release notes (none published) and blog (403), Copilot post bodies, goose-docs.ai, OpenCode docs, Kiro MCP page.
- agent-config.com Week 48 (Nov 23) items are dated Nov 16-20 and were covered by the last run.

## Run 2026-11-22 (window 2026-11-15 to 2026-11-22)

Tickets: **VEL-442** (new, Codex `sandbox_mode` ignored in sub-agent files, Medium), **VEL-443** (new, Claude Code `oauth.scope` vs `scopes`, Low), **VEL-444** (new, Copilot enterprise `strictPluginOnlyCustomization`, Low). VEL-442 and VEL-443 come from current vendor docs and cannot be dated to this window.

VEL-423 was closed on 2026-11-16 as a research pass. Automatic still writes `.vscode/mcp.json` by design. VS Code's workspace-root `.mcp.json` remains behind the experimental `chat.mcp.workspaceRootConfig.enabled` setting.

## Spec corrections needed, 2026-11-22

- `automatic-meta/general/agents/opencode.md` line 176: V2.3.1 restores the `CLAUDE.md` fallback (per directory without `AGENTS.md`, and `~/.claude/CLAUDE.md` globally; off with `OPENCODE_DISABLE_CLAUDE_CODE*`).
- `automatic-meta/general/agents/codex-cli.md` line 52: `sandbox_mode` is not honoured in custom agent files (VEL-442).
- `automatic-meta/general/agents/antigravity.md`: record that the MCP docs call `httpUrl` and legacy HTTP+SSE unsupported, then check what `antigravity.rs` should do with SSE servers.
- Task source list: Warp changelog is `https://docs.warp.dev/changelog/2026`; Goose releases are at `aaif-goose/goose`; Codex subagents docs redirect to `learn.chatgpt.com/docs/agent-configuration/subagents`.

## Sources unreachable or limited, 2026-11-22

- Research used `gh api` release bodies, the raw Claude Code CHANGELOG, and WebFetch summaries (not verbatim).
- Not read: Junie version history (docs index empty, whatsnew 404, plugin page title only), second third of the Claude Code MCP page, OpenCode and Warp MCP docs, Kiro MCP config page, Antigravity changelog past 100K of 505K, Copilot post bodies other than the two customization posts.
- agent-config.com Week 47 (Nov 16) is new. Its items match what earlier runs and this run already covered.

## Run 2026-11-15 (window 2026-11-08 to 2026-11-15)

Tickets: **VEL-423** (new, Copilot `.vscode/mcp.json` deprecation, Medium), **VEL-424** (new, Codex untrusted-folder config, Low).

## Spec corrections needed, 2026-11-15

- `automatic-meta/general/agents/github-copilot.md`: record the Local harness deprecation and the native `.mcp.json` / `~/.copilot/mcp-config.json` destinations (VEL-423).
- `automatic-meta/general/agents/codex-cli.md`: record that project config needs folder trust (VEL-424).

## Sources unreachable or limited, 2026-11-15

- Research used `gh api` release bodies, the raw Claude Code CHANGELOG, a verbatim fetch of the VS Code MCP reference, and WebFetch summaries.
- Not read: Junie (docs index empty), Goose config reference (not linked from the pages read), Kilo docs changelog (it points to GitHub releases, which were read), Copilot GHES article body.
- agent-config.com still has no Week 46 issue; Week 45 (Nov 2) is the newest.

## Run 2026-11-08 (window 2026-11-01 to 2026-11-08)

Tickets: none new. The only confirmed divergence is Kiro CLI 3.0.0 making V3 the default with automatic V2-to-V3 agent upgrades. That is already tracked in **VEL-400** (In Review, no code on any branch yet). Recommended VEL-400 comment, not posted because this routine only creates tickets: "CLI 3.0.0 shipped Nov 3 with V3 default and auto-upgrade of V2 agents on first start; CLI 3.1.0 adds `PreCompact`/`PostCompact` hooks."

## Sources unreachable or limited, 2026-11-08

- Research used `gh api` release bodies plus WebFetch summaries.
- Not read: Junie release notes (docs index empty), Copilot article bodies (titles only), Codex docs.
- agent-config.com has no Week 46 issue yet; Week 45 (Nov 2) covered Oct 26 to Nov 2 and matched the previous run.

## Run 2026-11-01 (window 2026-10-25 to 2026-11-01)

Tickets: none new (Linear MCP connections failed with ECONNRESET / connection closed, and no confirmed divergence needed one). Comment candidate: **VEL-164** (Antigravity `PreInvocation` `terminationBehavior`).

## Sources unreachable or limited, 2026-11-01

- Research used `gh api` releases plus WebFetch summaries. Not read: Junie, Kimi Code, Droid (docs.factory.com/changelog 404), Warp entries, Codex docs, Copilot article bodies.

## Run 2026-10-25 (window 2026-10-18 to 2026-10-25)

Tickets: none new. Comment: **VEL-400** (Kiro workspace trust, CLI 2.33.0).

## Sources unreachable or limited, 2026-10-25

- Research used `gh api` releases plus WebFetch summaries. Truncated: Antigravity docs changelog (100K of 391K), Droid CLI updates, Warp changelog index.
- Not read: Kiro `/docs/cli/v3/`, Junie release notes, Kimi changelogs, Z Code changelog, Codex docs, Copilot article bodies.

## Run 2026-10-18 (window 2026-10-11 to 2026-10-18)

Tickets: **VEL-400** (new, Kiro CLI 3.0, High), **VEL-401** (new, Cline `.claude/skills` discovery, Low). VEL-177 was closed on thin detail and is superseded by VEL-400.

## Sources unreachable or limited, 2026-10-18

- Research used GitHub releases via `gh api` plus WebFetch. Truncated pages: Goose 1.55.0 notes, Zed notes, Warp changelog, Droid release notes, Antigravity changelog (100K of 382K read), Claude Code MCP docs (100K of 123K).
- Not read: Junie release notes, Copilot Oct 13 article body, Codex docs, Kimi Desktop changelog, Kiro V3 config reference pages.
- Droid docs host is docs.factory.com.

## Run 2026-10-11 (window 2026-10-04 to 2026-10-11)

Tickets: **VEL-176** (new, OpenCode 2, Low), **VEL-177** (new, Kiro 3.0, Low). Comments: **VEL-164** (Antigravity plugins), **VEL-163** (Copilot portable MCP format).

## Sources unreachable or limited, 2026-10-11

- Research used WebFetch summaries over GitHub releases APIs. Pages were truncated at 100k characters for Claude Code, Codex, Kilo, OpenCode, Zed, Goose and Droid.
- Codex 0.162.1, Kilo v7.8.8 and OpenCode v1.18.35 had no readable notes.
- Warp changelog and Copilot Oct 9 roundup showed titles only.

## Run 2026-10-04 (window 2026-09-27 to 2026-10-04)

Tickets: **VEL-175** (new, Kiro gap/behavioral, Low). Comments: **VEL-171** (Pi: adapter v5.0.0 reverses the rename, keep `.pi/mcp.json`), **VEL-172** (Kilo: `.agents/skills/` verified read, suggest close).

## Spec corrections needed, 2026-10-04

- `automatic-meta/general/agents/pi.md` should record the adapter v3.0.0 rename and the v5.0.0 reversal (both `.pi/mcp.json` and `mcp-adapter.json` read; project trust/approval gate).
- `automatic-meta/general/agents/kilo-code.md` can note the documented project skills order (`.kilo/skills/`, `.agents/skills/`, `.claude/skills/`).
- The Droid docs host is now `docs.factory.com`. Update the source list in the task skill file.

## Sources unreachable or limited, 2026-10-04

- Research used WebFetch summaries, so detail is partial. Docs pages (code.claude.com, learn.chatgpt.com, cursor.com/docs, kiro.dev/docs, goose-docs.ai, docs.cline.bot, opencode.ai/docs, Z Code and Droid MCP pages) were mostly not re-fetched.
- Codex release bodies did not load (alpha builds only).
- Junie changelog URL 404; `antigravity.google/changelog/` returned a redirect notice.
- Warp Oct 1–2 entries may be unindexed.

## Tickets raised, 2026-09-27

| Ticket | Agent | Classification |
|---|---|---|
| VEL-171 | Pi | Breaking — `pi-mcp-adapter` v3.0.0 renames the adapter's MCP config `.pi/mcp.json` → `.pi/mcp-adapter.json` (project) and `~/.pi/agent/mcp.json` → `~/.pi/agent/mcp-adapter.json` (global); Automatic's writes to `.pi/mcp.json` stop being read after upgrade. Plus behavioral first-connection approval. |
| VEL-172 | Kilo Code | Gap (needs verification) — marketplace companion-skills install to `.kilo/skills/`; docs suggest project skills are read only from `.kilo/skills/`, while Automatic writes `.agents/skills/`. Verify Kilo's project read paths before changing `skill_dirs`. |

Comment added to VEL-164 (Antigravity): CLI v1.2.11 (Sep 25) confirms project custom agents at `.agents/agents/<name>.md`; v1.2.9 `@<subagent>` messaging; v1.2.10 manifest dir-scan depth aligned with `.agents/skills/`. No new ticket — path pinned for when VEL-164 is picked up.

## Spec corrections needed, 2026-09-27

- `automatic-meta/general/agents/cline.md` (≈lines 50-54) still places project hooks at `.clinerules/hooks/` and says Automatic "does not currently manage those resources", but VEL-152 shipped and `cline.rs::sync_cline_hooks` writes `.cline/hooks/<Event>.<ext>` with the hooks capability enabled. Reconcile the spec to the shipped code (`.cline/hooks/`, hooks managed) and confirm Cline's actual project hook read path while doing so.
- `automatic-meta/general/agents/warp.md` still marks MCP as "✗ / not synced" and calls project MCP write "future work", but `warp.rs` already implements a `.warp/.mcp.json` project writer + discovery (VEL-151, Done). Update the spec to match.
- `automatic-meta/general/agents/pi.md` should record the `pi-mcp-adapter` v3.0.0 file rename (`.pi/mcp-adapter.json`) once VEL-171 is resolved.
- `automatic-meta/general/agents/antigravity.md` should record the confirmed project custom-agent path `.agents/agents/<name>.md` (tracked via the VEL-164 comment).

## Sources unreachable, 2026-09-27

- `antigravity.google/docs/changelog` still returned 404 (as in prior runs). The Antigravity CLI was checked via the `google-antigravity/antigravity-cli` GitHub releases API (dated, with bodies) and the IDE changelog at `antigravity.google/changelog/`.
- Codex CLI in-window prereleases (`0.158.*` / `0.159.0-alpha.*`) and the 0.157.1 point release carried thin or empty note bodies; substance was taken from the 0.157.0 release body. A silent prerelease-only config change cannot be fully ruled out from the feed alone.
- Warp publishes its changelog weekly; a Sep 23/24 entry may not yet be published or indexed. Latest confirmed dated entry remains 2026.09.16.
- Kilo `v7.8.0` third-party aggregator page (ppcbasic.com) 404'd; specifics were taken from the GitHub releases listing plus Kilo docs. One aggregator's "mcp.servers" phrasing for Kilo was not corroborated by primary docs (plain `mcp` key) and was treated as imprecision.
## Tickets raised, 2026-09-20

| Ticket | Agent | Classification |
|---|---|---|
| VEL-165 | Claude Code | Behavioral + gap — AGENTS.md fallback when no CLAUDE.md (2.1.277), `omitClaudeMd` agent frontmatter (2.1.271), claude.ai account skill/plugin sync (2.1.275), `CLAUDE_CODE_MCP_STARTUP_WAIT_MS` (2.1.274). Nothing Automatic writes is broken |
| VEL-166 | Z Code | Gap — v3.14.0 dynamic workflows / `/workflow` multi-subagent orchestration (sync-mappability unverified); vendor changelog now exists; skills doc references sub-agents vs baseline |

Comment added to VEL-159: Cline CLI v3.0.62 / SDK v0.0.83 (Sep 15) now also load `~/.agents/plugins` Agent Plugins, extending the tracked surface beyond Desktop v0.0.23.

## Spec corrections needed, 2026-09-20

- `automatic-meta/general/agents/claude-code.md` should record: AGENTS.md fallback precedence (read when no CLAUDE.md), the `omitClaudeMd` agent-frontmatter key, and claude.ai account skill/plugin sync. Tracked in VEL-165.
- `automatic-meta/general/agents/zcode.md` should record that a vendor changelog now exists (`zcode.z.ai/en/changelog`) and reconcile the skills doc's sub-agent references against the "no sub-agents" baseline. Tracked in VEL-166.
- The `check-agents-for-updates` task skill source list should add `https://zcode.z.ai/en/changelog` for Z Code (previously recorded as having no changelog).
- The task skill's current-baseline table is stale in two rows: Z Code project MCP is now written under nested `mcp.servers` (VEL-157 shipped), not `mcpServers`; and the Kilo Code skills setting is `skills.paths`, not `skill.paths`.

## Sources unreachable, 2026-09-20

- `antigravity.google/docs/changelog` still returned 404 (as in prior runs). The Antigravity CLI was checked via the `google-antigravity/antigravity-cli` GitHub releases API (dated, with bodies).
- Codex CLI in-window releases are `0.156.0-alpha.*` prereleases whose individual tag pages returned errors / carried no note bodies; a silent config change cannot be fully ruled out from the release feed alone.
- Z Code: one fetch attributed a "v3.12.3 MCP protocol-version" changelog entry that a verbatim re-fetch did not reproduce; treated as unconfirmed.
- Kilo `CHANGELOG.md` blob on github.com rendered without text; the equally-primary Releases page and MCP docs covered the window.

## Tickets raised, 2026-08-28

| Ticket | Agent | Classification |
|---|---|---|
| VEL-150 | Antigravity | Gap — write workspace MCP config to `.agents/mcp_config.json`; `mcp_note` is now wrong |
| VEL-151 | Warp | Gap — write project MCP config to `.warp/.mcp.json` |
| VEL-152 | Cline | Gap — project-scoped `.cline/agents/` and `.cline/hooks/` |
| VEL-153 | GitHub Copilot | Behavioural — write explicit `"type": "stdio"` into `.vscode/mcp.json` |
| VEL-154 | Codex CLI | Gap, unconfirmed — `Interrupt` hook event |
| VEL-155 | Kiro, Copilot, Z Code, Droid | Gap — scope agent plugin bundle formats |
| VEL-156 | Claude Code | Gap — `experimental.cacheTtl`, `headersHelper`, claude.ai connector entries |

## Tickets raised, 2026-08-30

| Ticket | Agent | Classification |
|---|---|---|
| VEL-157 | Z Code | Breaking — project and global MCP configs are written under `mcpServers`; Z Code reads `mcp.servers`. Global write target `~/.zcode/config.json` is not a documented load path |
| VEL-158 | Claude Code | Gap — hook event picker missing `DirectoryAdded`, `PreModelSwitch`, `PostModelSwitch` |

## Tickets raised, 2026-09-06

| Ticket | Agent | Classification |
|---|---|---|
| VEL-159 | Cline, Kiro, Copilot, Codex CLI | Gap — Agent Plugins 1.0.0, a vendor-neutral bundle of `plugin.json` + `skills/` + `mcp.json`. Automatic emits and consumes nothing in this format |

Comments added to VEL-155 (superseded by VEL-159) and VEL-157 (why `.agents/mcp.json` is not a safe substitute for the nested `mcp.servers` key).

## Tickets raised, 2026-09-13

| Ticket | Agent | Classification |
|---|---|---|
| VEL-163 | GitHub Copilot | Gap — evaluate writing optional `sandbox` / `sandboxEnabled` fields into `.vscode/mcp.json` (VS Code 1.137). Opt-in security; no regression if unwritten |
| VEL-164 | Antigravity | Gap — re-verify and scope the `antigravity-cli` config surface (custom agents with frontmatter, `PostInvocation` hooks, `rules.json`); `agents: false` today |

## Spec corrections needed, 2026-09-13

- `automatic-meta/general/agents/antigravity.md` should be re-verified against the now-active `google-antigravity/antigravity-cli` repo. The CLI documents custom agents (Markdown frontmatter incl. `mainAgent`, `subagent`, `inheritMcp`, `commandExecutionPolicy`, `excludeDefaultComponents`), `PostInvocation` hooks, `rules.json`, and skills `disable-slash-command` / `metadata.icon`. Tracked in VEL-164.

## Sources unreachable, 2026-09-13

- `antigravity.google/docs/changelog` still returned 404. The Antigravity CLI was checked via the `google-antigravity/antigravity-cli` GitHub releases API (dated, with bodies) and the IDE changelog at `antigravity.google/changelog/`, both reachable.
- Z Code (`zcode.z.ai`) publishes no changelog or release-notes page, so no in-window change could be confirmed or denied from a dated primary source. The MCP services doc was reachable and unchanged.
- Codex CLI in-window releases are `0.155.0-alpha.*` prereleases that ship without release-note bodies; a silent config change cannot be fully ruled out from the release feed alone.
- Kiro CLI 2.21.2 and 2.21.3 have no published descriptions; inferred to be bug-fix patches from the absence of notes.

## Spec corrections needed, 2026-09-06

- `automatic-meta/general/agents/` has no `agent-plugins.md`. The Agent Plugins 1.0.0 spec now spans Cline, Kiro, Copilot/VS Code and Codex CLI, so it needs a shared page rather than four per-agent notes.
- `automatic-meta/general/agents/cline.md` does not mention plugins at all. Add `~/.agents/plugins` discovery, `plugin.json` validation, and that workspace `.agents/plugins` is ignored.
- `automatic-meta/general/agents/kiro.md` does not mention Powers or Kiro Web cloud sync of steering, agents, skills and hooks.
- The Kilo Code MCP docs URL is now `kilo.ai/docs/automate/mcp/using-in-kilo-code`. Update the source list in the task skill file.

## Spec corrections needed, 2026-08-30

- `automatic-meta/general/agents/zcode.md` lines 23, 26, 30, 43, 45 — the `mcpServers` project key is wrong, and the "bare top-level server map" claim comes from a docs sentence about the settings panel's Full configuration paste box, not about file parsing.
- The Codex CLI docs base URL moved from `developers.openai.com/codex` to `learn.chatgpt.com/docs` (308 redirect). Update the source list in this task's skill file and in `codex-cli.md`.

## Sources unreachable, 2026-09-06

- `antigravity.google/docs/changelog` returned 404. The MCP docs page was reachable, so the config shape was still verified.
- `kiro.dev/docs/cli/agents/` returned 404. Kiro's on-disk custom-agent and hook paths were not re-verified this run; the 2026-08-28 paths carry forward.
- The Codex CLI config reference was not located. `learn.chatgpt.com/docs/codex/config` and `/configuration` both 404. Codex was checked from its GitHub release notes, which are a primary source.
- Junie's plugin MCP settings page still does not restate file paths, only the `mcpServers` key.

## Sources unreachable, 2026-08-30

None. `docs.factory.ai` resolved normally that run, so Droid's MCP page was re-verified. Its changelog lives at `docs.factory.ai/changelog/release-notes`, not `/changelog`.

## Sources unreachable, 2026-08-28

- `docs.factory.ai` failed DNS resolution repeatedly. The MCP configuration page was retrieved earlier in the run, but the changelog and hooks pages were not. Droid's hook event list and custom-droid paths were not re-verified on 2026-08-28.
