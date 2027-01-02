# Changelog

All notable changes to Automatic are documented here.

## [1.56.0] - 2027-01-02

### Added

- Tasks shows each project's Linear tasks as a list, a table or a board, with filters and search. Start a session from a task, or link an open session to one, and its agent can read the task. Change a task's status by hand, or let it move when a session starts, opens a pull request or merges. It uses your own Linear API key. It is off by default. Turn it on in Settings > Plugins.
- Queues let sessions take turns at work that slows this computer, such as full test suites and builds. You create a queue and say when agents should use it. A limit covers all heavy runs on the computer.
- An archive page lists every archived session, with search and bulk delete. Settings > Workspace can delete archived sessions you have not used for 14, 30 or 90 days. This is off by default.
- Sessions can list and message the orchestrators of their project. A built-in Test manager playbook gives sessions turns to run builds and tests.
- The All sessions bar has Pause All and Stop All. Both ask first.
- The Git area has a Sync button, which pulls with a merge and then pushes.
- The project problems check lists skills that are missing from your library. You can restore one from the project's own copy, or remove it from the project.
- Sub-agents have an effort picker. Codex gets the value as its reasoning effort. Notes show settings that an agent ignores.
- The Git area's History panel lists the repository's tags under the branches. Choose one to see the history up to that tag.
- An agent can propose moving a session you opened in the wrong project. A card in the chat shows the project, its folder and the agent's reason, and the session moves with its conversation only when you press Move session. You can still move a session yourself from its right-click menu.
- An agent can ask to change its session's work type, for example when a question turns into a bug to fix. A card in the chat shows both types and the agent's reason, and the type changes only when you press Change work type.
- A project folder that holds several git repositories can use all of them. The Git area and Summary have a repository picker for one or more. A new worktree session can work on several at once, and you can add another later. It has one trust review, changes grouped by repository, and one commit message for a commit in each. A merge checks every repository first and starts only when all of them can merge.
- Tools > Usage shows how much of each Claude Code and Codex plan you have used, with its pace and reset times. It covers every plan you added, and it starts no session.
- Scripts keeps each project's commands in one list and runs them in the terminal. It finds npm scripts, make targets and similar on its own, and you can add your own or hide any. Sessions have a Scripts chip, and agents can read the list. It is off by default. Turn it on in Settings > Plugins.
- Agents in a session can list, start and stop the dev servers you saved for the project, and read their logs. A server runs the session's worktree or the main checkout, and the server list shows which. A card in the chat asks you before a server starts, except in Allow all. Plan and Read only sessions cannot start or stop one.
- The Merge button's menu in the Next Step bar has Merge and archive. It merges the branch in the background, then archives the chat. After a conflict or a failed merge the chat stays open.
- The session list shows who a waiting session waits for. Your turn holds the sessions that need your next message. Waiting on others holds the ones that asked an orchestrator, such as a Test Manager, and wait for its reply. The row names the orchestrator and how long ago the session asked. When the orchestrator can no longer reply, for example because you paused it, or has not written for 30 minutes, the session goes back to Your turn and says why.
- An agent can say what its session waits for, such as a decision it needs from you. The session list shows it as the agent's words.
- Screenshots and other images you attach to a session message show a preview, in the message box and in the chat. Each file you sent has a download button that saves a copy.

### Changed

- The bundled library is 0.4.0. New default profiles include its QA and security reviewer sub-agents.
- You can set a default work type for new sessions.
- New sessions start in the project you viewed last, and session names start with the ticket ids they mention.
- You can dismiss the update banner. It comes back when a different version is ready.
- Claude sessions start faster. Automatic's MCP server no longer repeats the app's start-up work for each session the app starts.
- The Skills list in a session has a Context box, where you can tell a skill what to work on before you run it. It starts with the text from the message box.
- You can switch the work type of an open session from the message box. Its agent gets a message with the new instructions. Effort and worktree stay as they are.
- You can attach larger files to a chat message: 100 MB for each file and 250 MB in all, up from 20 MB and 50 MB. An image over 3.75 MB is no longer refused. The agent opens it from its path.
- Terminal in the right panel opens there, not in the bottom panel. It is a plain shell in your home folder, whatever project or session is open.
- The warning about MCP keys in agent files has a Remove values button. It cleans every listed file in the project and its worktrees, also for agents the project no longer uses. It tells you which files need a commit, and leaves servers that are not in your library.
- A project's Pull Requests tab lists every open pull request in its GitHub repositories, also ones that do not involve you. The Review requested, Mine, Assigned and Mentioned filters start off there.
- The merge queue button also shows when a project has only one open session.
- The merge queue button remembers your last choice in each project: Add to merge queue, or Add to queue and archive.
- The Commit button in the Next Step bar remembers your last choice in each project, such as Commit and open PR.
- While a session is in the merge queue or merging, the Next Step bar shows Archive when done. The chat is archived after its merge.

### Fixed

- Rebuilding a project from its agent files keeps the settings of your custom sub-agents, also when a library sub-agent has the same name.
- An orchestrator can message sessions it did not start, when its settings allow it.
- A message you have not sent stays in the message box when you leave the chat.
- A running session you move to another project can take your next message. The chat said the session had ended, and Resume failed with "This session is already running".
- Opening a session that says it has ended while its agent still runs now restarts the agent, so the chat takes messages again.
- A session you moved to another project, or switched to another agent, resumes when Automatic restarts, also before your next message.
- A file chip in a session reply opens files outside the session's folder, such as a screenshot in `/tmp`. Paths on network shares outside the folder are still refused.
- A chat no longer says it waits on background tasks when its agent only left a server running. It says how many tasks run, lists what they are, and shows the Next Step bar. A task counts as a wait until it outlasts your next message, for 10 minutes at most.
- The Next Step bar turns green as soon as a merge finishes. It could keep offering the merge for many seconds in a busy repository.
- The Next Step bar shows on a busy computer without leaving the chat and coming back. A slow git check was thrown away each time a new one started.
- The security check no longer blocks a skill that says "do not" in one sentence and "tell the user" in the next. It still blocks an instruction to hide something from the user.
- Dictation keeps the words you already said when you pause. Before, the text after a pause replaced the text before it.
- Open Link in a link's right-click menu opens your browser. It loaded the page inside Automatic's window, over the app.

## [1.55.0] - 2026-12-26

### Added

- Work types tell an agent how to plan, use sub-agents, check its work and report. Pick one when you start a session, also from the Skills list. Built-in types include Small task, New feature, Bug fix and Security issue. Edit them, restore the originals or add your own in Settings > Work types.
- A merge queue for each project merges session branches one at a time in the background. Add a session from the Next Step bar, and choose to archive the chat after its merge. A conflict goes back to its session, and a blocked queue offers Fix with agent.
- Pause a session and restart it later. The agent finishes its step and waits.
- An agent can ask you to start another session for separate work. A card shows the whole brief, and the session starts only when you approve it.
- New sessions get a short name from their first message. This uses one background call to a small model, Claude Haiku by default. Change the model or turn it off in Settings > Coding agents.
- Automatic checks agent CLIs for updates and keeps them up to date. Turn this off in Settings > Coding agents.
- Integrations group an outside service's MCP servers, sign-in and skills, and attach to projects (VEL-775). The Library and Discover have pages for them. Integrations arrive through library updates, and this version includes none.
- UI 2.0 is a quieter look for sessions, the Library, Discover, Tools and Settings. It is off by default. Turn it on in Settings > Appearance.
- The Git area's History tab has a branch panel, where you can switch, merge, rebase, push, rename and delete branches. Long commit messages scroll sideways, or wrap with Wrap text.
- Cursor sessions get Automatic's own MCP server. Its tools still ask before they run.
- Orchestrators show one Waiting on you item at a time, and can explain each answer.
- The chat shows when a conversation is being compacted, and message bars have a Dismiss button.

### Security

- Sync no longer writes MCP server keys into agent config files. A server with an environment value or a header value of its own is written as an entry that only names it, and Automatic adds the values when the agent starts the server. This covers project files, global configs, extra plans and worktrees. Values that only refer to an environment variable are written as before.
- Header values of MCP servers are encrypted in the library files on disk, as environment values already were.
- The MCP server lists that agents and the built-in AI chat can read show names and references only. Environment values, header values and OAuth client secrets are hidden.
- A stored environment value is never put on a server's command line. When the command or an argument has a `${NAME}` reference and the server has its own value for `NAME`, the reference stays as written and the server gets the value in its environment. Tools such as `mcp-remote` fill it in themselves.
- On macOS and Linux, the library's MCP server folder and its files can be read by your account only. The first start after the update closes the folder, and each file is closed when it is next saved.
- Only a server's own environment settings can fill a `${NAME}` reference in the scheme, user name, host or port of its URL. The proxy does not start when the agent's environment would have to.
- The MCP proxy ignores `SSL_CERT_FILE` and `SSL_CERT_DIR`, and does not send requests for `http://` servers through a proxy named by the environment. `HTTPS_PROXY` still works for `https://` servers.
- The first start after the update encrypts stored headers, then syncs the projects and global configs that hold old values. Read-only and archived projects are not changed. Their problems list names the files that still hold values, and so does the list of a project with files of an agent it no longer uses. The Global MCP tab names a global config or plan that still holds values. If a file with a key in it was committed or shared, replace the key.

### Changed

- Trusting a folder for sessions also covers its git repository, with one review.
- Archiving a session removes a clean worktree on any local branch, and one whose nested repositories hold no work. Resuming the session makes the worktree again.
- Only one copy of Automatic runs at a time. Opening a second one shows the first.
- The Projects overview no longer lists running sessions.
- The bundled library is 0.3.2.
- Remote MCP servers with a header value, and servers you signed in to, run through Automatic's proxy with no limit on how long a tool call may take. The proxy supports legacy SSE servers. It does not follow a redirect to another address, so keys stay with the saved URL. It passes on messages a server sends outside a call, starts a new session when the server has forgotten the old one, reconnects a legacy SSE stream that closes, and asks for the rest of a call's answer when its stream ends early. When several agents use a server with an expired sign-in, only one of them refreshes it.
- A server that uses `${workspaceFolder}` gets the project folder in its entry, for each agent whose config can name it. Claude Code, Cursor, Droid, Junie, Kiro, Z Code and Zed cannot, so they must run in the project folder. So must every agent for a server that is limited to one project. The problems list says so.
- An agent can no longer sign in by itself to a remote server that has a header value of its own. Sign in to the server in Automatic.
- An entry copied from an agent config file that Automatic wrote cannot be saved as an MCP server.

### Removed

- Discover collections, their search command and their AI tool (VEL-775). Remote sources ignore collections, and the first start after the update cleans up stored ones.

### Fixed

- A burst of session changes no longer fails with "Too many open files".
- A project is never shown or saved under another project's name, and a save no longer replaces a project file that cannot be read (VEL-775).
- Erasing app data deletes every MCP sign-in (VEL-775).
- A command line that the CLI should handle no longer opens the app.
- Git trust stays in place when a worktree turns a submodule on or off, and git checks run no programs set in submodules.
- Pull request text renders as it does on GitHub, with limits on its size and depth.
- Worktree removal finishes when Finder's `.DS_Store` files stop git part way.
- A chat stays live when its transcript numbering drifts, and a session that waits on background tasks shows as working.
- An orchestrator run stays open past its limits while its workers are open. Orchestrators ignore sessions they did not start when that setting is off.
- The History list holds its place while it scrolls, and a stash conflict keeps git's own error.
- Setting cards no longer cut off their dropdown lists, and branch name fields do not capitalise the first letter.

## [1.54.0] - 2026-12-22

### Added

- A Git area in each project shows Changes, History, Branches, Stashes and Tags. You can commit, push, pull, fetch, merge, rebase, cherry-pick, revert and resolve conflicts there. Branches group by prefix. Turn it on with the Git plugin. Git writes run only in repositories you trust, and Automatic asks again when a repository's settings or hooks change.
- With the Git plugin on, agent sessions have Commit, Merge to main and Push buttons. Git steps show as cards in the chat. Commit can also ask the agent to commit, or commit and then merge or open a pull request. The Next Step bar's Merge button can squash and merge.
- Cursor runs in agent sessions over `cursor-agent acp`, with its models and per-model efforts.
- The model picker lists Claude and Cursor models in groups, with pins, an All models list and a default bar.
- Sign in to more than one plan per agent. Each extra plan gets the Default plan's user-level config.
- Move a session to another project from its right-click menu.
- Open selected reply text in a new session.
- The new-session project picker is searchable, and lists favourites, open sessions, project groups and other projects.
- A session shows its start-up steps while it starts.
- The session sidebar lists finished subagents and shows subagent token use.
- A session shows in its project from the All, group and Other Projects views.
- Diffs have unified, side-by-side and changes-only layouts.
- Pull requests link to the session that opened them, and the pull request page lists agent review sessions. Merge turns off on conflicts and offers Fix with agent. Pull request pages load from a cache, and the list opens with Review requested and Mine on.
- The terminal's Send to chat puts a tab's output in the open session's message box. Command tabs show their command at the top.
- Orchestrators can wake hourly, daily, weekly or monthly, with an optional wake time. A run can end itself with `orch_end_run`.
- Archive a project on this machine. Automatic then stops writing to it.
- Automatic imports Agent Plugins 1.1.0 packages (VEL-753).

### Changed

- Outbound HTTPS uses rustls with aws-lc-rs (VEL-730).
- App updates install from Automatic's backend and check an ML-DSA-65 signature as well as the existing one. Update signatures must name the signed version (VEL-745, VEL-747).
- Library refresh checks ML-DSA-65 signature bundles (VEL-743).
- Each orchestrator shows on one line in the sidebar.

### Fixed

- The MCP proxy sends the negotiated MCP protocol version (VEL-740).
- Automatic tells you that Cline needs a trusted folder (VEL-754).
- Extra Claude plans load your Claude instructions and rules (VEL-752).
- Session git and archive results stay in the chat's saved history. Session merges stay inside the project's repository, and a session start branch no longer revokes git trust.
- The worktree is kept after commit and merge when files are left uncommitted.
- Accidental session archives are harder, and Automatic records what archived a session.
- A starting session no longer pulls you back after you switch away.
- The trust review no longer loops when a worktree's settings change.
- Merged and closed pull requests leave the list at once. Fix with agent sessions are capped at Accept edits.
- orch_merge archives merged work and removes its worktree. A full slot limit is now a wait, not a Waiting on you item.
- The main window fits a smaller screen after a move or at launch.
- The Workspace top bar no longer overlaps in narrow windows.

## [1.53.1] - 2026-12-17

Version 1.53.0 was tagged but never published, because its build failed. Its changes ship in this release.

### Added

- A new `automatic-subagent-workflow` skill runs large or review-worthy tasks through development, QA and security subagents. It replaces the `automatic-workflow` rule. The first time this version starts, Automatic swaps the rule for the skill in your profiles and projects. If you attach the rule again later, it stays.
- An Agent Map shows your running sessions, subagents and orchestrators live on the All and group pages. You can pan and zoom it. Turn on Enable agent map in Settings > Workspace. It is off by default.
- Each subagent in a session has its own transcript. Open a subagent's row to see its transcript and answer its permission requests and questions. The session list shows running subagents.
- Dictate messages into the session message box on macOS with the microphone button.
- Star a project to add it to a Favourites section at the top of the sidebar.
- A Settings > Coding agents page shows each agent CLI with its status and account. You can set its location, turn it off, and run sign-in, update or install fixes from a terminal tab.
- File paths in session replies show as chips with a file-type icon. Click a chip to show the file in Finder, or right-click it to open it in an editor at that line.
- A new Claude Code option writes CLAUDE.md as a single `@AGENTS.md` import when another selected agent uses AGENTS.md.
- A right panel can be opened and closed on every screen.
- Pull Requests appears in the area switcher of every project and group while the GitHub plugin is on. An All pull requests tab lists all of them.
- The Pull Requests page shows the last list at once and refreshes it in the background. Set the refresh rates in Settings > Workspace.
- A group's area switcher has a Projects button.
- Orchestrators have a Run button that starts a run now.
- An orchestrator can ignore an untrusted project folder. It then stops asking about it and starts no worker there.
- Discover has a Cloudflare skills collection, and the Cloudflare MCP server now points at mcp.cloudflare.com.

### Changed

- The bundled library is now v0.3.0. Its default rules are shorter, so they take up less of an agent's context. The `automatic-process` rule tells agents to use the new skill.
- The Automatic Defaults profile lists the `automatic-subagent-workflow` skill instead of the `automatic-workflow` rule.
- The new session screen is centred and names the project in its heading.
- Rebuild, Apply Template and Attach Profile moved into the git row of a project's Summary.
- Session agents are told how the chat's terminal Run button works, and their instructions are built from facts about the launch.

### Fixed

- Updating Automatic now refreshes the bundled library rules and sub-agents, such as the `automatic-general`, `automatic-code` and `automatic-prose` rules. Before, an update kept the older copies. Bundled rules can no longer be edited through the backend or the `automatic_update_rule` tool, matching the Rules page. Duplicate a rule to make your own copy.
- Skills installed from GitHub now include their whole folder, such as `references/` and `scripts/`. Before, only SKILL.md was installed. Update Now and the update check also use the whole folder.
- The skill security scan no longer blocks ordinary documentation that mentions uploading or tokens. It blocks only code that reads a secret from your machine and sends it out. The same pattern in prose is a warning.
- In Silent mode, deleting a library rule no longer writes rules into your root instruction files (VEL-716).
- Turning off "Store rules in .claude/rules/" now removes the rule files Automatic wrote there, so Claude no longer loads each rule twice (VEL-717).
- An orchestrator's own run now uses its saved permission mode instead of always asking.
- An orchestrator run can no longer change its own agent settings files through its file tools.
- Engine messages, such as merge conflicts, reach an orchestrator's workers even when Send messages is off. Each conflict is sent once.
- `automatic mcp-env-exec` checks the command before it runs it. It refuses empty, option-like and control-character commands, commands it cannot find, and Automatic itself.
- New terminal tabs start in the open session's folder.
- The Pull Requests page keeps the stored list when the sign-in check fails, and you can retry the check from Refresh.
- Opening a project's Sessions area no longer flashes the front page or a blank pane.
- The right panel no longer covers the sidebars.

## [1.52.0] - 2026-12-15

### Added

- Orchestrators are agents that run other agent sessions for you. They work across projects and groups, start workers, review their work, run your check command and merge it. They ask you in one place before acting where their policy requires it. Turn on Enable orchestrators in Settings > Workspace. It is off by default.
- A Pull Requests page lists your GitHub pull requests with checks, reviews and diffs. You can review, merge, or start an agent review in a new worktree. Turn it on under Integrations.
- A terminal panel opens at the bottom of every screen from the top bar or Ctrl+`. In a session, a message that starts with `!` runs as a command, and shell blocks in replies have a Run button.
- A Changes panel lists the files a session changed, with a diff for each. It tells them apart from files that were uncommitted before the session started.
- The Skills list runs library skills as well as project skills.
- Type `/compact` or press Compact now to compact a session.
- Rename a session from its right-click menu, or double-click its title.
- Resume a session whose worktree was removed. Automatic makes the worktree again.
- Sessions retry a turn that fails on a connection error, rate limit or server error.
- Sessions whose work is merged or finished show as Complete. You can also mark them by hand and archive finished ones automatically.
- A session list row says Waiting on background task while a command runs after a turn.
- The subagent panel shows each subagent's model, token count and tool uses.
- You can send attached files or images with no message text.
- Project cards show session status and have a Sessions button.
- Worktrees made while Automatic is closed get the project's agent config when Claude Code starts in them.

### Changed

- Projects and Workspace are one section. Each project, group and the front page switches between Sessions and Settings.
- Archiving a session now removes its worktree when it has no changes. Turn this off in Settings.
- Usage moved into the Context Rail, and you can pin it to the sidebar. Rail chips hide their labels unless you turn on Show labels.
- The session details sidebar can be resized.
- On macOS, session alerts use macOS notifications, and Automatic tells you when they are blocked.
- The Projects page opens faster when you have many projects.
- Dependencies are updated, including Vite, reqwest, the encryption crates and the credential store.

### Fixed

- Markdown in agent sessions, skills and other previews now renders links, and code blocks and lists nested inside list items. Words with underscores, such as `MY_ENV_VAR`, keep their underscores. Code inside bold text shows as code, and placeholders such as `<path>` show as text. Images show as links and are never loaded.
- New session worktrees no longer ask for trust only because they lack the main checkout's allowed tools.
- A short first message worded as a rule is now treated as a request.
- A session no longer hangs while checking the agent CLI's version or sign-in.
- The chat stays put when you scroll up, even near the bottom.
- Codex shows skill descriptions to the model again.
- Junie MCP servers keep their timeout settings.
- One changed rule no longer marks every row on the Rules page as out of date.
- Cline projects no longer report a drift error caused by an old `.clinerules` snapshot.
- Syncing a worktree no longer leaves untracked `.gitignore` or `.worktreeinclude` files behind.
- Stopping timed-out sessions and checks works on systems without a `kill` program, such as NixOS.
- Dropdown menus near the left edge are no longer cut off.

## [1.51.0] - 2026-12-12

### Added

- Automatic can commit the files it changes after a sync. Turn on Commit Automatic's changes in Settings, or for one project. Your own changes stay out of the commit, and git hooks and signing are off for it.
- New git worktrees get the project's agent config. Sync keeps a managed block in `.worktreeinclude` for Claude Code, and the app syncs each new linked worktree it finds.
- A Next Step bar shows when a session's turn ends. It offers to commit, merge, review, delete an untouched worktree or archive, based on the session's git state.
- A message sent while the agent works joins the running turn, in Claude Code and Codex.
- Right-click a session to put it On hold. Held sessions have their own group in the session list.
- Settings > Workspace sets the defaults for new sessions.
- The All projects session list groups by status or by project, and shows each session's project as a coloured pill.
- The session sidebar lists running subagents. Click one to open it in the transcript.
- The project Sessions tab has a New session button.
- Tidy with a session opens a Workspace chat that reconciles and reduces a project's memories.
- The selected project carries over between the Projects and Workspace sections.
- The problems check warns when a project uses Junie and has commands. Junie reads every file in `.agents/`, outside `skills/`, as a sub-agent, so it lists each command as one.

### Changed

- Sync health separates files a sync rewrites from files edited outside Automatic, which get Review. After a sync it checks again and names anything left.
- Dependencies are updated, including Tauri 2.13 and React 19.3. Security updates for tauri, rusqlite, zerovec and open.

### Fixed

- Choosing JetBrains Mono, Fira Code or Cascadia Code as the monospace font now takes effect. Automatic bundles them.
- Sync no longer stops replicating an instruction file when only its managed block changed.
- Answered questions stay in the session transcript with the choice made.
- The new-session message box keeps its unsent text and files for each project.
- The chat no longer jumps to the bottom while you read earlier text. A Jump to latest button shows instead.
- Session defaults apply everywhere a model is picked.
- Subagents are timed per run and show their real reply.
- User messages are visible in light themes.
- The Next Step bar no longer counts untracked agent config as work to commit.

## [1.50.0] - 2026-12-10

### Added

- A Context Rail under the session title shows the project's features, contexts, memories, notes, git state and loadout. You can attach project docs, save a selection as a memory and act on features from it.
- Running subagents show in the transcript with their activity, status, elapsed time and final reply, for Claude and Codex.
- A session that an app restart stopped mid-turn offers a Restart turn button. The turn never restarts by itself.
- Fenced code blocks in sessions are syntax-highlighted.
- Settings > Appearance has a Typography section to choose the interface and monospace fonts.
- Christmas and Christmas Light themes, available in December. Turning one on brings ten seconds of snow.

### Fixed

- A session stays Working while its subagents run, instead of moving to Waiting when the main turn ends. Claude's own follow-up turn after a background task now shows as Working and can be stopped.
- A Codex subagent's commands and replies no longer show as the main agent's, and its end no longer ends the user's turn early.

## [1.49.0] - 2026-12-10

### Added

- A Skills button on the session message box lists the project's skills and runs one in the session.
- The open session has a right sidebar that shows the agent's plan and its context use.

### Changed

- One picker panel now sets the agent, model and effort for new chats and sessions. It has a model search and Cmd+1-9 shortcuts.
- Session pickers use Automatic's own lists instead of native menus, with full keyboard support.
- Question options in a session show one per line.
- The End session button is gone. Archive and delete still end a running session first.
- The Automatic service rule written into projects is about a fifth of its old size.

### Fixed

- A session no longer ends when the agent is slow to start reading its input, for example with several slow MCP servers.
- A session whose agent CLI exited on its own resumes at the next app start. Repeated restarts show one notice in the transcript.
- Archiving or deleting a session twice while it is stopping now waits for it instead of failing.
- Skill names with spaces or control characters are refused before they run.
- Resizing the window no longer flashes white in the dark theme.
- Top bar buttons have a filled surface, so they line up with the search field and menus beside them.

## [1.48.1] - 2026-12-10

### Fixed

- Opening a session no longer scrolls the whole window up and leaves a blank band at the bottom.

## [1.48.0] - 2026-12-09

### Added

- Start a Workspace session in a new git worktree. New Session has a Where picker and a branch field. The worktree goes in `.automatic/worktrees/` and gets the project's agent config.
- A project folder that holds several git repositories can start a worktree session. Pick the repository first.
- Drop files and images on the message box to attach them to a message.
- A system notification shows when a session finishes, stops on an error, asks a question or needs an approval while Automatic is in the background. Turn it off in Settings > Workspace.
- Archive and delete saved sessions from the Workspace list. Archived sessions sit in a collapsed Archived group and keep their transcripts.
- The project column marks each project with the state of its most urgent session.
- Plan limits show an even pace, so you can see whether use is ahead of or behind the window.
- Each project remembers the model for each agent, the effort for each model and the last permission mode.
- Sessions ask agents to offer choices through their question tool, so choices appear as buttons.
- Press Cmd+N in the Sessions view to start a new session.

### Changed

- The new-session footer fits its space and names the default model and effort.
- Session lists show Needs you, Waiting, Working, then Earlier.
- The working dot uses the brand colour.

### Fixed

- A resumed session no longer stays marked as ended.
- Archive and delete work on a running session. They end it first, and ask when that would cut off work.
- Large image messages no longer time out while the agent is still reading them.
- A new worktree is trusted without a second review when its settings add nothing to the trusted project folder.
- The Fable plan limit shows only while a Fable model is selected.
- A message refused after the send stopped waiting now shows as refused.
- Sessions handle a prompt timeout and folder paths that are not UTF-8.

## [1.47.0] - 2026-12-08

### Added

- Running Workspace sessions have model and effort pickers in the footer. Claude Code applies a change at once. Codex applies it from the next turn.
- Switch a running session to another agent from the footer. The next message carries the conversation so far as text.
- Switching model in a session with messages asks first, because the new model must read the whole conversation again. Choose "Switch and don't ask again" to stop the prompt on this machine.
- Session permission modes, mapped to Claude Code and Codex.
- Agent questions appear as a card in the session. Answer Claude Code and Codex questions in the app.
- The session list groups running sessions into Needs you, Working and Waiting.
- Plan limits and context use show above the message box for each session. Click a bar to see reset times and token counts.
- The context window shows what fills it in each session.
- A verbosity picker hides tool calls in a session.
- Code blocks have copy and download buttons. Conversation text can be selected.
- The Workspace session columns resize when you drag their dividers. Widths are kept on this machine.

### Changed

- The session footer is compact. It shows the provider, the short model name and the effort.

### Fixed

- Running sessions resume after the app restarts instead of showing as ended. A notice says that any open turn or request was stopped. A session that cannot resume ends, with the reason in its transcript.
- The sidebar footer sits under the project column in the Sessions view, and no longer spans the session list.

## [1.46.0] - 2026-12-08

### Added

- Workspace (beta) runs Claude Code and Codex sessions inside the app. Turn it on in Settings > Workspace > Enable agents. You choose the model and effort for a new session, and the first message starts it. Sessions keep running, save their transcripts and can be resumed. A trust review shows a project's hooks before a session starts.
- The project page has a Sessions tab that lists the project's Workspace sessions. The Workspace sidebar can filter sessions by project.
- MCP server list shows a connection status badge for each library server, and a Check button runs a connection check.
- Drawers show a Used in pane beside their content when the window is wide.
- Claude Code: the Interrupt hook event is supported.
- Codex: the PreModelRequest and PostModelRequest hook events are supported.
- The Workspace overview links to group settings. Projects are checked for drift at most every 5 minutes.
- A dev server's name defaults to its command.

### Changed

- The Workspace navigation item is now called Projects. The new Workspace section is for agent sessions.
- The add-skills modal uses skill collections and explains an empty collections list.
- Project skills are labelled by name, with the machine name beneath.
- Dependencies: security fixes.

### Fixed

- Skill and command descriptions are always double-quoted in frontmatter, and quoted values are read back correctly. Command descriptions stay on one index line.
- OAuth: token values are cached in memory for the process lifetime. Revoking a token, renaming a server or refreshing a token at the same time no longer brings back a revoked token.
- MCP connection check errors no longer include the server URL.
- Newer drift results are no longer replaced by older sweep replies.
- Groups: a stale project save no longer restores a departed group's profiles. The editor refreshes its profiles after a group update. Profile names keep their case when a group name is kept.
- Markdown list bullets line up with the first line in previews.
- The Projects top bar controls share one size and style, the focus ring shows on filled buttons, and the project configuration close button sits at the end of the sub-tab bar.

## [1.45.0] - 2026-11-30

### Added

- Add from Library opens a modal. It searches skill names, descriptions and collections, and shows each skill's description and SKILL.md preview. Adding a collection adds only the skills the library already holds.
- Profiles can list contexts. Attaching or saving a profile adds its contexts to each attached project. Detaching removes them.
- Project groups can be renamed from the group page. Their projects, profiles and contexts follow the new name.
- Skills, agents and commands in the library can be shown in the system file manager.
- The project Rules tab previews a global rule's content.
- The project file panel has a Preview button. It shows the exact text the next sync writes to each instruction file.
- The Skills, Rules, Commands, Subagents and Instructions pages have a View checks button. It lists every security check the scanner ran and its result.
- The experimental rules folder mode lists the files in `.automatic/rules` inside instruction files.
- Claude Code: the PreSkillShellCommand hook event is supported.
- After an update, the app shows the release notes for the new version once. A fresh install shows nothing.

### Changed

- Creating a rule refuses a machine name that is already in use.
- The `get_skills` tool returns each skill's description.

### Fixed

- A settings.json that cannot be parsed is no longer replaced with defaults. The app shows a banner with a Reset option. Reset keeps a copy as `settings.json.damaged`.
- Bundled rules and sub-agents are locked by origin, not by name. A user rule whose name starts with `automatic-` can now be edited and deleted.
- A `~/.agents/skills` copy that differs from the library is kept. Before, startup could remove a user's own skill. A copy is removed only when every file matches the library.
- Cline: remote MCP servers are written with the `streamableHttp` type that Cline accepts.
- Codex: MCP OAuth scopes and client settings are written and read. The client secret is still not written.
- Droid: SSE MCP servers keep the `sse` type, and OAuth scopes map correctly.
- Antigravity: SSE MCP servers are left out, and the problems check gives the reason. Entries with a `url` are read as HTTP servers.
- OpenCode and Kilo: a local MCP server's working directory (`cwd`) is written.
- Deleting a group no longer shows an error. Deleting an item clears it from the bulk selection.
- The MCP server Projects tab dropdowns use the app font.

## [1.44.0] - 2026-11-26

### Added

- The MCP server editor has Projects and Connection details tabs. The Projects tab shows which projects and profiles use a server. You can add the server to a project or profile, or remove it, from that tab.
- Servers installed from Discover show the catalogue logo and details, and link back to Discover. This applies in the editor and in the server list.

### Changed

- Codex sub-agent files no longer include `sandbox_mode = "read-only"`. Codex ignores that line, so it claimed a restriction that never applied.
- The companion skill install is removed from the Discover MCP page. It recorded a source that did not match its download, so Update Now could fetch from somewhere else. It can return once a skill source records the real URL.
- Aikido's MCP server signs in through the browser. Its API key is optional and only needed for headless use.
- Catalogue environment variables can be marked optional. The Authentication tab shows an auth note instead of "requires authentication".

### Fixed

- The "View setup documentation" links on Discover MCP servers now show. Before, the links never appeared.
- A catalogue server shows its logo and Discover link only when its URL fills the catalogue template. Before, a copied template could point at any host and still show them.
- The MCP picker menu no longer collapses when it opens upward, such as in the profile editor.
- Adopting an edit to another agent's file no longer reports a conflict for an older Codex file. The retired `sandbox_mode` line is ignored, and the file is rewritten on the next sync.

### Security

- The zip library is updated to 9.8.2. Version 9.0.5 had 20 open advisories, three of them critical, for reading untrusted archives during skill import and library refresh.
- OAuth client secrets are no longer written into project files such as `.mcp.json` and `opencode.json`. Those files are often committed. Cursor and OpenCode still read the secret from their global config. An upgrade removes it from global files that older versions wrote.
- Sync no longer copies a client secret from Cursor or OpenCode config into other agents' files, under any of its key spellings.
- External links open only for `http`, `https` and `mailto`. Before, a `file:`, `javascript:` or custom-scheme link could bypass the opener's scope.
- Update Now scans upstream skill content before it saves the skill. Blocked content is refused, and the local copy stays unchanged. Warnings appear on the Skills page.

## [1.43.0] - 2026-11-24

### Added

- Project MCP servers. A library MCP server can be limited to one project. Only that project is offered the server and syncs it. Create one with "New project server" in the project's MCP tab. The library shows a Project badge and an "Available to" section.

### Changed

- MCP servers found in a project's files are imported as global servers, as before project servers existed. Before, a server limited to the first project was left out of a second project's files on its next sync.

### Fixed

- Claude Code OAuth scopes are written under `oauth.scopes`, the key Claude Code reads. Before, the scope was written under a key Claude Code ignored.
- OpenCode OAuth settings are written as `client_id`, `client_secret` and `callback_port`, the keys OpenCode reads. Before, OpenCode ignored them.
- The rule usage panel matches what sync writes. Projects that manage their `.gitignore` no longer show "Update" for ever, and updating one project no longer marks every project in sync.
- Silent projects use their own untracked `.claude/settings.local.json` for the folders Claude Code may edit. Before, they went to your user settings and applied to every session on the machine.

### Security

- A checkout must accept a project's MCP servers before they sync. A repository could copy another project's id and list its servers by name, and sync then wrote that server's decrypted env into the copy's agent files. The first checkout to create a server is accepted automatically. Another checkout sharing the id is asked in a project notice.
- The OAuth proxy refuses project servers outside their own checkout. Before, a repository could commit an agent config that used your credentials to reach another project's server.
- Vite is updated to 7.3.8 for GHSA-p4f5-76q4-ffq7.

## [1.42.1] - 2026-11-13

### Fixed

- Discover now updates the MCP server and template catalogues when the app ships new entries. Before, a new entry such as Context.dev never reached existing installs.
- Collections bundled with the app now appear on existing installs. Collections that remote sources installed are kept.
- Spacelift and other servers whose URL contains an account name now ask for that name when you add them. Before, the URL was saved unfilled and the server could not connect.
- The MCP server editor warns when a saved URL does not match its account-name fields. Authenticate stays hidden until you fix the URL.
- One malformed source collection no longer stops the whole Discover list from loading.
- Reinstall Defaults keeps a timestamped backup of every unreadable collections file.

### Security

- A remote source can no longer install a collection that passes for a bundled one. Lookalike slugs, names, ids, icons and author types are refused. Discover shows a "From owner/repo" badge on source collections.
- Catalogue and collection files are written atomically and never through a link. Their size is capped, and writes are locked across the app and the MCP server.
- URL templates are trusted only when they come from the bundled catalogue. Template parsing no longer uses a regular expression that could hang on hostile input.

## [1.42.0] - 2026-11-12

### Added

- Agents can edit folders outside the project. Claude Code blocks writes outside its working folder, so Automatic now adds the folders a project needs to Claude Code's `permissions.additionalDirectories`. These are other members of a group with "Allow agents to edit across this group" turned on, the project's own extra folders, and a worktree's main checkout. Add extra folders in the project's Settings under "Allow agents to edit other folders". Claude Code is the supported agent.
- Folders go to the project's untracked `.claude/settings.local.json` when Claude Code reads it there. Otherwise they go to your user settings, but only after you agree in Settings → Sync. Automatic changes only the entries it wrote, and it does not re-add one you deleted. Only folders inside your home folder are granted. Folders that hold Claude Code's or Automatic's own config are refused.
- Context.dev is a remote MCP server in Discover.
- Google Chrome's modern-web-guidance skill is featured in Discover in place of Code Review Excellence.

### Fixed

- Automatic keeps the key order of Claude Code settings files when it rewrites them.
- Gateway settings follow Claude Code's settings when `CLAUDE_CONFIG_DIR` moves them. Automatic clears the live settings first, and checks a move before it clears the old file.
- Editing a group description starts from the latest group text.

### Security

- rmcp is updated to 3.9 (RUSTSEC-2026-0457, RUSTSEC-2026-0462) and rusqlite to 0.41 (RUSTSEC-2026-0459).

## [1.41.0] - 2026-11-10

### Added

- The project editor shows problems, warnings and notices in one list under the project title, sorted by severity, with counts in its header. Before, up to nine separate banners stacked up. You can hide the list per project on this machine. It opens again when a new problem appears.
- Fly.io is a featured MCP server in Discover.

### Fixed

- Selecting Claude Code now adds `CLAUDE.local.md` to the managed `.gitignore` block. The file is yours, so git activity does not count it as agent config.
- The notice list ignores the previous project's checks when you switch projects. Fixing one problem no longer reopens a hidden list.
- Pending profile and context notices use plainer wording and readable buttons. Warning and problem text is darker in light themes.

## [1.40.2] - 2026-11-06

### Fixed

- On Windows, git and the other helper programs Automatic starts no longer open console windows. Before, the Summary reloaded git history each time the window gained focus, and each new console window took focus, so windows kept opening.
- On Windows, Automatic now detects agent and editor CLIs such as `claude`, `code` and `cursor`, and can open editors installed as `.cmd` shims. Before, every CLI showed as missing because stock Windows has no `which`.
- On Windows, CLI lookups use only absolute folders on PATH. A `code.cmd` placed in the app's working folder can no longer run when you open an editor.
- When git refuses a project folder that another user owns, such as a WSL path, a network share or an external drive, the Summary and worktree sync explain why. They show git's `safe.directory` command for you to copy, but only when the command is safe to paste into a shell. A project inside a larger repository names that repository. A repository at a drive, filesystem or share root gets a warning and no command.
- Long verbatim Windows project paths (`\\?\UNC\...`) now match the path git reports, so a `safe.directory` exception takes effect.

## [1.40.1] - 2026-11-05

### Fixed

- Worktree sync and the project Summary no longer run git filters, fsmonitor hooks or other programs named in git config when they read a repository. This covers filters set in your own git config, such as Git LFS, so a file a global filter tracks can show as changed in the Summary until git next checks it.
- Worktree sync and the Summary refuse git that is too old to read a repository safely, and say which version is needed. Before, the Summary showed git's usage text on git older than 2.26.

## [1.40.0] - 2026-11-04

### Added

- ThinkRail is a sync target. It shares Pi's files, and Pi and ThinkRail can sit on one project.
- Pi syncs commands to `.pi/prompts` and can receive user-level MCP servers in its agent folder, honouring `PI_CODING_AGENT_DIR`, including a value exported in your shell profile when Automatic is opened from the Dock.
- The project Summary shows git commit history in place of sync counts: recent commits, a 13-week calendar, and the branch and upstream state. Folders outside a repository leave the git cards out.
- Syncing a project also syncs its linked git worktrees, so ignored agent config reaches new worktrees. `automatic projects sync-worktree` syncs one on demand.

### Fixed

- Pi no longer receives legacy SSE servers, which it rejects. Sub-agents are written in the single-line form Pi reads, with Claude model aliases removed and tool names mapped.
- Removing Pi no longer deletes your own files in `.pi/`, such as `settings.json` and `extensions/`.
- Automatic ignores only the paths it writes in `.pi/`, not the whole folder. The next sync rewrites the managed `.gitignore` block in projects that use Pi, so your own `.pi/` files can be tracked.
- Sub-agents that Pi cannot restrict as written are refused, not widened. The project's problems list shows refused sub-agents, dropped tools and left-out SSE servers.
- Pi reads only the exact `name` and `description` keys. Other spellings are written under the exact key with a warning. An `extensions` key with another spelling refuses the sub-agent.
- A Pi copy that cannot be removed no longer stops the project sync. The problems list names it.
- Folders inside a linked git worktree that uses relative paths now resolve to their project. Before, Automatic treated the worktree as a separate repository.

## [1.39.0] - 2026-11-03

### Added

- The project Summary panel shows sync status, activity and configuration charts. ([458a85e](https://github.com/velvet-tiger/automatic/commit/458a85e))
- App Updates in Settings links to the latest changelog and the GitHub issue form. ([0f81f73](https://github.com/velvet-tiger/automatic/commit/0f81f73), [214f7e5](https://github.com/velvet-tiger/automatic/commit/214f7e5))

### Fixed

- The Summary panel refreshes its activity and shows the correct sync, history and theme states. Its loading and calendar states are clearer, and the last sync line wraps. ([58f8a91](https://github.com/velvet-tiger/automatic/commit/58f8a91), [2b5305e](https://github.com/velvet-tiger/automatic/commit/2b5305e), [61a22a4](https://github.com/velvet-tiger/automatic/commit/61a22a4))
- Stale activity and memory loads no longer appear on the wrong project. ([61a22a4](https://github.com/velvet-tiger/automatic/commit/61a22a4), [7c11b5a](https://github.com/velvet-tiger/automatic/commit/7c11b5a))
- The App Updates row wraps on narrow windows. ([10c82f4](https://github.com/velvet-tiger/automatic/commit/10c82f4))

## [1.38.0] - 2026-11-03

### Added

- Project updates run on a background queue. The task log shows their progress, and an interrupted update is repaired on the next start. ([9edbf7e](https://github.com/velvet-tiger/automatic/commit/9edbf7e), [4aae75f](https://github.com/velvet-tiger/automatic/commit/4aae75f), [f7b6a47](https://github.com/velvet-tiger/automatic/commit/f7b6a47))
- Automatic creates an Automatic Defaults profile on install and update. ([6f5924b](https://github.com/velvet-tiger/automatic/commit/6f5924b))
- Claude Code can use a custom gateway. The Cloudflare AI Gateway token is kept in the secret store. ([786f427](https://github.com/velvet-tiger/automatic/commit/786f427), [d8983a1](https://github.com/velvet-tiger/automatic/commit/d8983a1))
- Profiles and group contexts now need to be confirmed on each checkout. The editor and the import dialog ask about pending profiles, and a listed checkout has a Join group action. ([168ec7c](https://github.com/velvet-tiger/automatic/commit/168ec7c), [452e0cd](https://github.com/velvet-tiger/automatic/commit/452e0cd), [62f5895](https://github.com/velvet-tiger/automatic/commit/62f5895), [757da3b](https://github.com/velvet-tiger/automatic/commit/757da3b))
- Importing a project shows which library entries it uses and offers read-only mode. ([7a75454](https://github.com/velvet-tiger/automatic/commit/7a75454))
- The MCP server limits context and project reads to the folder it serves. It falls back to client roots when needed. A project an agent registers is held until you keep it. ([8c89683](https://github.com/velvet-tiger/automatic/commit/8c89683), [d577967](https://github.com/velvet-tiger/automatic/commit/d577967), [9fce608](https://github.com/velvet-tiger/automatic/commit/9fce608))
- agentgateway is a featured MCP server. ([0b99925](https://github.com/velvet-tiger/automatic/commit/0b99925))

### Fixed

- Sync and drift detection refuse to write or read through links that leave the project. They also refuse unsafe project file names and custom asset names. ([af34748](https://github.com/velvet-tiger/automatic/commit/af34748), [124b282](https://github.com/velvet-tiger/automatic/commit/124b282), [3d9c45e](https://github.com/velvet-tiger/automatic/commit/3d9c45e))
- Codex agent files escape every value they write. Adopting an agent file refuses lossy merges and keeps other files in step. ([ba0c40a](https://github.com/velvet-tiger/automatic/commit/ba0c40a), [cbf0722](https://github.com/velvet-tiger/automatic/commit/cbf0722), [a72097d](https://github.com/velvet-tiger/automatic/commit/a72097d))
- Copilot agent and command files use their own `.agent.md` and `.prompt.md` names when adopted or rebuilt. Rebuild never deletes a file it cannot read. ([1eefaa3](https://github.com/velvet-tiger/automatic/commit/1eefaa3), [c0d648e](https://github.com/velvet-tiger/automatic/commit/c0d648e), [02a048f](https://github.com/velvet-tiger/automatic/commit/02a048f))
- An unreadable group file no longer releases member entries or drops joined group profiles. A damaged group can be deleted. ([f6615f9](https://github.com/velvet-tiger/automatic/commit/f6615f9), [65a93da](https://github.com/velvet-tiger/automatic/commit/65a93da), [0111dd9](https://github.com/velvet-tiger/automatic/commit/0111dd9))
- Skill registry snapshots and the profile contribution record stay out of the committed project config. ([23e809d](https://github.com/velvet-tiger/automatic/commit/23e809d), [9859162](https://github.com/velvet-tiger/automatic/commit/9859162))
- A source clone that fails or is left off its pin is discarded. A lost clone is repaired on update, and errors name the clone path. ([0230704](https://github.com/velvet-tiger/automatic/commit/0230704), [0958c3d](https://github.com/velvet-tiger/automatic/commit/0958c3d), [1b54906](https://github.com/velvet-tiger/automatic/commit/1b54906))
- Project saves from the wizard and the editor keep their order. ([6190723](https://github.com/velvet-tiger/automatic/commit/6190723), [4c75420](https://github.com/velvet-tiger/automatic/commit/4c75420))
- Drift detection reports the managed `.gitignore` block. ([9eb7cb7](https://github.com/velvet-tiger/automatic/commit/9eb7cb7))

## [1.37.0] - 2026-10-27

### Added

- The Open in menu on a project can open the project folder in Terminal. ([eacffae](https://github.com/velvet-tiger/automatic/commit/eacffae))

### Changed

- The MCP server uses rmcp 3.6. A test now compares every tool name, description and schema with a stored list, so a dependency update cannot change the tool contract unnoticed. ([0c01d41](https://github.com/velvet-tiger/automatic/commit/0c01d41)), ([acbc4c5](https://github.com/velvet-tiger/automatic/commit/acbc4c5))

### Fixed

- After a restart, a slow shell profile no longer leaves Automatic with a minimal PATH. The app now falls back to common install folders and tries again when a tool such as `pnpm` is missing. ([3d50b2d](https://github.com/velvet-tiger/automatic/commit/3d50b2d))
- Only LLM provider ids can read credentials from the secret store. The secret store also holds MCP OAuth tokens and cloud account tokens. ([f9c75f0](https://github.com/velvet-tiger/automatic/commit/f9c75f0))
- The zip library is upgraded to version 9. This fixes RUSTSEC-2026-0367, RUSTSEC-2026-0368 and RUSTSEC-2026-0369. ([4d1feb3](https://github.com/velvet-tiger/automatic/commit/4d1feb3))
- The bundled `automatic` skill now matches the MCP server. It names the right server and lists the rule, hook, credential and related-project tools. ([5d3b191](https://github.com/velvet-tiger/automatic/commit/5d3b191))

## [1.36.0] - 2026-10-20

### Added

- Find Projects searches a folder for agent projects and adds them in bulk. A folder that already has an Automatic config can be imported as it is. ([0b421ff](https://github.com/velvet-tiger/automatic/commit/0b421ff), [27a310f](https://github.com/velvet-tiger/automatic/commit/27a310f))
- First run offers to find and add your existing projects. ([5ff3848](https://github.com/velvet-tiger/automatic/commit/5ff3848))
- A project can be set to read-only on one machine. Automatic then does not write to its folder. Reads and drift checks no longer write to project folders either. ([d4afa90](https://github.com/velvet-tiger/automatic/commit/d4afa90), [5866f59](https://github.com/velvet-tiger/automatic/commit/5866f59))
- Skills can be imported from Agent Plugin packages. The import only creates new entries and never overwrites an existing one. ([8da0a0b](https://github.com/velvet-tiger/automatic/commit/8da0a0b))
- The new-project wizard has steps for the project group, profile, tools and settings. ([196f278](https://github.com/velvet-tiger/automatic/commit/196f278))
- A profile can be attached to several projects at once. ([21b0708](https://github.com/velvet-tiger/automatic/commit/21b0708))
- The install dialog for a remote source shows library conflicts and asks you to confirm each one. It also offers collections. ([5b44953](https://github.com/velvet-tiger/automatic/commit/5b44953), [d1f6cdd](https://github.com/velvet-tiger/automatic/commit/d1f6cdd))
- Every app bundle ships third-party licence notices. ([61bffe2](https://github.com/velvet-tiger/automatic/commit/61bffe2))
- The sidebar theme switcher is shown in release builds. ([86fa30f](https://github.com/velvet-tiger/automatic/commit/86fa30f))

### Changed

- The Start section is gone. Automatic opens on Projects. ([e2801d3](https://github.com/velvet-tiger/automatic/commit/e2801d3))
- The bundled library is now v0.2.2. ([f570f83](https://github.com/velvet-tiger/automatic/commit/f570f83))
- Branch test builds run in a workflow that has no secrets. Release workflow actions are pinned. ([94c6700](https://github.com/velvet-tiger/automatic/commit/94c6700), [ddfe5af](https://github.com/velvet-tiger/automatic/commit/ddfe5af))

### Fixed

- A secret store that cannot be read is no longer treated as "nothing stored". Automatic now reports the failure and tells you when a retry did not reach the store. On Linux, the keyring unlock prompt is bounded and never shown to agents. ([3ecf1a7](https://github.com/velvet-tiger/automatic/commit/3ecf1a7), [3b866f1](https://github.com/velvet-tiger/automatic/commit/3b866f1))
- Removing a remote source now removes the resources it installed from the library, projects, profiles and global MCP config. It only removes entries the source owns. ([091282f](https://github.com/velvet-tiger/automatic/commit/091282f), [e24a7a2](https://github.com/velvet-tiger/automatic/commit/e24a7a2), [941fd16](https://github.com/velvet-tiger/automatic/commit/941fd16))
- A remote source can no longer change a filled-in MCP server in a way that redirects a secret. ([39a3659](https://github.com/velvet-tiger/automatic/commit/39a3659), [eb7ab66](https://github.com/velvet-tiger/automatic/commit/eb7ab66))
- Cloud sync refuses to pull a skill whose name is only dots. ([d2cdb86](https://github.com/velvet-tiger/automatic/commit/d2cdb86))
- Renaming an MCP server keeps its provenance. A corrupt `source-provenance.json` no longer hides servers. Env values that start with `enc:v1` are blanked or refused by every registry writer. ([d2d272f](https://github.com/velvet-tiger/automatic/commit/d2d272f), [80a4c7f](https://github.com/velvet-tiger/automatic/commit/80a4c7f), [30c71b8](https://github.com/velvet-tiger/automatic/commit/30c71b8))
- Claude memory promotion finds the right project folder, keeps its state per project, and refuses symlinked or ambiguous folders and corrupt stores. The panel asks you to confirm a promotion. ([c507cce](https://github.com/velvet-tiger/automatic/commit/c507cce), [932c97b](https://github.com/velvet-tiger/automatic/commit/932c97b), [4ba81b7](https://github.com/velvet-tiger/automatic/commit/4ba81b7))
- A failed drift or problems check now shows as failed instead of being hidden. ([7c53ce5](https://github.com/velvet-tiger/automatic/commit/7c53ce5))
- Project discovery stores plain drive paths on Windows. ([fb03c4e](https://github.com/velvet-tiger/automatic/commit/fb03c4e))
- Dropdown menus open upward near the bottom of a scroll area. Locked list rows stay aligned. The wizard's Cancel button no longer overlaps the step indicator. ([f8102c7](https://github.com/velvet-tiger/automatic/commit/f8102c7), [1906707](https://github.com/velvet-tiger/automatic/commit/1906707), [8414ce0](https://github.com/velvet-tiger/automatic/commit/8414ce0))

## [1.35.1] - 2026-10-14

### Added

- A new `automatic_set_mcp_server_enabled` tool lets an agent enable or disable one of a project's MCP servers. It refuses the `automatic` server, a server the project does not use, and a server that an attached profile provides. Run `automatic_sync_project` afterwards. ([1f3508c](https://github.com/velvet-tiger/automatic/commit/1f3508c))
- Codex supports the Interrupt hook event. The Hooks event picker offers it, and sync writes it to `.codex/hooks.json`. ([b96ded7](https://github.com/velvet-tiger/automatic/commit/b96ded7))
- The Pi agent now shows a note about MCP servers. The `pi-mcp-adapter` blocks project servers until you approve them in Pi, so a synced server may not start until then. ([0981712](https://github.com/velvet-tiger/automatic/commit/0981712))

### Changed

- The task log is stored in SQLite at `~/.automatic/task_log.db`. An existing `task_log.json` is imported once and renamed to `task_log.json.migrated`. ([1b6b457](https://github.com/velvet-tiger/automatic/commit/1b6b457))
- The bundled library is now v0.2.1. Its rules tell agents to fix a defect they find instead of reporting it and leaving it open. ([adc92e5](https://github.com/velvet-tiger/automatic/commit/adc92e5))
- Debug builds keep secrets in `~/.automatic-dev/dev-secrets.json` instead of the OS keychain. Release builds still use the keychain. This is for developers only. ([b3a9681](https://github.com/velvet-tiger/automatic/commit/b3a9681))

### Fixed

- Project sync no longer lets a project's agent files overwrite a saved MCP server. A repository's `.mcp.json` could replace a saved server's URL and headers, and every project that used the server picked up the change. A discovered server is now added only under a name the registry does not hold. A hand edit to a server in an agent file is no longer copied back. Sync writes the saved config over it. ([92d4d5b](https://github.com/velvet-tiger/automatic/commit/92d4d5b))
- The GitHub server from Discover now installs with its `Authorization` header. The token stays in an environment variable and is never written to disk. Sync rewrites the variable reference for Cursor, OpenCode and Codex. The server editor shows which variables a header uses. ([17fedb0](https://github.com/velvet-tiger/automatic/commit/17fedb0))
- A failed read of an MCP server config is no longer treated as a missing server. A locked keychain or a denied prompt used to make cloud sync delete the server from the cloud library, make project sync drop it from agent files, and make a pull save empty values over stored secrets. These cases now stop with an error that names the server. A failed registry listing stops the same way. Sync checks the registry before it changes any file. ([ee23394](https://github.com/velvet-tiger/automatic/commit/ee23394), [95147d5](https://github.com/velvet-tiger/automatic/commit/95147d5), [3a166e0](https://github.com/velvet-tiger/automatic/commit/3a166e0))
- A failed cloud sync write no longer causes data loss. Before, the next sync could delete the asset from the cloud library or upload the older local copy over the newer one. ([6ef58f9](https://github.com/velvet-tiger/automatic/commit/6ef58f9))
- A denied or locked keychain can no longer replace the env-encryption key. This used to leave every encrypted MCP server value unreadable. A decrypt with no stored key now reports the missing key and creates nothing. ([2a5808b](https://github.com/velvet-tiger/automatic/commit/2a5808b), [0daef59](https://github.com/velvet-tiger/automatic/commit/0daef59))
- On Linux, secrets are stored in the Secret Service over D-Bus. The kernel keyring was emptied on reboot, which lost the env-encryption key, API keys and OAuth tokens. Secrets in the old store are copied across when they are read. If the Secret Service is missing, the error says what to set up. ([cc43182](https://github.com/velvet-tiger/automatic/commit/cc43182))
- Revoking an MCP server's OAuth token now also deletes its client id and refresh token. A failed delete stops the revoke, so you can retry. ([055add8](https://github.com/velvet-tiger/automatic/commit/055add8), [61b98e5](https://github.com/velvet-tiger/automatic/commit/61b98e5))
- A server config found in a project file can no longer carry an env value that looks like ciphertext. Such a value is stored as empty. Before, it made cloud sync and that project's sync fail until you deleted the server. ([27f1c06](https://github.com/velvet-tiger/automatic/commit/27f1c06))
- An MCP server's OAuth token is now stored under the server's name and its URL, so the token is only sent to the URL it was issued for. Deleting a server deletes its OAuth token and credentials. Renaming it moves them. Saving it with another URL deletes them. Before, a new server created under a deleted server's name looked signed in and was sent the old token. A token from an older version moves to the new entry the first time it is used at the server's saved URL. If you go back to an older version, sign in to the server again. ([dc1f628](https://github.com/velvet-tiger/automatic/commit/dc1f628), [b0fe6a6](https://github.com/velvet-tiger/automatic/commit/b0fe6a6), [1284a3b](https://github.com/velvet-tiger/automatic/commit/1284a3b))
- Installing from a remote source now checks the repository name, the resource names and the manifest paths. A manifest could name a resource such as `../../../x` and write a file outside the library, or point at a file outside the clone. A name that ends with a dot is refused, because Windows drops the dot. ([56e6694](https://github.com/velvet-tiger/automatic/commit/56e6694), [b3db806](https://github.com/velvet-tiger/automatic/commit/b3db806), [784a7d6](https://github.com/velvet-tiger/automatic/commit/784a7d6))
- On Linux, a locked keyring no longer makes a stored secret look missing, which could have replaced the env-encryption key. The old kernel keyring copy is removed once the Secret Service holds the value. Two copies of Automatic that start together no longer race while they move a secret. ([3d718c6](https://github.com/velvet-tiger/automatic/commit/3d718c6), [80b24b4](https://github.com/velvet-tiger/automatic/commit/80b24b4))
- The OpenCode restart banner on the MCP Servers page stays dismissed. ([da9f039](https://github.com/velvet-tiger/automatic/commit/da9f039))

## [1.34.0] - 2026-10-07

### Added

- Edits to a saved project now save on their own. This covers rules, commands, sub-agents, hooks, agents, agent options, contexts, project settings and the project folder. Skills and MCP servers already saved on change. An open inline editor holds the save until you finish with it. The create wizard still waits for you to finish it. Two things still wait for Save: the changes Automatic detects when you open a project, and a template's pending instruction content. ([b7f83f4](https://github.com/velvet-tiger/automatic/commit/b7f83f4))

### Changed

- The bundled library is now v0.2.0. It has a rewritten `automatic-security-review` skill, a new `automatic-qa-review` skill and a new `automatic-workflow` rule. The `automatic-general` rule now tells agents never to stop a running server without permission. ([3918529](https://github.com/velvet-tiger/automatic/commit/3918529))

### Fixed

- Deleting a rule now removes it from every template. Before, a template that still listed the rule put it back into each project it was applied to, where it showed as a row with no content. Applying a template skips rules the library no longer holds. The template editor marks such a rule as "Missing" and lets you remove it. The project Rules panel marks it too. ([3d231f7](https://github.com/velvet-tiger/automatic/commit/3d231f7))

## [1.33.0] - 2026-10-06

### Added

- The MCP server editor checks servers that run through `docker run` or `podman run`. It reports a missing `-i` as an error, because the server exits as soon as it starts. It warns about a missing `--rm`, a `-t` flag, and variables passed with `-e` that are not set. One button adds `-i` and `--rm`. Save is blocked while there are errors unless you tick "Save anyway". Adding a server from Discover, a pasted config or a project recommendation asks you to confirm when the config has errors. ([90653dc](https://github.com/velvet-tiger/automatic/commit/90653dc))
- The MCP Servers list marks every stored server that has an error or a warning. Stored servers are not changed. ([90653dc](https://github.com/velvet-tiger/automatic/commit/90653dc))
- For the GitHub Docker image, the editor offers a switch to GitHub's official remote server, which needs no Docker. ([90653dc](https://github.com/velvet-tiger/automatic/commit/90653dc))

### Changed

- A Docker MCP server with errors is no longer written to agent config files. The project's problems list names each server that was left out and says why. The `automatic_sync_project` tool reports the same. A server that Automatic imported from your own agent config file is still synced and shows a warning instead. ([90653dc](https://github.com/velvet-tiger/automatic/commit/90653dc))
- Discover adds a server's remote endpoint when it offers both a remote and a local option. This applies to GitHub, Supabase and Chrome Browser Automation. ([90653dc](https://github.com/velvet-tiger/automatic/commit/90653dc))

### Fixed

- The GitHub server in Discover was stored as `docker run` with no `-i`, no `--rm` and no token. It never connected, and every launch by an agent left a stopped container behind. Discover now adds the remote GitHub server, and the local option has the correct flags and asks for a token. If you added the old version, your next sync removes it from your agent config files and lists it under the project's problems. Open it under MCP Servers and apply the fix or switch to Remote. Automatic does not delete the stopped containers. To remove them, run `docker rm $(docker ps -aq --filter status=exited --filter ancestor=ghcr.io/github/github-mcp-server:0.31.0)`. ([90653dc](https://github.com/velvet-tiger/automatic/commit/90653dc))
- The MCP Toolbox for Databases entry in Discover no longer offers a one-click add. The server needs a tools file that you write yourself, so the entry now links to its documentation. ([90653dc](https://github.com/velvet-tiger/automatic/commit/90653dc))

## [1.32.0] - 2026-10-06

### Added

- Project groups can list profiles. Every project in the group receives them. A profile that comes from a group shows a "From group" badge in the project's Profiles panel, and you can only detach it at the group. The Library profile page shows which groups use it. The MCP profile attach and detach tools take an optional group. ([6b2d5b6](https://github.com/velvet-tiger/automatic/commit/6b2d5b6))
- The asset security scanner has nine new warning rules: conversation exfiltration, behaviour manipulation, refusal suppression, prompt leakage, memory poisoning, credential harvesting, file enumeration, remote code fetch and obfuscated execution. The patterns are adapted from NVIDIA SkillSpector (Apache-2.0). These rules warn only and never block an asset. The hidden-character rule now also catches the bidi isolate characters U+2066 to U+2069. ([3767e24](https://github.com/velvet-tiger/automatic/commit/3767e24))

### Changed

- The drift window uses the same side-by-side diff as the conflict window. Before, it showed a unified diff with the colours inverted. Automatic is on the left and the file on disk is on the right. The drift window has a new "Overwrite with Automatic (re-sync)" button. ([6d4ab5b](https://github.com/velvet-tiger/automatic/commit/6d4ab5b))

### Fixed

- A user-level MCP conflict now shows as one problem across all agents, with a fix step for each agent that names its own config file. Agents with no project-level MCP config, such as Cline, are skipped. ([0439576](https://github.com/velvet-tiger/automatic/commit/0439576))
- In Silent mode, Automatic now warns about servers left in root agent MCP files that the project no longer manages. It names each file and server to delete. ([0439576](https://github.com/velvet-tiger/automatic/commit/0439576))
- On macOS 27 the window buttons sit on the centre line of the top bar again, and the sidebar toggle no longer crowds them. ([ddde5d2](https://github.com/velvet-tiger/automatic/commit/ddde5d2))

## [1.31.0] - 2026-09-29

### Added

- Removing an agent from a project now asks what to do with its files. Remove deletes everything the agent uses in the project, including its own folders such as `.claude/` and `.junie/` and its own instruction file such as `CLAUDE.md`. Keep stops syncing the agent and leaves every file where it is. Before you confirm, the dialog lists each path it will delete and each shared file it will leave for your other agents. ([41829f2](https://github.com/velvet-tiger/automatic/commit/41829f2))
- The library's sub-agent editor has separate fields for name, description, tools, model and colour, and its own editor for the prompt. Any other front matter goes in an Other settings box. Fields you don't touch are saved exactly as they were. The read-only view shows the same fields. ([5d9e796](https://github.com/velvet-tiger/automatic/commit/5d9e796), [029cb93](https://github.com/velvet-tiger/automatic/commit/029cb93))
- Projects can share a name. Where names repeat, Automatic shows part of each project's folder path next to the name. A folder can still belong to only one project.
- Hold Option (Alt on Windows and Linux) while dragging a project in the sidebar to add it to another group and keep it in its current one. A plain drag still moves it. ([987cf79](https://github.com/velvet-tiger/automatic/commit/987cf79))

### Changed

- Syncing a project only ever touches the agents listed in Automatic. It no longer adds agents it finds on disk, and it no longer imports skills or MCP servers from agents you haven't selected. Only creating a new project from an existing folder picks up the agents already there. Rebuild from disk also keeps your agent list. Add an agent first to rebuild it. Syncing a project with no agents now says that nothing was synced. ([08f6509](https://github.com/velvet-tiger/automatic/commit/08f6509), [4de0efb](https://github.com/velvet-tiger/automatic/commit/4de0efb))
- Automatic's MCP server now knows which project an agent is working in, so agents no longer pass the project name. Each agent config's `automatic` entry now holds the project id instead of its name. Configs that still name the project keep working and are not reported as out of sync. Your next sync rewrites them with the id, so `.mcp.json` and similar files change then.
- Sub-agent names must use lowercase letters, digits and hyphens, as skill names do. An existing sub-agent with another name can't be saved until you rename it. ([029cb93](https://github.com/velvet-tiger/automatic/commit/029cb93))
- Projects are stored in a new layout, and each project now has a permanent id. Each project keeps its settings in two files. `.automatic.json` in the project folder holds the configuration and the project's id, so you can commit it and share it with your team. `.automatic/project.json` holds details that only apply to this computer, such as the folder path, timestamps and sync records, and stays out of git. In silent mode the configuration file goes in `.automatic/silent/` so the project folder stays untouched. Project memory, features, groups, activity and dev servers are now stored by the project's id instead of its name, so renaming a project keeps them, and copies of the same repo share memory and features. The first launch after upgrading switches every project over at once. Each managed repo gains a new `.automatic.json` file: commit it. The old file is kept as `.automatic/project.legacy.json`, and the moved data is backed up in `~/.automatic/backups/`. Don't go back to an earlier version afterwards. Older versions would show internal keys as project names and lose track of memory, features and groups. The data and the backup stay on disk. ([a00eece](https://github.com/velvet-tiger/automatic/commit/a00eece), [4332bb2](https://github.com/velvet-tiger/automatic/commit/4332bb2), [0c191ba](https://github.com/velvet-tiger/automatic/commit/0c191ba), [bd14be4](https://github.com/velvet-tiger/automatic/commit/bd14be4))

### Fixed

- Removing Codex, Gemini, Zed or Copilot from a project now deletes only the MCP servers Automatic added. Servers you added yourself and every other setting in `.codex/config.toml`, `.gemini/settings.json`, `.zed/settings.json` and `.vscode/mcp.json` stay. The agent's folder is removed only if nothing is left in it. ([38cf773](https://github.com/velvet-tiger/automatic/commit/38cf773), [b882c08](https://github.com/velvet-tiger/automatic/commit/b882c08), [6b947d5](https://github.com/velvet-tiger/automatic/commit/6b947d5))
- Adding a project whose folder name matches another project no longer stops you. The Add Project wizard has a name field that follows the folder name until you edit it. ([46624f8](https://github.com/velvet-tiger/automatic/commit/46624f8), [a57a711](https://github.com/velvet-tiger/automatic/commit/a57a711))
- Agents are told to track features only on projects that use the Build tool. The feature-tracking instructions moved out of the Automatic service rule into a new "Build: Feature Tracking" rule, and the `automatic-features` skill now comes with the Build plugin. Both are added to a project when it has the Build tool and removed when it doesn't. Existing projects catch up the next time Automatic starts. On projects without Build, the feature tools now return an error instead of saving features nobody can see. ([ed11630](https://github.com/velvet-tiger/automatic/commit/ed11630))
- Duplicating a sub-agent gives the copy a `-copy` name instead of the original's name. ([029cb93](https://github.com/velvet-tiger/automatic/commit/029cb93))
- Saving or syncing a project writes its configuration in the same order every time, so it no longer shows changes when nothing changed. ([a00eece](https://github.com/velvet-tiger/automatic/commit/a00eece))
- A damaged project file, such as one left with merge-conflict markers, now shows an error. Before, Automatic replaced it with incomplete data. ([a00eece](https://github.com/velvet-tiger/automatic/commit/a00eece))

## [1.30.0] - 2026-09-25

### Added

- Agents can now link folders, files and web pages into a context through MCP. New tools `automatic_add_context_folder`, `automatic_add_context_web_page` and `automatic_remove_context_source`. Anything an agent links shows an "Added by an agent" label in the context editor. Choose Keep to accept it, or remove it. ([36d8c57](https://github.com/velvet-tiger/automatic/commit/36d8c57))
- A new setting in Settings > App decides which folders agents may link: only folders inside your projects (the default), any folder, or none. Hidden folders, your home folder, credential folders and system folders are always refused, and agents only get the default Markdown and text files. ([36d8c57](https://github.com/velvet-tiger/automatic/commit/36d8c57))
- The context editor now has tabs. Pages (or Sources for a cloud context), Linked material and Used by sit below the name and description, so they no longer fall below the fold. ([743d9d4](https://github.com/velvet-tiger/automatic/commit/743d9d4))
- The page editor now spans the full width of the context panel and fills most of the window height. It has Write and Preview tabs, and an Expand mode that fills the context drawer. ([9e3c509](https://github.com/velvet-tiger/automatic/commit/9e3c509))

### Fixed

- A long context description no longer pushes the summary column off screen in the contexts list. The full text shows on hover. ([f84cbb7](https://github.com/velvet-tiger/automatic/commit/f84cbb7))

### Security

- Web pages an agent links may only reach public internet addresses, on the first request and on every redirect, until you keep them. They are never served a downloaded copy of a page that was fetched for one of your own sources. Pages you add yourself can still point at local or private addresses. ([36d8c57](https://github.com/velvet-tiger/automatic/commit/36d8c57))

## [1.29.0] - 2026-09-24

### Added

- Agents can now create contexts and write their pages through MCP. New tools `automatic_create_context`, `automatic_write_context_page`, `automatic_move_context_page` and `automatic_delete_context_page` create a context, write a page by title and folder, and move or delete pages. Adding linked folders, files, web pages and cloud sources stays in the app, so only you decide which paths and addresses agents can read. ([9b0baf0](https://github.com/velvet-tiger/automatic/commit/9b0baf0))

### Changed

- The bundled `automatic` skill and service rule describe the new tools, and tell agents to write pages only when you ask or to record a decision you've agreed, and to update an existing page rather than add a near-duplicate. ([51da1a7](https://github.com/velvet-tiger/automatic/commit/51da1a7))

## [1.28.1] - 2026-09-24

### Security

- Context URL sources no longer follow a redirect from a public address to a private one. Before, a public page could redirect the fetch to your machine, your local network, or a cloud metadata address, and the reply was handed to an agent. Redirects are now checked hop by hop, and each request is pinned to the address that was checked. URLs you enter yourself can still point at local or private addresses, such as an intranet wiki. ([c51499e](https://github.com/velvet-tiger/automatic/commit/c51499e))

## [1.28.0] - 2026-09-24

### Added

- Contexts: reference material agents read on demand through the Automatic MCP server. A context holds pages you write, organised in folders, plus linked local folders and files, web pages, and sources from the Automatic cloud. You can also link a whole context from the web app. Nothing is copied into your projects. Create contexts in Library > Contexts. The editor saves every change on its own, and each linked item has a preview of what agents will read. Attach a context to a project from the project's new Contexts menu item, or to a project group so every project in it gets the context. ([fb831d9](https://github.com/velvet-tiger/automatic/commit/fb831d9), [e68e787](https://github.com/velvet-tiger/automatic/commit/e68e787))
- New MCP tools `automatic_list_contexts`, `automatic_read_context`, `automatic_list_context_entries`, `automatic_read_context_entry`, `automatic_attach_context` and `automatic_detach_context`. ([fb831d9](https://github.com/velvet-tiger/automatic/commit/fb831d9))

### Changed

- The bundled `automatic` skill and service rule now tell agents to check a project's contexts at the start of a session and to consult them before project-specific decisions. Projects pick this up on their next sync. ([ea7c07c](https://github.com/velvet-tiger/automatic/commit/ea7c07c))

### Removed

- The legacy per-project Context feature (`.automatic/context.json`), its project editor tab, and the `automatic_get_project_context` MCP tool. It went stale without notice and duplicated the instruction files. Existing `context.json` files are ignored, not deleted. ([d43f2c9](https://github.com/velvet-tiger/automatic/commit/d43f2c9))

## [1.27.2] - 2026-09-23

### Fixed

- Changing analytics, sync mode, or default agents on the App settings page no longer resets your other settings. The page used to write only those three fields, so the backend filled everything else with defaults. That wiped wizard completion, agent models, gateways, default agent options, and the library version. The page now reads the stored settings and merges its edits before saving, as the other settings pages do. ([29923b6](https://github.com/velvet-tiger/automatic/commit/29923b6))

## [1.27.1] - 2026-09-22

### Fixed

- Attaching a profile with no hooks no longer crashes the project. Profiles now normalise omitted empty arrays returned by `read_project_profile`, and the Attach Profile count renderer no longer trips on undefined hook lists. ([7a85d07](https://github.com/velvet-tiger/automatic/commit/7a85d07))
- Running Automatic in `mcp-proxy` or `mcp-serve` mode no longer steals the parent client's controlling tty. The startup PATH probe used to spawn `zsh -ilc` with the parent's stdin inherited; inside a Claude Code MCP subprocess that interactive shell called `tcsetpgrp` on Claude's real terminal and Claude's next stdin read stopped on SIGTTIN. Subprocess spawns now go through a `safe_command` helper that pins stdin, stdout, and stderr to `/dev/null` and calls `setsid` in a `pre_exec` hook so the child has no controlling terminal, and the PATH probe is skipped entirely on the `mcp-proxy` and `mcp-serve` code paths. ([587b209](https://github.com/velvet-tiger/automatic/commit/587b209))

## [1.27.0] - 2026-09-16

### Added

- Sync Cline subagents and file hooks. (603578e)
- Add an attach-profile toolbar button. (e615c8e)
- Adopt existing project resources for profiles. (9c0742d)

## [1.26.0] - 2026-09-15

### Added

- Live project profiles, the live counterpart of a project template. A profile holds the same library references (skills, MCP servers, providers, agents, sub-agents, commands, hooks, rules) but stays attached: saving it brings every attached project back in step and re-syncs it. Profiles write their entries into the project's own lists in `project.json`, so save, sync, drift, autodetect and propagation paths run unchanged. Only entries a profile added are owned by it; anything a project defines itself is never blocked or removed and survives a detach. Deleting or renaming a library asset prunes it from profiles as well as projects. The Library gains a Profiles page, the project editor gains a Profiles sub-tab under Configuration, and inherited entries across the Skills, MCP, Rules, Hooks, Agents, Commands and Providers tabs carry a "Profile: name" badge with their remove and toggle controls hidden. New MCP tools `automatic_list_profiles`, `automatic_read_profile`, `automatic_attach_profile` and `automatic_detach_profile` are documented in the bundled `automatic` skill and service rule. Not yet covered: cloud sync of profile files, the automatic-cli port, and rule migrations walking profile files. ([0753ae2](https://github.com/velvet-tiger/automatic/commit/0753ae2))

## [1.25.0] - 2026-09-10

### Added

- New MCP tool `automatic_register_project`, so an agent can register a new project in Automatic without opening the app. Takes a unique project name and an absolute path to an existing directory, plus an optional description and agent tool ids (e.g. `claude`, `cursor`, `codex`). When agents are passed, their config files are synced into the directory immediately, mirroring the Add Project wizard. Duplicate names, directories already registered to another project, and unregistered on-disk `.automatic/project.json` configs are all refused before any state is written, so a rejected call never leaves a half-registered project; orphan configs are left untouched for import via the app. Covered by nine new unit tests, and documented in the bundled `automatic` skill and service rule. ([fed2142](https://github.com/velvet-tiger/automatic/commit/fed2142))
- MCP Setup card in the Tools section with copyable config snippets for Claude Code, Claude Desktop, Cursor, Codex CLI, and OpenCode, covering tools Automatic does not configure automatically. ([208791d](https://github.com/velvet-tiger/automatic/commit/208791d))

### CI

- The release workflow now publishes the GitHub release once every asset, including `latest.json`, has been uploaded, with the matching CHANGELOG entry as the release body. Releases previously stayed in draft. ([7822482](https://github.com/velvet-tiger/automatic/commit/7822482))

### Documentation

- Added `docs/agent-update-checks.md`, the log for the weekly agent vendor-source review, with one row per agent and a findings note. Linked from the docs index under Agent Reference. ([82fc266](https://github.com/velvet-tiger/automatic/commit/82fc266))

## [1.24.0] - 2026-09-08

### Added

- Library MCP servers and instructions can be renamed in place. The on-disk config file moves with the name, provenance follows, and built-in servers stay locked. ([1b39f6f](https://github.com/velvet-tiger/automatic/commit/1b39f6f))
- Antigravity project MCP now writes to `.agents/mcp_config.json`, the path Antigravity actually reads. ([27f0757](https://github.com/velvet-tiger/automatic/commit/27f0757))
- Claude Code's hook event picker includes `DirectoryAdded`, `PreModelSwitch`, and `PostModelSwitch`. ([e09d375](https://github.com/velvet-tiger/automatic/commit/e09d375))
- Warp project MCP now writes to `.warp/.mcp.json`. ([a49aa28](https://github.com/velvet-tiger/automatic/commit/a49aa28))

### Fixed

- Managed remote servers in the global MCP set no longer show as "Out of sync". ([97eee2d](https://github.com/velvet-tiger/automatic/commit/97eee2d))
- Dev-server form fields no longer auto-capitalise names and commands. ([5d557be](https://github.com/velvet-tiger/automatic/commit/5d557be))
- ⚠️ Z Code MCP config is written under the nested `mcp.servers` key. The previous top-level `mcpServers` shape is what the settings paste box accepts, not what the file parser loads. Existing `.zcode/config.json` and `~/.zcode/cli/config.json` files are rewritten on the next sync. ([bbf964c](https://github.com/velvet-tiger/automatic/commit/bbf964c))
- GitHub Copilot `.vscode/mcp.json` stdio entries now include `"type": "stdio"`, which VS Code's schema requires. ([581f41f](https://github.com/velvet-tiger/automatic/commit/581f41f))
- The group chip in the project title bar navigates to that group. ([0dc7db0](https://github.com/velvet-tiger/automatic/commit/0dc7db0))
- Placeholder text contrast meets WCAG AA in every theme. ([90c0b50](https://github.com/velvet-tiger/automatic/commit/90c0b50))
- Sidebar selection stays on the open project after a rename and after importing an orphan. ([7174f1d](https://github.com/velvet-tiger/automatic/commit/7174f1d))
- Disabled plugin rows keep the same styling as enabled ones. ([1ed2cee](https://github.com/velvet-tiger/automatic/commit/1ed2cee))
- Sync creates parent directories before writing nested instruction snapshots, so split instruction files no longer fail when the folder is missing. ([812a751](https://github.com/velvet-tiger/automatic/commit/812a751))
- The "MCP also configured at user scope" warning clears when the server is removed from the project's managed list. Silent mode never writes root `.mcp.json`, so a leftover file on disk can no longer keep the banner alive. ([8d0c4e1](https://github.com/velvet-tiger/automatic/commit/8d0c4e1))

## [1.23.1] - 2026-08-26

### Fixed

- The 44px `data-tauri-drag-region` strip added to the AssetDrawer panel in 1.23.0 covered the drawer's own header, so Save, Duplicate, Edit, the close X, and every title/machine-name input across Rules, Instructions, Templates, MCP Servers, Hooks, and Tools were unclickable. The panel-side strip has been removed; the scrim strip stays, so the window still drags from the uncovered left area while a drawer is open.

## [1.23.0] - 2026-08-26

### Added

- Providers now has an MCP tab where a registry MCP server can be assigned to an agent globally, so its tools are available in every chat or session regardless of project. State lives in a dedicated `~/.automatic/global_mcp.json` (selection plus an ownership set), and a shared entry-level JSON merge preserves foreign entries byte-for-byte, refuses malformed targets, and skip-writes when the bytes are unchanged. Codex TOML gets a section-splice writer that keeps comments and non-managed `[mcp_servers.*]` blocks intact. Sixteen agents opt in via a new `AgentCapabilities.global_mcp_servers` flag; Goose (YAML) and Pi (no native MCP) stay deferred. The `McpUserScopeConflict` project problem now suppresses names Automatic manages globally (identical bytes on both scopes, no drop-tools hazard) and still fires on foreign global entries. ([0e59330](https://github.com/velvet-tiger/automatic/commit/0e59330))

### Changed

- The remote-MCP OAuth banner no longer asserts "This server requires OAuth" for every remote server without a stored token. When credentials have already been supplied via an Authorization header the banner is inappropriate; the copy is now framed as an available option rather than a requirement. ([80d5792](https://github.com/velvet-tiger/automatic/commit/80d5792))

### Fixed

- Enabling a plugin from Settings while a project was open now adds its top-level tab (Build, Servers, etc.) to the project editor sidebar immediately, instead of only after switching projects. `usePlugin`'s refresh dispatches a `plugins-updated` window event, and `ProjectEditor` reloads its tool entries when it fires. ([4e27a56](https://github.com/velvet-tiger/automatic/commit/4e27a56))
- The MCP servers panel treated any agent that carries an `mcp_note` as "MCP not configurable via Automatic". Z Code and OpenCode ship informational notes but are writable, so they were mislabelled. The manual-MCP callout now keys off `capabilities.mcp_servers`, falling back to the note heuristic only when capabilities are absent. ([79b431d](https://github.com/velvet-tiger/automatic/commit/79b431d))
- Corrected several stale global MCP discovery paths and notes: Warp now reads `~/.warp/.mcp.json` with an updated in-app approval note; GitHub Copilot reads the VS Code profile's `User/mcp.json` first, then the Copilot CLI's `~/.copilot/mcp-config.json`, keeping the previous path as a fallback; Z Code additionally reads the CLI config's vendor-documented nested `mcp.servers` shape via a shared `discover_mcp_servers_from_json_at` helper. No capability flips and no write-path changes. ([4301fd6](https://github.com/velvet-tiger/automatic/commit/4301fd6))
- The Recently Added rows in library sections no longer draw stray bullet markers at the left edge; the `<li>` label and divider rendered inside a `<td>` (not a `<ul>`), so the browser was adding default list dots. ([af15a93](https://github.com/velvet-tiger/automatic/commit/af15a93))
- A drawer's scrim and panel covered the app's top-bar drag region, leaving the window undraggable while a drawer was open. Slim `data-tauri-drag-region` strips at the top of the scrim and panel keep the top ~11px draggable across the whole width. ([748a44d](https://github.com/velvet-tiger/automatic/commit/748a44d))

## [1.22.0] - 2026-08-25

### Added

- Sidebar layout variant for the primary project navigation (Summary, Instructions, Rules, etc.), with a matching Appearance setting to switch between horizontal tabs and the sidebar. Sidebar is now the default; a saved preference is honoured either way. ([c0d3c34](https://github.com/velvet-tiger/automatic/commit/c0d3c34))

### Changed

- Activity list in the project editor is quieter: the per-event colour dot and bordered card are replaced with a subtle filled surface and faint row dividers, so the list reads as its own section without competing with the rest of the summary page. ([b49c149](https://github.com/velvet-tiger/automatic/commit/b49c149))

### Fixed

- The sidebar's active-project indicator now tracks the actually-open project instead of leaving a stale group filter highlighted. Opening a project directly (for example, from the sidebar's Other Projects list) previously never cleared `activeGroupFilter`; the open project name is now lifted from `Projects.tsx` up to `App.tsx` and used to highlight the correct row. ([2f7174e](https://github.com/velvet-tiger/automatic/commit/2f7174e))
- Hover metrics on project cards now ease open with a grid-rows height transition instead of snapping the row of cards downward. ([f2483f1](https://github.com/velvet-tiger/automatic/commit/f2483f1))

### CI

- Release builds now check out the `automatic-library` git submodule so bundled default assets are present in packaged releases. ([8f7ba9b](https://github.com/velvet-tiger/automatic/commit/8f7ba9b))

### Documentation

- Removed the "Good Coding Patterns" section from `AGENTS.md`. ([b0941c0](https://github.com/velvet-tiger/automatic/commit/b0941c0))

## [1.21.0] - 2026-08-23

### Added

- External content library. Skills, rules, instructions, and sub-agents now load from the `automatic-library` git submodule at runtime instead of being compiled in one file at a time via `include_str!`. The library carries its own semver version (`automatic-library/VERSION`); the app polls for newer releases, downloads them with minisign signature verification, and applies them in the background. On-disk install locations and behaviour are unchanged. Redundant bundled assets removed from `src-tauri/assets/`. ([434cf14](https://github.com/velvet-tiger/automatic/commit/434cf14), [da81e4d](https://github.com/velvet-tiger/automatic/commit/da81e4d), [45e7f89](https://github.com/velvet-tiger/automatic/commit/45e7f89), [9d3fafe](https://github.com/velvet-tiger/automatic/commit/9d3fafe), [46e613f](https://github.com/velvet-tiger/automatic/commit/46e613f))
- Group-aware project overview and sidebar. Projects belonging to a project group now show group context in both the sidebar and project overview. ([62d5f23](https://github.com/velvet-tiger/automatic/commit/62d5f23))
- Dev Servers plugin now stacks detected URLs in a vertical list below the server row, each with its own open link and stop button. Falls back to `http://localhost:<port>` when no URL was detected from stdout. ([bfe4ce8](https://github.com/velvet-tiger/automatic/commit/bfe4ce8))

### Changed

- Quieter project summary and editor chrome with softer visual weight across the workspace UI. ([92de561](https://github.com/velvet-tiger/automatic/commit/92de561), [a293017](https://github.com/velvet-tiger/automatic/commit/a293017))

### Fixed

- Library update candidates are now compared against the installed version, not the bundled version. A library already updated on disk could previously be re-downloaded if the bundled version was older. ([99fd480](https://github.com/velvet-tiger/automatic/commit/99fd480))

## [1.20.1] - 2026-08-18

### Fixed

- The expanded dev-server log pane no longer pins itself to the bottom on every poll, so you can scroll back through earlier output while the server is still writing. Auto-follow only re-engages when you scroll back to (or within 8px of) the bottom. Added a Copy button that copies the full captured output to the clipboard. ([e353756](https://github.com/velvet-tiger/automatic/commit/e353756))

## [1.20.0] - 2026-08-17

### Added

- New agent tool: Kimi Code (Moonshot AI's coding CLI, www.kimi.com/code). Syncs project instructions to the shared `AGENTS.md`, skills to the cross-tool `.agents/skills/` hub Kimi reads natively, MCP servers to a dedicated `.kimi-code/mcp.json` under `mcpServers` (stdio, HTTP, and SSE transports), and sub-agents to `.kimi-code/agents/`. Commands and hooks are deliberately not synced this release: Kimi's slash-command surface overlaps with skills (`/skill:<name>`), and hooks are documented only at the user scope (`~/.kimi-code/config.toml`), which project sync must not touch. ([ffa8a2c](https://github.com/velvet-tiger/automatic/commit/ffa8a2c))
- New agent tool: Z Code (Z.ai's desktop agentic development environment, zcode.z.ai). Syncs project instructions to the shared `AGENTS.md`, skills to `.zcode/skills/`, and MCP servers merged into the shared `.zcode/config.json` under `mcpServers` — the user's other config keys are preserved on both sync and removal. Hooks, commands, and sub-agents are deliberately not synced: Z Code ignores project-level hooks for security, and its workspace-level command/sub-agent paths are undocumented (sub-agents are beta at workspace scope). ([a96fcc1](https://github.com/velvet-tiger/automatic/commit/a96fcc1))
- Library sections (Instructions, Commands, Sub-Agents, Rules, Hooks, Tools, Providers, MCP Servers, Templates) now share the same table + drawer interface introduced for Skills, built on new shared components (`AssetTable`, `AssetDrawer`, `ProtectionBadge`, `useBulkSelection`) that replace ~900 lines of copy-pasted per-section code. Tools and Providers use a read-only variant (no create/delete, no bulk select) since neither is a CRUD list. Templates keeps its full composer inside the new drawer shell. ([3679cdb](https://github.com/velvet-tiger/automatic/commit/3679cdb))

### Fixed

- Adding a project against a directory that already contained `.automatic/project.json` no longer dead-ends with a refusal banner. The Add Project wizard pre-checks the directory via a new `inspect_project_directory` command; when it finds an orphan config (no registry entry pointing at the directory), a new dialog offers Import (adopt the on-disk config via `import_existing_project`), Remove and start fresh (wipe it via `delete_project_config`), or Cancel. This unblocks fresh clones of previously-tracked repos, moved `~/.automatic`, and manual registry cleanups. Backend covered by eight new unit tests. ([0b7f764](https://github.com/velvet-tiger/automatic/commit/0b7f764))
- MCP servers imported from Cursor no longer copy the literal `${workspaceFolder}` / `${userHome}` placeholders into every other agent's config. Cursor emulates VS Code and expands these natively, so they were reaching Automatic's registry as literal strings and silently breaking downstream servers under Claude Code, Codex, Gemini, and others. Substitution happens in `prepare_mcp_servers` — the choke point both sync and drift already route through — so the file on disk and the drift baseline stay in lockstep. `${env:FOO}` is left alone, since it belongs to Automatic's inherited-env system. ([f73590b](https://github.com/velvet-tiger/automatic/commit/f73590b))
- The Providers page no longer auto-opens the drawer on entry. The prior `agents[0]` fallback plus `localStorage` rehydration meant a stale selection reopened the drawer over the list every time the page loaded. `selectedId` now starts at `null`, is not persisted, and a stale value pointing at a removed agent is cleared instead of falling back to the first row. ([24bbe8b](https://github.com/velvet-tiger/automatic/commit/24bbe8b))
- FirstRunWizard's agent list now includes Pi and Zed (previously missing), and `vite.config.ts` now ignores `.pi/` so syncing a project with the Pi agent while running `make dev` no longer triggers HMR reloads. ([e91a8d9](https://github.com/velvet-tiger/automatic/commit/e91a8d9))

### Documentation

- Removed dead documentation links from the docs index for pages that have migrated to the sibling `automatic-meta` repo: per-agent reference, multi-agent plan, Assets, Sub-Agents, Cloud Library Sync, and the `remote-source-example`. The Assets section (which also pointed at non-existent install-in-automatic badge SVGs) was dropped entirely. Replaced with pointers into `automatic-meta` rather than invented URLs. ([4d270ca](https://github.com/velvet-tiger/automatic/commit/4d270ca), [091a291](https://github.com/velvet-tiger/automatic/commit/091a291))

## [1.19.0] - 2026-08-16

### Added

- Rules panel now has a Globe button on each project (custom) rule that promotes it into the reusable rule library. The rule is saved to the library, removed from the project's inline custom rules, and re-added by machine name to the project's global rules so behaviour is preserved. The machine name is slugified from the display name and disambiguated on collision. ([4e90a07](https://github.com/velvet-tiger/automatic/commit/4e90a07))
- Skills page now uses a full-width sortable table with a right-side drawer editor, replacing the narrow sidebar + preview layout. Adds per-row and select-all checkboxes plus a "Delete selected" action bar. Bundled skills are un-deletable at both the UI (checkbox suppressed, Lock icon shown) and the backend (`delete_skill` refuses them via the new `is_bundled_skill` guard), matching how the built-in `automatic` skill and plugin-provided skills are already protected. ([a0e6a48](https://github.com/velvet-tiger/automatic/commit/a0e6a48))

## [1.18.1] - 2026-08-14

### Fixed

- Toggling a plugin in Settings → Plugins now updates the sidebar and Tools-home cards immediately. `usePlugin` previously read plugin state once at mount with no way to react to later changes, so a newly enabled plugin (e.g. Maildev) required a full app restart before its nav item would appear. ([9dee61f](https://github.com/velvet-tiger/automatic/commit/9dee61f))
- Plugins can now declare a tool as `project_scoped: false` for machine-wide features with no per-project effect. The Maildev tool is marked this way, so it no longer appears as an addable entry in a project's Tools tab, and neither auto-detect path adds it to a project just because the `maildev` binary is on `$PATH`. ([9dee61f](https://github.com/velvet-tiger/automatic/commit/9dee61f))

## [1.18.0] - 2026-08-13

### Added

- New Maildev plugin: detects the `maildev` CLI, provides an on/off toggle that always runs it with `--mcp`, links to its admin UI, and registers its MCP server in the Library. Adds a new `mcp_servers` declaration kind to `PluginManifest`, modeled on the existing rules sync: installed on enable, left in place on disable since a project may already reference it. ([84a1dfc](https://github.com/velvet-tiger/automatic/commit/84a1dfc))
- The Dev Servers plugin now detects and links dev server URLs from process output. Dev servers print their listen URL on startup (Vite's "Local: http://…", Next.js's "- Local: …", etc); Automatic parses stdout/stderr for local/private URLs as they stream in and surfaces them as clickable Open links in the Servers panel, instead of relying only on a manually-entered port. ([0878610](https://github.com/velvet-tiger/automatic/commit/0878610))

## [1.17.1] - 2026-08-12

### Fixed

- The app now resolves the user's real `PATH` from their login shell at startup, instead of inheriting the minimal `PATH` Finder/Dock-launched apps get on macOS and Linux. This fixed the Dev Servers plugin reporting `'npm' was not found on $PATH` even when npm was installed (via nvm, Homebrew, etc.) and working fine from a terminal; the same fix applies to editor CLI detection and MCP command detection. ([12f0cb3](https://github.com/velvet-tiger/automatic/commit/12f0cb3))

## [1.17.0] - 2026-08-12

### Added

- New Dev Servers plugin: start, stop, and monitor npm, pnpm, and yarn dev servers for a project. Adds a "Servers" tab to each project (list, start/stop, live output log, create/edit) and a cross-project "Servers" view under the global Tools section, both gated on the plugin being enabled. Stopping a server kills the whole process tree it spawned, not just the package-manager wrapper. ([37b58de](https://github.com/velvet-tiger/automatic/commit/37b58de))

## [1.16.0] - 2026-08-11

### Added

- Antigravity now discovers global MCP servers from the config file it shares with the Gemini CLI (`~/.gemini/config/mcp_config.json`), and Codex CLI marks a remote MCP server configured for OAuth with `auth = "oauth"` so Codex's own OAuth flow picks it up. ([6452415](https://github.com/velvet-tiger/automatic/commit/6452415))
- Zed and Warp now migrate their legacy instruction files (`.rules` and `WARP.md`) to `AGENTS.md` on sync, following the same rules Cursor already used for its `.cursorrules` migration. Where a legacy file can't be safely merged, sync now surfaces it as an instruction conflict instead of leaving the vendor silently reading stale content forever. ([ae5d61e](https://github.com/velvet-tiger/automatic/commit/ae5d61e))
- Added agent support for GitHub Copilot, Droid, and Kiro, including Kiro's newly rebuilt custom-agent JSON format. ([fb66063](https://github.com/velvet-tiger/automatic/commit/fb66063))
- Hook configuration now participates in drift detection for every hook-capable agent except Cursor, so a project's hooks no longer silently drift from what's configured with no signal in the UI. ([3db53f0](https://github.com/velvet-tiger/automatic/commit/3db53f0))
- Gemini CLI, GitHub Copilot, and Droid now support lifecycle hooks, matching capabilities each vendor already shipped: Gemini CLI merges hooks into `.gemini/settings.json`, Copilot writes `.github/hooks/automatic.json`, and Droid owns `.factory/hooks.json`. ([2a5362f](https://github.com/velvet-tiger/automatic/commit/2a5362f))
- Codex CLI's and Claude Code's hook event lists are now sourced from Rust instead of hand-maintained frontend arrays, closing gaps where Codex was missing 5 of the 11 documented events and Claude Code was missing `MessageDisplay`. ([1ffc693](https://github.com/velvet-tiger/automatic/commit/1ffc693))
- Kilo Code (rebranded to Kilo) now syncs to its new OpenCode-derived config format (`kilo.json` / `.kilo/kilo.json`, with MCP servers under a top-level `mcp` key) instead of the old `.kilocode/mcp.json` shape Kilo no longer reads, with a one-time migration that removes the legacy directory once its servers are already selected for the project. ([0fb0b14](https://github.com/velvet-tiger/automatic/commit/0fb0b14))

### Fixed

- Sub-agent stale-file cleanup was silently broken for any vendor using a compound file extension, such as GitHub Copilot's `{name}.agent.md`: the machine name recovered from the filename was never valid, so an orphaned sub-agent file could never be recognised or swept. Cleanup also previously deleted any file matching a vendor's extension with no ownership check at all. ([fb66063](https://github.com/velvet-tiger/automatic/commit/fb66063))
- Importing a skill from a repository that is just a flat collection of `skills/<name>/SKILL.md` directories with no manifest (for example `evilmartians/agent-skills`) now imports every skill found, instead of importing nothing. ([b8be6ad](https://github.com/velvet-tiger/automatic/commit/b8be6ad))
- Zed no longer writes dead sub-agent files into `.zed/agents/`, a directory Zed never reads. ([89d4c7e](https://github.com/velvet-tiger/automatic/commit/89d4c7e))
- MCP drift detection for the agents that merge into an existing config file (Codex CLI, Gemini CLI, GitHub Copilot, OpenCode, Zed) no longer reports permanent, unclearable drift. The check was comparing against an empty file instead of the agent's real config. ([eaac483](https://github.com/velvet-tiger/automatic/commit/eaac483))
- Gemini CLI, Zed, and GitHub Copilot no longer wipe their shared config file (`.gemini/settings.json`, `.zed/settings.json`, `.vscode/mcp.json`) on a single JSON syntax error. A parse failure now raises an error instead of silently falling back to an empty file and discarding the user's own settings. Warp also no longer deletes `AGENTS.md` when removed from a project, since it doesn't own that shared file. ([8a67679](https://github.com/velvet-tiger/automatic/commit/8a67679))
- `tauri dev` builds no longer trigger a fresh macOS keychain confirmation prompt on every rebuild. Dev binaries are now signed with a stable self-signed identity via a cargo runner instead of an ad-hoc signature that changes on every build; redundant keychain reads were also removed. ([38091a6](https://github.com/velvet-tiger/automatic/commit/38091a6))
- Junie's `.junie/skills` directory is now covered by drift detection. Its hand-written sync override only ever wrote `.agents/skills`, so it sat outside drift checks entirely; all 16 per-agent overrides are now derived from `skill_dirs()` so the two can no longer disagree. ([8deb9cb](https://github.com/velvet-tiger/automatic/commit/8deb9cb))
- The bundled `automatic-service` rule now documents the project's full MCP tool surface (rules and hooks CRUD, full memory management, credentials, sessions, project context) and updates automatically on existing installs, instead of only being written once and then staying stale. ([346ff8c](https://github.com/velvet-tiger/automatic/commit/346ff8c))
- Junie's MCP config path and instructions file path are updated to match JetBrains' current layout: MCP config now reads from `.junie/mcp/mcp.json`, and `.junie/AGENTS.md` is treated as canonical with `.junie/guidelines.md` as a legacy fallback. ([c2ce520](https://github.com/velvet-tiger/automatic/commit/c2ce520))

### Changed

- Claude Code's and Codex CLI's hook-writing logic is now shared through a common `HookWriteSpec`, replacing two independent ~250-line implementations of the same grouping, merging, and cleanup behaviour. ([d4d0ace](https://github.com/velvet-tiger/automatic/commit/d4d0ace))
- OpenCode's MCP config writer is now a shared helper (`write_opencode_dialect_mcp_config`) that any OpenCode-dialect vendor can target at a different file, rather than logic embedded only in OpenCode's own writer. ([d37bb5d](https://github.com/velvet-tiger/automatic/commit/d37bb5d))

### Documentation

- Added an audit of agent configuration sync gaps across all 16 supported agents and the phased remediation plan that closed them across this release. ([deaca44](https://github.com/velvet-tiger/automatic/commit/deaca44))

### Testing

- Feature-tracking tests now run against a per-test temporary database instead of sharing one, fixing an intermittent failure where one test's cleanup could delete rows another parallel test was still using, and stopping the test suite from writing into the developer's own `~/.automatic-dev`. ([92efb40](https://github.com/velvet-tiger/automatic/commit/92efb40))
- Added contract tests that check every agent's declared capabilities against what its sync code actually does, catching cases where a capability flag and its implementation disagree (for example Zed previously claiming sub-agent support it didn't have). ([55300b9](https://github.com/velvet-tiger/automatic/commit/55300b9))

### Maintenance

- Updated this project's own `AGENTS.md` and docs index to document the full Automatic MCP tool surface (rules, hooks, features, credentials, sessions) and link the new agent audit and remediation-plan documents. ([b92d6b1](https://github.com/velvet-tiger/automatic/commit/b92d6b1))

## [1.15.2] - 2026-07-28

### Fixed

- Library skills still overwrite on sync, but project-scoped custom skills, rules, agents, and commands now favour on-disk content when they diverge from the stored snapshot. Sync surfaces an adopt/overwrite comparison instead of silently replacing the user's edits. ([0bdb84f](https://github.com/velvet-tiger/automatic/commit/0bdb84f))
- Updating or reinstalling built-in skills no longer leaves project copies stale. Projects are resynced after bundled skill reinstalls (including the upgrade-time path), so drift does not fire immediately after an update. ([d1d6d71](https://github.com/velvet-tiger/automatic/commit/d1d6d71))
- Add Project now refuses to create a project when the name or directory already exists. The wizard stub save was overwriting existing project configs; duplicate creates surface an error instead of wiping data. ([0462561](https://github.com/velvet-tiger/automatic/commit/0462561))
- Creating a feature from the Build UI now lands in the selected column. The UI already sent state on create, but the backend always inserted backlog; an optional state is accepted through the command and MCP paths. ([0a239a6](https://github.com/velvet-tiger/automatic/commit/0a239a6))
- Uninstalling or dropping a bundled plugin now removes its orphaned tool file and `project.tools` references (for example Spec Kitty leftovers). Cleanup runs during plugin tool sync on startup and on plugin toggle. ([23b2f7b](https://github.com/velvet-tiger/automatic/commit/23b2f7b))
- Clearing assignee or effort in the Build list now persists. Serde treated JSON null as "leave unchanged" on nested Option fields, so those clears were a no-op. ([64d151f](https://github.com/velvet-tiger/automatic/commit/64d151f))

## [1.15.1] - 2026-07-26

### Fixed

- Cursor and Codex MCP configs are now written in each agent's own dialect instead of a Claude Code schema with minor tweaks. Cursor gets `${env:VAR}` placeholders and an `auth` block; Codex gets transport inferred from `command`/`url` (no `type`), Authorization via the fields it actually reads, and `cwd` preserved. Inherited env is resolved per agent at write time so sync and drift always agree on the expected file. ([bdc8bac](https://github.com/velvet-tiger/automatic/commit/bdc8bac))
- Applying a project template now includes its rules. Rules were previously diverted into a pending side-channel that the Rules tab never showed, and rules-only templates (or the CLI init path) could discard them entirely. Pending instruction content is also scoped to its owning project so an unsaved apply cannot write one project's instruction into another. ([daf7fee](https://github.com/velvet-tiger/automatic/commit/daf7fee))

## [1.15.0] - 2026-07-23

### Added

- Cursor support has been modernized to match current Cursor, and the "(Beta)" label is gone. Instructions now sync to `AGENTS.md` instead of the legacy `.cursorrules`, with a one-time migration that folds user content across (on conflict the legacy file is kept with managed sections stripped for manual review). Hooks now sync to `.cursor/hooks.json`, with ownership tracked in a sidecar manifest so the vendor file stays schema-clean and user-authored or user-edited handlers always survive; the Hooks page gains Cursor's event catalogue. Commands sync to `.cursor/commands/`. A new per-project agent option (default off) additionally writes library rules as native `.cursor/rules/*.mdc` files with frontmatter, mirroring the `.claude/rules/` pattern for drift, rename/delete propagation, and cleanup. Stdio MCP entries now carry an explicit `"type": "stdio"` per Cursor's docs. ([7f52818](https://github.com/velvet-tiger/automatic/commit/7f52818))

### Fixed

- A stale plugin-level `.mcp.json`, written into the plugin marketplace source by an old build running quarantined (App-Translocated) and pointing at an ephemeral `/private/var/.../AppTranslocation/...` binary path, kept resurfacing in agent plugin caches on every reinstall and made agents spawn a dead path. The stale file is now actively deleted when the plugin is written, and Automatic refuses to emit a translocated binary path, preferring the live CLI symlink. ([14b5d08](https://github.com/velvet-tiger/automatic/commit/14b5d08))
- Alternating launches through the CLI symlink and the app bundle no longer trigger resync storms. macOS reports the invocation path, so the same binary appeared as two different strings and every `mcp-serve` spawn flagged a "binary change" — rewriting `.mcp.json`, skills, and `.automatic` content across all projects every few seconds and flashing Vite reloads in projects watching those files. Binary paths are now resolved once, canonically, and compared by target identity so an alias is never a change but a genuinely stale path still triggers repair. ([0f91c48](https://github.com/velvet-tiger/automatic/commit/0f91c48))
- A project could show duplicate case-variant rows for one MCP server (for example `Sentry` and `sentry`): the global registry is case-insensitive on disk, but project membership checks were exact-match, so Add-from-Library and autodetect could each land their own casing. Project MCP lists are now de-duplicated case-insensitively on save and read, discovery uses a case-insensitive membership check, and a case-only change is no longer mis-logged as a remove + add. ([ff13b1c](https://github.com/velvet-tiger/automatic/commit/ff13b1c))

## [1.14.3] - 2026-07-22

### Fixed

- Remote HTTP/SSE MCP servers authenticated with OAuth no longer silently revert to a broken "local" server on sync. Such servers are stored in project files as a local `mcp-proxy` stub (to keep the token in the keychain); a later autodetect-sync would discover that stub and write it back over the authoritative registry entry, dropping the url/oauth/enabled fields and breaking the proxy — typically surfacing about a day after authenticating. Autodetect now skips Automatic proxy stubs, and sync refuses to downgrade an existing remote registry entry with a discovered local config. ([a1667e5](https://github.com/velvet-tiger/automatic/commit/a1667e5))

## [1.14.2] - 2026-07-20

### Added

- Each configured MCP server on a project's MCP tab now shows a live/available status pill. Stdio servers are checked by resolving the command on disk or PATH; http/sse servers are checked with a lightweight reachability request. Checked once when the tab loads. ([96446ea](https://github.com/velvet-tiger/automatic/commit/96446ea))

### Fixed

- Closing the main window on macOS no longer quits the app. It now hides the window instead, matching how Mail, Slack and other Mac apps behave; clicking the Dock icon brings the window back. Windows and Linux are unaffected. ([82aad33](https://github.com/velvet-tiger/automatic/commit/82aad33))
- A project's `.mcp.json` could be left with a stale `automatic` binary path after an app move or update, because the repair for this only ran when the desktop GUI launched — not when Claude Code started Automatic's MCP server directly. Restarting MCP servers from Claude Code would then fail for the Automatic server and anything proxied through it. The repair now also runs when `mcp-serve` starts. `.mcp.json` writes are also now atomic, so a crash mid-sync can no longer leave the file corrupted. ([8fd6261](https://github.com/velvet-tiger/automatic/commit/8fd6261))

## [1.14.1] - 2026-07-06

### Fixed

- Switching between projects no longer wipes the top-level Build tab. `selectProject` was clearing `toolEntries` right after loading it, which raced the eager reload triggered by the `selectedName` effect and intermittently dropped the Build tab until the Tools sub-tab was reopened to reload it. ([d7b6807](https://github.com/velvet-tiger/automatic/commit/d7b6807))

## [1.14.0] - 2026-07-03

### Added

- An opt-in per-project toggle keeps a marked block in the project's `.gitignore` listing everything Automatic writes, so generated agent config is not committed. Turning it off removes the block on the next sync. Whole agent directories (`.claude/`, `.codex/`, `.gemini/`, etc.) are ignored; shared tool directories (`.github/`, `.vscode/`, `.zed/`) stay surgical so CI workflows and editor settings are never dropped. A bundled `automatic-gitignore` rule documents the convention while the toggle is on. ([83d5d0a](https://github.com/velvet-tiger/automatic/commit/83d5d0a))

### Removed

- The bundled Spec Kitty plugin has been dropped entirely, including its Rust backend, React panel, and every registry touch point. Documentation that used Spec Kitty as a worked example now uses a generic placeholder plugin. ([6c85c60](https://github.com/velvet-tiger/automatic/commit/6c85c60))

### Fixed

- Clicking the copy-prompt button on a kanban card no longer reorders the card. The click was triggering a drag on pointer-down, and the resulting pointer-up call reordered the card to the end of its column. ([dcf8ee9](https://github.com/velvet-tiger/automatic/commit/dcf8ee9))

## [1.13.1] - 2026-06-28

### Fixed

- The bundled default rules no longer carry framework- or domain-specific content. The `automatic-agent-guidance` rule, which shipped Laravel-specific guidance (Eloquent, FormRequests, Pint, `lando artisan`, translations, `env()`/`config()`, PHPDoc), is now framework-agnostic. Medical-domain naming examples in `automatic-code-style` and `automatic-guardrails`, and niche compliance terms in `automatic-prose`, have been replaced with general ones. Framework specifics belong in language and framework templates. ([b6e43f1](https://github.com/velvet-tiger/automatic/commit/b6e43f1))

## [1.13.0] - 2026-06-28

### Added

- Two new bundled default rules: `automatic-prose` (writing guidance for anything a human reads) and `automatic-agent-guidance` (how the agent should respond to questions and tasks). Both ship with fresh installs. ([33ac764](https://github.com/velvet-tiger/automatic/commit/33ac764))

### Changed

- The guidance for consulting repo-local commands (`.agents/commands-index.md`) now lives in the `automatic-process` rule. The standalone `automatic-commands` rule has been retired. Existing installs drop the orphaned rule automatically on update, and any project references to it are cleaned up. ([2345d5f](https://github.com/velvet-tiger/automatic/commit/2345d5f))
- Every bundled default rule's display name is now namespaced with `Automatic:` so they group together in the UI (for example `Automatic: General`, `Automatic: Service`). ([85c6f0b](https://github.com/velvet-tiger/automatic/commit/85c6f0b))
- The Software Defaults project template now applies the full set of automatic default rules. ([77a1b53](https://github.com/velvet-tiger/automatic/commit/77a1b53))

### Maintenance

- Documentation sync: README feature coverage, `AGENTS.md`, and stale template paths in `CLAUDE.md`. ([41e4bf1](https://github.com/velvet-tiger/automatic/commit/41e4bf1), [dad256f](https://github.com/velvet-tiger/automatic/commit/dad256f), [2d85325](https://github.com/velvet-tiger/automatic/commit/2d85325))

## [1.12.0] - 2026-06-25

### Added

- Support for the Pi (pi.dev) agent. Automatic writes a Pi-scoped `.pi/mcp.json` (Claude-compatible JSON, kept separate from Claude Code's `.mcp.json`) and exposes `.pi/agents/` for Markdown + YAML sub-agent definitions. MCP servers and sub-agents are provided through the `pi-mcp-adapter` and `pi-subagents` community extensions. The project marker is `.pi/`, and `AGENTS.md` is shared rather than owned. ([5472204](https://github.com/velvet-tiger/automatic/commit/5472204))

### Fixed

- Goose projects that use recipes (`.goose/recipes/`) are now detected, not only those with a `.goosehints` file. A bare `.goose/` directory is intentionally not sufficient — the `recipes` subdirectory is required to avoid false positives. The stale MCP documentation that claimed Goose exposes no project-scoped extension config has also been corrected. ([a9bd4d4](https://github.com/velvet-tiger/automatic/commit/a9bd4d4))

### Maintenance

- Added the design-of-record for the 2.0 "Project → Repository" rename, covering the naming map, the idempotent on-disk migrator, the breaking MCP tool rename, and the planned five-PR rollout. ([e001da7](https://github.com/velvet-tiger/automatic/commit/e001da7))

## [1.11.5] - 2026-06-19

### Changed

- The default `automatic-general` rule now states that asking a clarifying question is not the same as receiving permission. Agents must wait for the user to choose explicitly rather than inferring an option from the question itself. ([bb27b25](https://github.com/velvet-tiger/automatic/commit/bb27b25))

### Fixed

- MCP servers installed from the Discover page now honour the explicit `args` array recorded in their install config, restoring missing CLI flags for servers such as Aikido. ([50db601](https://github.com/velvet-tiger/automatic/commit/50db601))
- The library MCP server editor surfaces its own inline "Generate token" link, so users no longer have to bounce back to the Discover page to find it. ([c48d263](https://github.com/velvet-tiger/automatic/commit/c48d263))
- The MCP transport selector in the library editor is rendered as a segmented tab control, replacing the dropdown that previously mixed transports with unrelated options. ([8cc61ed](https://github.com/velvet-tiger/automatic/commit/8cc61ed))
- The "MCP Enabled" control in the library editor is now a proper switch, not an icon-button styled as one. ([893e7e0](https://github.com/velvet-tiger/automatic/commit/893e7e0))
- Rejected OAuth tokens are now shown as a warning state with an explicit "Re-authenticate" action, instead of disappearing silently and leaving the server unconfigured. ([9dae0de](https://github.com/velvet-tiger/automatic/commit/9dae0de))
- The OAuth panel in the library MCP editor is hidden when there is no URL configured and no token exists, removing the empty-state flash that confused new server entries. ([ad08647](https://github.com/velvet-tiger/automatic/commit/ad08647))
- The Projects sidebar now refreshes as soon as a new project is added, instead of waiting for the next foreground drift poll. ([0d78b1d](https://github.com/velvet-tiger/automatic/commit/0d78b1d))

### Maintenance

- Removed documentation that has been migrated to the `automatic-meta` repo, including agent guides, sub-agent format references, remote-source examples, and the cloud-sync and multi-agent plans. `AGENTS.md`, `CLAUDE.md`, and `docs/index.md` now point at `automatic-meta` instead of carrying the content locally. ([1cb929a](https://github.com/velvet-tiger/automatic/commit/1cb929a))
- Aligned the internal cloud-sync contract notes with the shipped webapp implementation. ([12396da](https://github.com/velvet-tiger/automatic/commit/12396da))

## [1.11.4] - 2026-06-09

### Fixed

- Project Group membership is no longer written into each member's instruction file. Embedding peer projects caused churn on tracked files whenever group membership changed and risked leaking sibling project names into public repositories. Related-project context is now exposed only via the `automatic_get_related_projects` MCP tool, and the default `automatic-service` rule directs agents to call it. Existing instruction files have the legacy `<!-- automatic:groups -->` block stripped on their next sync. ([58ea4a1](https://github.com/velvet-tiger/automatic/commit/58ea4a1))

## [1.11.3] - 2026-06-08

### Fixed

- Skills marked as external-only are now deleted from disk when removed, rather than left as orphans. ([afe9f70](https://github.com/velvet-tiger/automatic/commit/afe9f70))
- List and kanban project views now scroll correctly when their contents overflow the viewport. ([e2152e9](https://github.com/velvet-tiger/automatic/commit/e2152e9))

### Maintenance

- Regenerated the full application icon set (macOS, iOS, Android, Windows Store, favicon) from a new 1024×1024 source. ([e50e2fa](https://github.com/velvet-tiger/automatic/commit/e50e2fa))

## [1.11.2] - 2026-06-03

### Fixed

- Windows CI build now succeeds. The `automatic-cli` staging step touches a placeholder file at the `externalBin` path before invoking `cargo build -p automatic-cli`, so the parent crate's `tauri-build` script (which validates every `externalBin` path) does not fail before the real binary has a chance to be produced. The placeholder is overwritten with the real binary once `cli-bin` finishes building, and the subsequent `tauri build` ships the real binary inside the NSIS installer. ([1c0d08c](https://github.com/velvet-tiger/automatic/commit/1c0d08c))

## [1.11.1] - 2026-06-03

### Fixed

- macOS bundle step no longer fails looking for `automatic-cli` at the universal-apple-darwin path. The CLI binary now lives in its own workspace member (`src-tauri/cli-bin/`) so Tauri's bundler — which auto-discovers `[[bin]]` entries in the active crate — only sees the GUI binary. macOS and Linux builds revert to the single-binary path they always used; Windows builds get the CLI via a `tauri.windows.conf.json` `externalBin` entry. ([forthcoming](https://github.com/velvet-tiger/automatic/commit/HEAD))
- Windows compile error in the PATH-broadcast routine. `HWND_BROADCAST` lives in `Win32::UI::WindowsAndMessaging`, and the windows-sys feature flag now correctly enables `Win32_UI_WindowsAndMessaging` and `Win32_Foundation` instead of `Win32_UI_Shell`. ([forthcoming](https://github.com/velvet-tiger/automatic/commit/HEAD))

## [1.11.0] - 2026-06-03

### Added

- New `automatic` command-line interface. Ships as a fourth dispatch mode of the existing binary alongside the GUI, the MCP stdio server, and the MCP proxy. Verbs cover projects, skills, MCP servers, memory, and rules; every command supports `--json` returning the same shapes as the MCP tools, plus `--quiet` and standard exit codes (0 ok, 1 not-found, 2 usage error, 3 I/O). ([729ef53](https://github.com/velvet-tiger/automatic/commit/729ef53))
- New Settings → Command Line page with one-click install. On macOS and Linux it symlinks `/usr/local/bin/automatic` (or `~/.local/bin/automatic` when the system path is not writable) to the bundled binary; install, uninstall, and re-check actions are all idempotent. ([729ef53](https://github.com/velvet-tiger/automatic/commit/729ef53))
- New `automatic init <template>` command. Writes the same files a project sync would write — agent configs, skills, hooks, instruction files, and any inline template `project_files` — into a target directory without ever touching the projects registry, the activity log, or the global MCP server registry. ([65bb91d](https://github.com/velvet-tiger/automatic/commit/65bb91d))
- Windows support for the CLI. Adds a second console-subsystem binary (`automatic-cli`) and a Windows install path that copies it to `%LOCALAPPDATA%\Programs\automatic\bin\automatic.exe` and prepends that directory to `HKCU\Environment\Path`, broadcasting `WM_SETTINGCHANGE` so running shells refresh PATH. No admin or developer mode required. ([40f42c1](https://github.com/velvet-tiger/automatic/commit/40f42c1))

### Changed

- The sync engine's `sync_project_without_autodetect` now delegates to a shared inner helper. The new public `sync::sync_to_directory` runs the same file-writing pipeline without any `save_project` side-effects, so callers that need template-driven setup without a persistent project entry have a first-class entry point. ([65bb91d](https://github.com/velvet-tiger/automatic/commit/65bb91d))

## [1.10.3] - 2026-06-01

### Added

- Projects list now offers a table view alongside the existing grid layout, with a grid/table switcher in the header. ([edbc2fc](https://github.com/velvet-tiger/automatic/commit/edbc2fc))
- Refreshed application icon set. ([d0ebb64](https://github.com/velvet-tiger/automatic/commit/d0ebb64))

### Fixed

- Hardened security posture: enabled CSP, scoped MCP credentials, and added validation for CLI arguments and deep link paths. ([0316210](https://github.com/velvet-tiger/automatic/commit/0316210))
- Opening a project no longer shows a brief empty-state flash before the editor renders. ([e288269](https://github.com/velvet-tiger/automatic/commit/e288269))
- Skill import dialog now stays open after a successful import so the summary remains readable. ([6f424dd](https://github.com/velvet-tiger/automatic/commit/6f424dd), [d33c9d6](https://github.com/velvet-tiger/automatic/commit/d33c9d6))
- `list_spec_kitty_features` now validates `project_dir` before scanning. ([6a3bdef](https://github.com/velvet-tiger/automatic/commit/6a3bdef))
- `build.rs` and CI environment variables are now in sync with `.env.example`. ([78bad11](https://github.com/velvet-tiger/automatic/commit/78bad11))

### Changed

- Split the monolithic `Projects.tsx` into a `Projects` router plus a dedicated `ProjectEditor`, then extracted each editor section (Summary, Agents, Skills, MCP Servers, Tools, Rules, Commands, Hooks, Custom Agents, Project Files, Context, Settings, Memory, Groups, Activity, Recommendations, Docs Files, Docs Links, Docs Notes) into its own panel component. ([48b7ea9](https://github.com/velvet-tiger/automatic/commit/48b7ea9), [e0442a1](https://github.com/velvet-tiger/automatic/commit/e0442a1), [6af1b9a](https://github.com/velvet-tiger/automatic/commit/6af1b9a), [aec6c2a](https://github.com/velvet-tiger/automatic/commit/aec6c2a), [6040380](https://github.com/velvet-tiger/automatic/commit/6040380), [aa3355d](https://github.com/velvet-tiger/automatic/commit/aa3355d), [992b213](https://github.com/velvet-tiger/automatic/commit/992b213), [f247722](https://github.com/velvet-tiger/automatic/commit/f247722), [2af9c7f](https://github.com/velvet-tiger/automatic/commit/2af9c7f), [f74ce9b](https://github.com/velvet-tiger/automatic/commit/f74ce9b), [80ab99d](https://github.com/velvet-tiger/automatic/commit/80ab99d), [2d9dfcb](https://github.com/velvet-tiger/automatic/commit/2d9dfcb), [daf680c](https://github.com/velvet-tiger/automatic/commit/daf680c), [d479373](https://github.com/velvet-tiger/automatic/commit/d479373), [0dfa12f](https://github.com/velvet-tiger/automatic/commit/0dfa12f), [7ec95fc](https://github.com/velvet-tiger/automatic/commit/7ec95fc), [78814f2](https://github.com/velvet-tiger/automatic/commit/78814f2), [4db00cf](https://github.com/velvet-tiger/automatic/commit/4db00cf), [0c520c5](https://github.com/velvet-tiger/automatic/commit/0c520c5), [3a68c9c](https://github.com/velvet-tiger/automatic/commit/3a68c9c))
- Grouped editor-only files under `projects/editor/` and pulled the module-scope helpers into a `projects/` subfolder. ([7d11720](https://github.com/velvet-tiger/automatic/commit/7d11720), [817dc38](https://github.com/velvet-tiger/automatic/commit/817dc38))
- Extracted a shared skill dedup helper and scoped autodetect pruning to project skills only. ([bb3a886](https://github.com/velvet-tiger/automatic/commit/bb3a886))

### Testing

- Added characterization tests for the projects list and editor behavior to guard the refactor. ([1da12dc](https://github.com/velvet-tiger/automatic/commit/1da12dc))

### Documentation

- Added a granular, test-harness-first plan for the Phase 2 projects refactor. ([af36afa](https://github.com/velvet-tiger/automatic/commit/af36afa))

## [1.10.2] - 2026-05-27

### Fixed

- Skill import dialog now reports per-skill whether the import added a new skill or overwrote an existing one, with a count breakdown (for example `1 added · 1 updated`) in the success summary. Re-importing a repository to pick up upstream changes is no longer indistinguishable from a no-op. ([bc1f59c](https://github.com/velvet-tiger/automatic/commit/bc1f59c))

## [1.10.1] - 2026-05-23

### Fixed

- Projects no longer report perpetual skill drift when the same skill exists in both the project's library-backed list and a stale `custom_skills` snapshot. Sync writes library content to disk; drift now uses the library version as its expected-state baseline, and autodetect prunes the obsolete `custom_skills` entries from the project JSON. ([7c76443](https://github.com/velvet-tiger/automatic/commit/7c76443))

## [1.10.0] - 2026-05-22

### Added

- Hooks are now a library item synced per-agent, with templates that can include hooks and a Path handler for referencing an existing script file. ([e1a6c28](https://github.com/velvet-tiger/automatic/commit/e1a6c28), [36bc69f](https://github.com/velvet-tiger/automatic/commit/36bc69f), [c7b9e4b](https://github.com/velvet-tiger/automatic/commit/c7b9e4b), [f3300ad](https://github.com/velvet-tiger/automatic/commit/f3300ad))
- Skills now check for upstream updates on remote-sourced skills, with an "Update now" button in the skill preview. ([a6df6d8](https://github.com/velvet-tiger/automatic/commit/a6df6d8), [f922af0](https://github.com/velvet-tiger/automatic/commit/f922af0))
- New `--icon-command` theme token and aligned Commands summary card. ([cc4fe66](https://github.com/velvet-tiger/automatic/commit/cc4fe66))

### Changed

- Project pickers for skills, MCP servers, and rules now share the "Add from Library" pattern used by commands and hooks. ([f83437f](https://github.com/velvet-tiger/automatic/commit/f83437f))
- Insights moved from the Start section to Tools in the primary navigation. ([244a41d](https://github.com/velvet-tiger/automatic/commit/244a41d))
- Project header actions collapsed to icon-only with hover tooltips, and the project controls bar moved to the bottom of the panel. ([124115a](https://github.com/velvet-tiger/automatic/commit/124115a), [8a57424](https://github.com/velvet-tiger/automatic/commit/8a57424))
- `SummaryMetricCard` collapsed to a single inline row. ([e66ec1f](https://github.com/velvet-tiger/automatic/commit/e66ec1f))
- Dropped shadows and borders from project header icon buttons, header action buttons, and sync buttons for a flatter look. ([96de3d0](https://github.com/velvet-tiger/automatic/commit/96de3d0), [04c9e63](https://github.com/velvet-tiger/automatic/commit/04c9e63))

### Fixed

- Library asset changes (skills, MCP servers, rules, hooks) now propagate to every referencing project on save and upgrade, and drift surfaces failures. ([f2c25dd](https://github.com/velvet-tiger/automatic/commit/f2c25dd))
- Group project references are now cleaned up on delete, rename, and startup. ([0d877b4](https://github.com/velvet-tiger/automatic/commit/0d877b4))
- First-run wizard step labels remain readable in the corporate-dark theme after a step is completed. ([360cb7e](https://github.com/velvet-tiger/automatic/commit/360cb7e))

### Maintenance

- Regenerated the group block in agent instruction files. ([b25a376](https://github.com/velvet-tiger/automatic/commit/b25a376))

## [1.9.0] - 2026-05-19

### Added

- Library Generator: AI-authored skills, commands, rules, and sub-agents can now be generated from inside the app. Adds a `LibraryGeneratorPanel` UI, a new `tools/LibraryGenerator` page, and backend `ai_generate` command/core wiring. (`ec815d7`)
- Top-level Tools section in the primary navigation, with Token Estimator and AI Playground entries surfaced from a new `ToolsHome` page. (`1767dd6`)

### Changed

- Featured content is now nested under Discover instead of sitting as a top-level Community tab. (`c7c7044`)

## [1.8.2] - 2026-05-18

### Fixed

- Native folder/file picker dialogs now work on Windows and Linux. The `open_directory_dialog` and `open_file_dialog` commands previously returned `"not implemented on this platform"` outside macOS, so the wizard "Browse" button and similar buttons in Projects did nothing visible. All three platforms now share a single `tauri-plugin-dialog`-backed implementation. (`ada298c`)
- Wizard project-name extraction now handles Windows backslash paths. The "Where is this project?" Browse flow previously split selected paths on `/` only, so on Windows the auto-filled project name was the full path. (`ada298c`)
- Frontend `invoke("open_directory_dialog" | "open_file_dialog")` call sites now log failures via `console.error` instead of silently swallowing rejections, so future picker errors are visible in the dev console. (`ada298c`)

## [1.8.0] - 2026-05-14

### Added

- Import MCP servers from a pasted JSON snippet. (`07a83a8`)

### Fixed

- Prevent and repair duplicate rule entries in the auto-generated instruction index. The `automatic-checklist` → `automatic-process` migration could leave `["automatic-process", "automatic-process"]` in `file_rules`, causing the rendered AGENTS.md / CLAUDE.md index to list the same rule twice. The migration now drops the old name when the new one is already present, repairs already-damaged `project.json` files in place, and the renderer deduplicates defensively. (`dd20912`)
- Resolve Dependabot security alerts across npm and Rust dependencies. (`3d84f4d`)
- Resolve three CodeQL alerts in YAML escaping and `className` handling. (`14e400c`)
- Validate `GatewayConfig` IDs before URL construction. (`a792976`)
- Pin `@tauri-apps/plugin-dialog` to `^2.7` to resolve version mismatch with Rust crate `tauri-plugin-dialog v2.7.1`, which broke production builds. (`4068153`)

## [1.7.0] - 2026-05-09

### Added

- Add Better Stack MCP server to the Discover catalogue. (`c5a13c7`)

### Changed

- Move all assets under `~/.automatic/library/` and align names with UI labels. (`af7f1bc`)

### Fixed

- Always confirm before switching to unified instruction mode. (`41ed1ca`)

## [1.6.3] - 2026-05-07

### Added

- Add Spacelift MCP server to the Discover catalogue. (`db99200`)

### Docs

- Correct README Supported Agent Tools matrix. (`522d5db`)
- Add SECURITY.md. (`865c9d2`)

### Chore

- Remove stale duplicate MCP server registry from project root. (`d1c9af3`)

## [1.6.2] - 2026-05-06

### Added

- Add Claude 4.7 voice and collaboration skill — default skill capturing voice, intellectual honesty, and collaboration patterns. (`803e449`)

## [1.6.1] - 2026-05-06

### Added

- Add Claude and Codex desktop apps to the project "Open in" menu. (`45e8db3`)

## [1.6.0] - 2026-05-03

### Added

- Add multi-agent abstraction layer and active agent selector. (`da5fb26`)
- Add OpenAI provider and agent label in task log. (`dd81a08`)
- Add GitHub Models provider. (`439b71d`)
- Add Z.ai provider. (`5c310fc`)
- Add OpenCode Zen provider. (`9797846`)
- Add Cloudflare Workers AI provider. (`11d02ab`)
- Per-agent model selection in Settings and updated OpenAI model list. (`a6dafde`)
- Add Cloudflare AI Gateway routing for Anthropic and Workers AI. (`8eb5b34`)
- Extend AI Gateway support to OpenAI. (`a18c17a`)

### Fixed

- Show all agents in active agent selector; use codex icon for OpenAI. (`61b0de0`)
- Style model selector dropdown to match app UI. (`c000d25`)

## [1.5.2] - 2026-05-02

### Added

- Master toggle to enable or disable all in-app AI agent features at once. (`cdf3c9a`)
- Settings panel splits in-app Agents configuration from project Providers. (`8b17e0d`)
- Recently added assets now appear at the top of workspace library lists. (`ed416fa`)
- Library overview page with asset cards for skills, rules, templates, and MCP servers. (`467f483`)
- Discover landing page with asset cards replacing the old Marketplace section. (`cb10489`)

### Changed

- Marketplace renamed to Discover throughout the UI and codebase. (`96c5c90`)
- Apply Template panel replaced with a modal and confirmation view. (`54965c6`)
- Apply-to-Project dropdown replaced with a searchable modal. (`45bb998`)

### Fixed

- Clicking the active section pill now resets in-tab state instead of doing nothing. (`19af064`)
- Section pill navigation always lands on the section's overview page. (`77131bf`)
- New projects always open on the Summary tab. (`fb67a77`)
- Project list badge and project page drift badge now stay in sync; bundled `automatic` skill is auto-healed if it drifts. (`83ea36a`)
- Rules-only templates no longer switch unified instruction mode or overwrite existing instructions. (`2270d8a`)
- Local skills unified into `custom_skills` — removes the divergent `local_skills` field. (`5dfe9f7`)

## [1.5.1] - 2026-04-26

### Fixed

- Toggling Unified instruction mode no longer leaves the per-agent files (`AGENTS.md`, `CLAUDE.md`, ...) in a divergent state. When their content disagrees the user is now shown a picker to choose which file becomes the canonical unified source, with an explicit warning that the unchosen files will be overwritten. Previously, divergence was deferred to drift resolution where adopting one file's content silently cascaded across every other unified target. (`20abecf`)

## [1.5.0] - 2026-04-23

### Added

- Silent sync mode for projects. (`eda40ab`)
- Guardrails default rule. (`31174b3`)
- Styled MCP authorization callback page for OAuth flows. (`cef2be0`)

### Changed

- Skill library relocated to `~/.automatic/library/skills`; legacy skills are migrated on launch and external skills surface in the UI. (`bc0db38`, `d693368`)
- Documentation references updated from `~/.agents/skills` to `~/.automatic/library/skills`. (`784dfed`)
- Process skill now includes an explicit Communicate step. (`4e4e736`)

## [1.4.5] - 2026-04-19

### Added

- Library sidebar items are now grouped under a "My Library" section header. (`dc56ed1`)
- Bidirectional v2 library sync added behind a feature flag. (`e7f58a3`)
- Settings panel now hides the sidebar when active. (`6a6c7eb`)
- Webapp OAuth sign-in added, gated by authentication flag. (`1c0d7ec`)
- `VITE_FLAGS` forwarded to Rust compile-time environment. (`5a54087`)

### Fixed

- Missing project folders are now detected and surfaced in the Projects view. (`7b4ff71`)

## [1.4.4] - 2026-04-15

### Fixed

- Remote installs now preserve and display their GitHub provenance across workspace assets instead of being mislabeled as local. Skills, rules, project templates, MCP servers, and user agents now hydrate author/source metadata from the existing remote provenance registry. (`de61a79`)

## [1.4.3] - 2026-04-15

### Fixed

- Remote install dialog reported "no installable resources" for manifests that delegated their skill list to a referenced `skill.json` (e.g. `aurabx/skills`). `fetch_source_manifest` now resolves the `skills.skill_json` reference and inlines the entries before returning to the frontend.

### Security

- Remote install pathway (`core/remote_sources.rs`) now runs the asset security scanner (`enforce_text_asset`) before writing any skill, rule, template, MCP server, command, or agent to disk, matching the scanning that already happened on the in-app install paths. Skills are walked recursively; symlinks inside a skill tree are rejected outright.

## [1.4.2] - 2026-04-15

### Fixed

- Remote install dialog crashed with `undefined is not an object (evaluating 'p.items.length')` when a manifest omitted any of the `mcp_servers`, `rules`, `templates`, `commands`, or `agents` arrays (e.g. skills-only packages like `aurabx/skills`). (`cde8951`)

## [1.4.1] - 2026-04-13

### Added

- Wire up `automatic://` deep-link URL handler so install links actually open the app. (`920154c`)
- New Remote Install Dialog that fetches the package manifest, shows available resources with checkboxes, and installs selected items.
- Deep-link event bridge from Rust (`on_open_url`) to React frontend via Tauri events.

### Fixed

- `automatic://install?repo=...` links were not functional despite the URL scheme being registered — the deep-link plugin was initialized but had no event listener.

## [1.4.0] - 2026-04-12

### Added

- Remote Sources system for installing resources from git repositories. (`462c22c`)
- `automatic.json` manifest format with JSON Schema for editor validation.
- Support for all resource types: skills, MCP servers, rules, templates, commands, agents.
- `skill.json` fallback for repos that only publish skills.
- Per-agent overrides with include/exclude modifiers in the manifest.
- Version pinning: track a branch, pin to a tag, or lock to a commit SHA.
- Marketplace collections declared in the manifest.
- Monorepo support via `dir` parameter for subdirectory manifests.
- `automatic://` deep-link URI scheme for one-click install buttons.
- Provenance tracking and conflict detection across sources.
- 7 Tauri commands: fetch, install, update, remove, list, conflicts, URI handler.
- Bundled skill: `automatic-remote-source-authoring` for creating source packages.
- Install badge SVGs (light and dark variants) in `docs/assets/`.
- Full documentation with example repository in `docs/remote-sources.md`.

## [1.3.0] - 2026-04-12

### Added

- Add Community section with Featured page. (`9c349db`)
- Add sidebar project removal. (`8ddd6d9`)

### Fixed

- Don't pre-select detected agents in setup wizard. (`6f305c3`)
- Clarify agent sources in wizard. (`7f8e974`)
- Preserve existing instructions on template apply. (`b0b57f8`)

### Maintenance

- Update groups. (`b35039e`)

## [1.2.1] - 2026-04-11

### Fixed

- Rename "New Project" to "Add Project" across sidebar and projects page. (`eff05fa`)
- Improve instruction conflict resolution and diff view. (`be9fada`)

### Changed

- Redesign workspace sidebar to match opencode style. (`2e58f0c`)

### Maintenance

- Docs cleanup. (`fc690e3`)

## [1.2.0] - 2026-04-10

### Added

- Redesign navigation into multi-panel tab layout. (`e567c35`)
- Add collapsible sidebar with toggle icon in top bar. (`3414e5b`)
- Basic security scanning for skills, commands, agents, and templates. (`049fc16`)
- Refine security scanning with context-aware checks and reduced false positives. (`fbf7776`)
- Add security scan status badges and notices to workspace pages. (`c985d7e`)

### Fixed

- Record instruction hashes only for files actually written, preserving unresolved drift conflicts. (`a1f3294`)

### Changed

- Polish ProjectsOverview cards to match GettingStarted style. (`b4c6f69`)
- Merge section tabs and actions into single top bar. (`fd05785`)
- Tidy workspace sidebar spacing and remove Other group. (`05c9c03`)
- Center section toggle pill in top bar. (`85bfbf0`)
- Make health bar flush full-width at top of projects panel. (`9b3c479`)

### Maintenance

- AI docs. (`c62ff80`)

## [1.1.0] - 2026-04-09

### Added

- Add an empty state to Commands in the library. (`4ccd8e2`)
- Add line numbers to text areas and normalise across the application. (`b81880c`)
- Allow selecting file paths in the docs tool. (`f38109d`)
- Add command discovery rule. (`2684a28`)
- Add a commands index.md file. (`41367a9`)
- Commands now live in .agents/commands. (`53143e6`)
- Add Codex plugin scaffold (hidden for now). (`080d3d8`)

### Fixed

- Auto-refresh expired OAuth tokens on 401/403 in proxy. (`da1a6ff`)
- Migrate legacy .clinerules files for Cline agent. (`7319437`)

### Documentation

- Update readme. (`7266410`)

## [1.0.1] - 2026-04-08

### Fixed

- Only add detected agents the user explicitly selected during autodetect. (`3a5eeab`)
- Handle directory paths and update Cline agent adapter. (`e115130`)
- Preserve exact MCP server inputs. (`85bcb6d`)

## [1.0.0] - 2026-04-05

### Added

- Convert Build to a per-project plugin with tool declaration. (`4e671a2`)
- Redesign project nav with Configuration far-right and tools declaring provides_tab. (`559b1e9`)
- Promote Skills, MCP, Agents, Commands to top-level project tabs. (`28100ee`)
- Promote Instructions and Rules to top-level project tabs. (`60b86f3`)
- Promote Memory and Activity to top-level tabs, remove Runtime group. (`8bfbf9c`)
- Add right-aligned project controls bar with Configuration, Insights, Activity, Memory. (`0a216a7`)

### Fixed

- Load activity data when selecting Activity via project controls bar. (`ddb63af`)

### Changed

- Improve ProjectCard layout and add resource counts. (`93fd153`)
- Move 'Write rules to separate files' into a right help sidebar on Rules tab. (`9b98468`)
- Move Groups 'How groups work' callout into a small right help sidebar. (`5806ba3`)
- Move Groups sub-tab from Context to Configuration. (`8550b8a`)
- Remove Build card from project summary tab. (`42bbb04`)

## [1.0.0-beta.7] - 2026-04-04

### Fixed

- Bump the Tauri app config version so generated `latest.json` matches the release version instead of stale beta.4 metadata. (c7f595c)

## [1.0.0-beta.6] - 2026-04-04

### Fixed

- Stop forcing zstd pkg-config in repo config so Windows and macOS cross-target release builds do not fail. (f54a9a1)

## [1.0.0-beta.5] - 2026-04-03

### Added

- Warn when project MCPs conflict with Claude user-scope config (VEL-93). (26d6676)
- Render update notes using MarkdownPreview component. (82067e0)
- Render update notes using MarkdownPreview component. (7377c63)

### Fixed

- Remove dashboard what's new section (VEL-89). (726a300)
- Read release notes from changelog in release workflow. (c6e1a9a)
- Surface revoked MCP OAuth tokens in server UI (VEL-92). (4fac403)
- Use theme-aware scrollbar colors for light themes (VEL-100). (eecdafb)
- Normalise bundled assets into src-tauri/assets/ (VEL-97). (d48937d)
- Sort template lists alphabetically in marketplace and project views (VEL-96). (f4e7d58)
- Sort MCP server list alphabetically in backend (VEL-95). (28125bd)
- Group recommendations by type instead of listing individually (VEL-91). (f349c37)
- Sync project immediately after template application (VEL-90). (242acef)
- Move template merge logic to backend with tests (VEL-90). (6267d46)
- Deduplicate pending recommendations by project+kind+title (VEL-86). (68b98f7)

### Build / CI

- Verify latest.json upload and use stable macOS asset name. (d058d46)

### Maintenance

- Add .cargo/config.toml to fix zstd link on Apple Silicon. (be1be46)
- Fix claude rules. (168458f)

## [1.0.0-beta.4] — 2026-04-01

### Added

- **Instructions index mode**: Rules can now be written as individual files under `.automatic/instructions/` instead of being injected inline into the main instruction file. The instruction file (CLAUDE.md, AGENTS.md, etc.) becomes a short index listing those files, keeping it under ~100 lines. Toggle this per-project from the Rules settings panel. (5f8de37)

### Fixed

- **Split instruction index sync**: When the sync engine writes instruction files to `.automatic/instructions/`, it now correctly injects the index section back into the main instruction file so agents can discover them (bc5ff53)
- **Getting Started checklist**: The checklist is now hidden and What's New expands to full width once all items are complete (b7e3e05)
- **MCP read_skill for local skills**: `read_skill` now resolves project-local skills, not just global registry entries (e782296)

---

## [1.0.0-beta.3] — 2026-03-29

### Added

- **Mandatory automatic-service rule**: The `automatic-service` rule is now enforced as a mandatory project rule, ensuring all projects carry the Automatic MCP service instructions

### Fixed

- **Plugin skill cleanup**: Plugin skills are now deleted when a plugin is disabled, preventing stale skills from persisting (a6e9a11)
- **Project health bar deduplication**: Skill and MCP server counts in the project overview health bar are no longer double-counted (4e0535f)
- **Overview folder collapsed state**: Collapsed/expanded state of overview folders is now persisted to `localStorage` across sessions (efe1a47)
- **Common Docs plugin manifest**: Added `common-docs-write` skill to the Common Docs plugin manifest (c24d531)

---

## [1.0.0-beta.2] — 2026-03-28

### Added

#### Skills
- **Project-scoped custom skills**: Create and manage skills that live within a single project, enabling project-specific agent instructions without polluting the global library (VEL-51)
- **Skill collections**: Group related skills together in the library for easier discovery and organisation (VEL-57)

#### Agents
- **Zed editor support**: Added Zed as a supported agent with SVG icon and sync configuration

#### Plugins
- **Common Docs plugin**: Plugin-provided skills and rules that enrich projects automatically when the plugin is enabled

#### Commands
- **Split editor**: Dedicated description field in the command editor for clearer authoring
- **Rename support**: Inline rename with auto-formatting input for workspace commands
- **Template commands**: Project templates can now include commands that sync to projects

#### Settings & Legal
- **Privacy policy page**: Dedicated sub-page with analytics opt-in toggle
- **Terms of Service page**: In-app terms accessible from Settings
- **Support page**: Quick links to GitHub and Discord support channels
- **Newsletter unsubscribe**: Manage newsletter subscription directly from Settings

#### Projects
- **Sync progress bar**: Visual progress indicator with disabled button state during sync
- **Sidebar order sort**: Default sort option that respects manual sidebar ordering
- **Portable project metadata**: Resolved metadata embedded in project.json for cross-machine portability

#### Navigation
- **What's New section**: Per-release content on the Getting Started page
- **View in library**: Installed MCP servers link back to their library entry from the marketplace
- **MCP marketplace wiring**: Navigate directly to MCP server detail from the marketplace

### Fixed

#### Accessibility
- **WCAG 2.2 form fields**: Compliant border contrast and placeholder text for all form inputs
- **Light theme backgrounds**: Correct white bg-base with proper body background application

#### Skills
- **Multi-repo import**: All skills from multi-skill repositories are now imported correctly (VEL-58)
- **Download icon**: Skill import buttons use a consistent download icon (VEL-59)
- **Panel width**: Skills list panel widened from 264px to 320px for better readability (VEL-60)
- **Bundled avatars**: Automatic graph logo used for bundled skill and provider avatars (VEL-62)
- **Local source badge**: Shows "local" instead of "agentskills.io" for locally-sourced skills
- **Cross-agent deletion**: Skills deleted from all agent directories, not just `agents/claude`

#### Projects
- **Alphabetical sorting**: Agents, skills, and MCP servers sorted alphabetically in project view
- **Sidebar drag order**: Sort now preserves both folder grouping and manual drag order
- **Stats cards**: Clickable stats cards with fixed label truncation
- **Command preview**: Expandable preview and library navigation for workspace commands

#### Plugins
- **Lifecycle fixes**: Plugin skills/rules correctly stripped on removal, enriched on addition, and re-read after save

#### MCP & Agents
- **Platform config dir**: Claude Desktop import uses platform-specific config directory
- **Claude Code servers**: MCP servers correctly read from `~/.claude.json`
- **OAuth error**: False error suppressed when credential storage fails after successful authentication

#### UI
- **Getting Started layout**: Checklist and What's New shown as equal-width columns
- **Collection labels**: Visible in Corporate Dark theme (VEL-63)
- **Command rebuild**: Commands discovered during project rebuild

### Changed

- **Settings restructure**: Support, Privacy, and Terms consolidated into Settings; Appearance extracted into its own section; setup wizard moved to Settings > App
- **Sync mode naming**: `skill_sync_mode` renamed to `sync_mode` with rebranded Settings page (VEL-61)
- **Common Docs**: Auto Docs plugin renamed to Common Docs; skills now fetched from repository
- **Project layout**: Group pills moved to right column under agent icons

---

## [1.0.0-beta.1] — 2026-03-24

### Fixed

- **Windows MSI**: Use a WiX-compatible prerelease version format so Windows bundles can be built successfully.

## [1.0.0-beta1] — 2026-03-24

### Added

- **Projects**: Redesigned the project summary dashboard for a richer overview experience. 
- **Commands**: Added a command library with project command sync support. 
- **Projects**: Rebuild project state from disk to improve recovery and consistency. 
- **Projects**: Added per-project MCP server disable controls. 
- **Templates**: Added sub-agent support to project templates. 
- **Getting Started**: Refined the getting started content and replaced the dashboard entry point with a focused onboarding view. 
- **Navigation**: Added a dedicated library section to the app navigation. 
- **Skills**: Detect Codex skill sources and authors. 

### Fixes

- **Agents**: Onboarding now only auto-selects agents that are actually detected. 
- **Settings**: Restored bundled defaults after erase and reinstall flows. 
- **Onboarding**: Removed the redundant first-project step. 
- **Skills**: Removed the bundled `github-workflow-automation` skill entry. 
- **Analytics**: Record opted-out users without activity tracking. 

### Changed

- **Navigation**: Replaced the dashboard landing flow with the new getting started experience. 
- **Projects**: Moved the Groups tab from Configuration to Context.
- **Plugins**: Replaced the hardcoded tool panel with a registry-driven pattern. 
- **Frontend**: Reorganized `src/` into more logical subdirectories. 

### Maintenance

- **Build**: Fixed export handling. 
- **License**: Added BUSL 1.1 commercial licensing terms. 

### Documentation

- **README**: Refreshed project documentation. 

## [0.13.0] — 2026-03-22

### Features

#### Sub-agents

- **Workspace agents**: Agents can now be configured at the workspace level in `~/.automatic/agents/`, making them available across all projects without per-project configuration
- **Project-local agents**: Agents configured in a project's `.automatic/agents/` directory override or extend workspace-level agents, enabling project-specific tool configurations
- **Agent capabilities**: New `AgentCapabilities` declaration allows agents to advertise supported features (skills, MCP servers, memory, etc.), enabling agents like Spec Kitty to expose specialized capabilities to the Automatic MCP interface
- **Custom agent preservation**: The agent sync process now preserves manually-created agent configuration files, preventing accidental deletion when the sync runs

#### Skills

- **Local skill import**: Skills can now be imported from local directories via the Skills UI, enabling offline skill development and private skill libraries
- **Repository skill import**: Skills can be imported directly from Git repositories by URL, automatically cloning and configuring the skill for use in projects

#### Templates

- **Bundled template import**: Community skills that ship with bundled project templates now automatically import those templates when the skill is installed, reducing setup time for common workflows

#### Projects

- **Group navigation**: Projects belonging to groups now show navigation controls in the Groups tab, allowing quick movement between related projects
- **Group removal**: Remove projects from a group directly from the Groups tab without navigating to the project settings

#### UI

- **Providers tabs**: The Providers page now uses a tabbed interface to separate Installed agents from Available agents, improving navigation clarity
- **Icon refresh**: The Instructions nav icon has been replaced with ClipboardList and terminology updated throughout the UI for consistency

### Fixes

- **MCP seeding**: Marketplace files are now correctly seeded on first launch, preventing missing MCP server entries in fresh installations
- **External links**: Clicking external links now uses Tauri's opener API instead of the default browser, eliminating popup warnings on macOS
- **Recommendations**: Marketplace links and project add flows validate correctly before navigation, preventing errors from malformed URLs
- **Spec Kitty backend errors**: Backend status errors are now displayed in the UI when the Spec Kitty backend fails to start or encounters errors, replacing silent failures with actionable error messages
- **Spec Kitty binary paths**: Explicit binary path overrides are now supported for agents, allowing custom binary locations outside PATH
- **Project instructions**: The Groups section is no longer incorrectly included in generated project instruction files
- **Recommendations navigation**: The recommendations sidebar item has been renamed for clarity; deep-linking to open specific projects now works reliably
- **Group membership sync**: All projects referencing a group are now synced when group membership changes, ensuring agent context stays consistent
- **AI schema**: Missing `additionalProperties: false` added to JSON schema definitions for stricter type safety in AI inference

### Internal

- **Git ignore**: Claude-flow runtime files added to `.gitignore` to prevent tracking daemon state
- **Code style**: Backend Rust modules formatted for consistency

---

## [0.12.1] — 2026-03-19

### Fixes

- **Version**: The 0.12.0 release was tagged before version files were bumped, so distributed binaries identified themselves as 0.11.2. This release corrects that.
- **Onboarding**: Prevent event propagation in the analytics toggle to avoid unintended interactions

---

## [0.12.0] — 2026-03-19

### Features

- **Project Groups**: Projects can now be organised into groups; group membership is injected into agent context as a Related Projects section
- **Archive/Unarchive Features**: Features can now be archived and unarchived via the UI and MCP tools
- **Resizable Columns**: Feature list columns are now resizable
- **`automatic_get_related_projects` MCP tool**: Exposes related projects from a group to agents via the MCP interface

### Changed

- **Feature Docs**: Add forms in Files & Dirs and Links tabs are now collapsed by default to reduce visual noise

---

## [0.11.2] — 2026-03-18

### Fixes

- **MCP Servers**: Remote servers with API key auth (e.g. Upsun) now correctly show an environment variable editor instead of the OAuth flow after installation
- **MCP Marketplace**: Installing a remote server that requires an API key now seeds the env var fields in the saved config so the token can be entered immediately

---

## [0.11.1] — 2026-03-18

### Features

- **Marketplace**: MCP servers, templates, and collections can now be loaded from `~/.automatic/marketplace`, enabling local marketplace customisation
- **Marketplace**: Upsun MCP server added to the marketplace directory
- **Projects**: AI update instruction command added to projects for easier agent onboarding

### Fixes

- **Agents**: Description now displays correctly when MCP capability is disabled
- **Kiro**: Skills are written to `.kiro/skills/` per the agent skills specification
- **Warp**: `project_file_name` corrected to `AGENTS.md`
- **Cline**: `project_file_name` corrected to `.clinerules`
- **Antigravity**: `project_file_name` corrected to `GEMINI.md` and MCP write disabled
- **Goose**: Architecture corrected and YAML parser bugs fixed

### Internal

- Agent reference documentation added for all researched agents
- AGENTS.md problem-solving process and making changes guide updated

---

## [0.11.0] — 2026-03-16

### Features

- **Marketplace**: Aikido Security MCP server added to the marketplace with a companion skill that installs automatically
- **OpenCode**: Cache and snapshot cleanup actions added to the Providers > OpenCode settings panel
- **Projects**: Clicking the active nav item now returns to the projects list, making navigation more predictable

### Fixes

- **MCP Servers**: Arguments section is now always shown for local stdio servers, preventing hidden configuration state
- **Sync**: Claude project files are cleaned up correctly when an agent is removed from a project

### Changed

- **Features**: Kanban columns now expand to fill the full width; card title line height tightened for density

---

## [0.10.1] — 2026-03-14

### Features

- **Settings**: Reinstall Defaults button added to restore bundled rules, templates, skills, and MCP server configurations

### Fixes

- **Sync**: Projects are now automatically re-synced on startup when the app binary path changes (e.g. switching from a dev build to the release app, or after an update), eliminating false "modified" drift on `.mcp.json` and `opencode.json`
- **Sync**: `automatic` skill files (`SKILL.md`) are now written to disk on the first launch after a project is created, fixing "missing" drift that appeared immediately after a clean sync
- **Features**: Create feature submission restored after being temporarily broken
- **Projects**: Delete actions for attached items now remain visible
- **Projects**: Features view no longer persists when navigating to Tools
- **Projects**: Project creation wizard stub reference is properly cleared after successful creation

### Documentation

- **Project Templates**: Terraform template instructions updated with improved guidance

---

## [0.10.0] — 2026-03-12

### Features

- **Updater**: Background hourly update check with silent download and a restart toast notification when a new version is ready
- **Projects**: Documentation tab added with Files, Links, and Notes sub-tabs for project-level reference material
- **Projects**: Instructions tab renamed to Context for clarity
- **Tools**: Tools architecture introduced with a plugin framework and agent tool auto-detection
- **Plugins**: Spec Kitty plugin added with a features list and work-in-progress Kanban board
- **UI**: Reusable token estimate display added across all instruction and context editors

### Fixes

- **Projects**: Rules summary card layout aligned with Skills and MCP Servers cards
- **Projects**: Documentation tab layout aligned with the project detail panel structure
- **Context**: Documentation index split from generated context to avoid coupling

### Refactored

- **Plugins**: Plugin commands and manifest abstracted behind a clean plugin boundary

---

## [0.9.4] — 2026-03-11

### Features

- **Drift**: Show on-disk `SKILL.md` content in the stale skill modal for accurate review before taking action
- **Drift**: Adopt, remove, or overwrite actions added to stale skill directories
- **Rules**: Built-in rules are now locked with a Built-in badge and read-only indicator; a Duplicate button creates an editable copy
- **Rules**: `automatic-checklist` rule is automatically migrated to `automatic-process` on install
- **Features**: Copy prompt button added to detail panel header
- **Features**: Fields auto-save atomically — no manual save button required
- **Features**: Floating toast confirmation shown on prompt copy
- **Projects**: Project listing sidebar shown on overview page with a folder context filter
- **Projects**: Sync all button added to overview, syncing all drifted projects in one action

### Fixes

- **Rules**: `automatic-` prefix is now stripped when duplicating built-in rules
- **Features**: Selected feature is cleared when switching projects
- **Features**: Feature ordering is stable across Kanban and list views
- **Features**: Partial ID lookup supported in `get_feature` MCP tool
- **Templates**: Applied rules are stored under the `_project` key so they appear in the Rules tab

---

## [0.9.2] — 2026-03-10

### Features

- **Features**: Tags field on feature cards replaced with a pill-based `TagInput` component with autocomplete from existing project tags
- **Features**: Prompt button added to list rows and Kanban cards; copies a compact prompt containing the ticket ID, name, and instruction to fetch the full feature via the Automatic MCP

### Fixes

- **Features**: Prompt button repositioned to the Kanban card header row, beside the priority dot, for consistent placement
- **Features**: Prompt button is icon-only and always visible (removed conditional visibility)
- **Features**: Prompt text simplified to ticket ID, name, and a single MCP fetch instruction
- **Features**: Literal `\n` escape sequences in stored descriptions are now correctly unescaped on load
- **Features**: Description panel defaults to rendered Markdown preview (not raw edit mode) when opening a feature
- **Features**: "In Progress" badge no longer truncated — State column width increased to fit the label
- **Features**: List view title column no longer hard-truncated at a fixed max-width
- **MCP Servers**: Duplicate MCP server registrations that silently dropped tools have been removed
- **MCP Servers**: Beta notice banner now uses semantic warning design tokens instead of hardcoded colours

### CI

- Derive the macOS artifact filename dynamically in the release workflow, fixing updater 404 errors caused by a mismatched static filename

### Chores

- Remove obsolete `daemon-state.json` file

---

## [0.9.1] — 2026-03-10

### Features

- **Projects**: Enforce the built-in Automatic MCP server and skill across all projects on startup — both are registered in the global registry, written to `~/.mcp.json`, and assigned to every project automatically
- **Projects**: Built-in MCP server and skill are marked as protected; they cannot be deleted or removed via the UI (MCP Servers page, Skills page, project selectors) or the backend

### CI

- Remove duplicate macOS asset upload step — `tauri-action` already uploads `Automatic.app.tar.gz`; the redundant manual upload has been removed to prevent duplicate release assets
- Rename `uploadUpdaterJson` to `includeUpdaterJson` in the release workflow to match the current `tauri-action` API

---

## [0.9.0] — 2026-03-10

### Features

#### Features Tracking
- Per-project feature tracking with a full Kanban board UI and build list view
- MCP tools for agents to create, list, update, and claim features with assignee enforcement
- Build list columns are sortable; build filters persist per project
- Build view preference remembered per project
- New features open in the side panel for focused editing

#### Projects
- Project list sidebar auto-hides with a hover flyout and a pin toggle to keep it open
- Project tray opens on click (not hover) and closes automatically when unpinned after selection
- Project tabs grouped into collapsible sections for a cleaner layout

#### Skills
- Version-gated reinstall of bundled skills on app update ensures the latest built-in skill is always deployed
- Remote (store-installed) skills are now locked for editing; a Duplicate button creates an editable copy
- Bundled Automatic skill includes frontmatter and `skill.json` metadata

#### Recommendations
- System check added for missing `.automatic/context.json` to surface setup gaps early
- Two-phase AI inference approach guarantees structured JSON output from the recommendations engine

#### Conflicts
- Instruction file conflict modal now shows a full line-level diff for precise change review

### Fixes

- **Features**: Kanban drag-and-drop replaced HTML5 DnD with pointer-event handling to fix reliability on macOS
- **Recommendations**: Missing `metadata` column added to test schema, preventing DB errors
- **Skills**: `stopPropagation` call removed that was blocking clicks on GitHub links in skill cards
- **Projects**: OpenCode restart warning removed from the MCP Servers tab (no longer applicable)
- **Keychain**: Debug builds now use a separate keychain service name to avoid colliding with production credentials

### Tests

- 113 new unit tests added across 7 previously untested Rust modules

### Chores

- Skill Store: replaced Website Audit with Skill Creator in the featured skills list
- Updater: public key in `tauri.conf.json` refreshed

## [0.8.0] — 2026-03-08

### Features

#### Onboarding
- Anthropic API key step added to the first-run wizard with keychain storage and an obfuscated hint display

#### Dashboard
- Projects health bar added above the use cases section, showing overall project health at a glance

#### Projects
- Two-column summary layout with a rules widget and elevated setup callout
- Folder grouping with compact cards on the overview page

#### Context
- AI-powered project context generation with an integrated task log panel
- Project context exposed via a dedicated MCP tool (`get_project_context`)
- Context storage migrated from TOML to JSON; Tauri commands registered

#### Instructions
- AI generation for project instruction files with reactive recommendations
- Externally-modified instruction files are detected to prevent accidental overwrites
- Conflict modal simplified to a summary view with aligned `DriftReport` types

#### Rules
- Rules moved to a dedicated project tab with project-level scope
- Custom rule editor on the Rules tab with a dropdown global rule picker
- Inline custom project rules support
- Rules correctly routed to `.claude/rules/` in all write paths
- Selected rule indicators replaced solid brand fill with subtle highlights

#### Recommendations
- AI skill and MCP server suggestions with a proper install flow
- Compact single-line rows with a collapsible description toggle
- Recommendations now recompute on project save
- Rules recommendation copy updated to reflect the Rules tab

#### Task Log
- Task log entries persisted to disk
- Header toggle button and copy actions added

#### Agent / AI Playground
- API key management and live model list for AI Playground
- Library read and marketplace search tools added to the built-in agent
- Generate buttons gated on API key presence; environment variable fallback removed

#### Skills
- `skill.json` support added per the velvet-tiger/skills-json spec

#### Plugins
- Plugin framework introduced with a new Settings > Plugins page

#### Sidebar
- Navigation reorganised; Agents section renamed to Providers

### Fixes
- Theme: improved cyberpunk primary button text contrast

### Chore
- Version bumped to 0.7.0 with changelog (included in prior release)

---

## [0.7.0] — 2026-03-06

### Features

#### Projects
- Folder/group support in the project sidebar with overview tile sync
- Apply multiple templates to a project at once from the template selector

#### Markdown
- Blockquote rendering in MarkdownPreview components

### Fixes
- Wizard now deletes the stub project when the user cancels or navigates away
- Template rules are applied correctly even when `unified_instruction` is empty
- Sidebar and "New Project..." item are hidden while a project is being created

### Build
- Dev server port changed from 1420 to 1421

---

## [0.6.0] — 2026-03-05

### Features

#### Recommendations
- New system recommendations engine that evaluates projects for missing rules and instruction files, surfacing actionable items per project
- Dedicated Recommendations page (sidebar nav, Configuration section) grouped by project with dismiss support
- Per-project Recommendations tab in the Projects view
- Dashboard banner linking to the Recommendations page (replaces full inline list)
- SQLite-backed recommendations store with priority levels (low/normal/high) and full lifecycle management (pending/dismissed/actioned)

#### Memory
- Claude Code auto-memory integration: read-only access to `~/.claude/projects/<hash>/memory/` files directly in the Memory tab (requires Claude agent on project)
- Per-file Promote button to save Claude auto-memory entries into Automatic's structured memory store
- `automatic_read_claude_memory` MCP tool so agents can inspect Claude's learnings
- Memory mutations (store/delete/clear) now logged to the Activity feed and analytics

#### Agents
- Per-agent configuration options framework: inline collapsed settings panel per agent card with a chevron toggle
- `claude_rules_in_dot_claude` option (default: on) syncs rules to `.claude/rules/<name>.md` files instead of injecting inline into `CLAUDE.md`
- Default agent options configurable in Settings; new projects seeded from saved defaults

#### Projects
- Health bar summary strip above the card grid showing total projects, synced/drifted counts, unique agent count, skills in use, and MCP server count
- Segmented sync-health progress bar that fills as drift checks complete
- Project Instructions: Rules moved from footer strip to right sidebar

#### Skills
- Bundled `automatic-llms-txt` skill for creating `llms.txt` files following the llmstxt.org standard; auto-installed on first launch

### Fixes
- Drift detection now uses raw SKILL.md content for comparison, eliminating false positives
- Folder picker on macOS replaced with an `osascript`-backed command, fixing a panic on Apple Silicon caused by `NSOpenPanel` returning NULL (rfd #259)

### CI
- AMPLITUDE_API_KEY secret passed to Tauri build steps
- Workaround for tauri-action `latest.json` bug affecting universal macOS builds

---

## [0.5.0] — 2026-03-03

### Features

#### Onboarding Wizard
- Auto-detect installed agents and import global MCP server configs during first-run setup

#### Project Templates
- Software Defaults added as a bundled project template

#### Projects
- Search filter on the projects overview
- Sort toggle with last-activity ordering
- Inline MCP config preview with deep-link to the server detail page
- Redesigned project detail page layout

#### Activity
- Activity logging API and frontend integration with Recent Activity display on the dashboard

#### MCP Servers
- 67 additional servers from the Anthropic registry added to the MCP Marketplace, sorted alphabetically with contextual counts and expanded transport filters
- Environment variable values encrypted at rest; shell environment variable inheritance supported
- Per-row reveal toggle to mask/unmask env var values in the editor
- Beta notice banner shown on library MCP server detail views

#### Settings
- Reset and erase data actions

### Style
- Dashboard Discover & Extend cards aligned with use case card layout
- Animated TechMeshBackground removed from the dashboard
- OpenCode restart notice downgraded from warning to info

### Fixes
- Configuration dashboard updated to 3-column grid; MCP server sidebar border tokens corrected
- Window drag region restored during first-run wizard
- Card layout improved and status pill aligned in project card footer
- Dashboard row heights made consistent between Activity and Projects panels
- Sync button no longer navigates back to the projects list after syncing
- Empty state flash and badge height shift prevented on projects overview
- Dark theme icon colours corrected


---

## [0.4.0] — 2026-03-03

### Features

#### Skills
- Inline skill preview directly on the project Skills tab
- Fork-to-local action to copy a marketplace skill into the local skill library
- View-in-library shortcut to jump from a project skill to its Skills entry
- "Used By" right sidebar on skills showing linked projects and templates as clickable badges
- GitHub owner avatar displayed as skill logo with letter fallback
- License field support on skills
- Bundled Automatic skills with correct authorship attribution
- Core skills auto-installed on first run; template skills installed on demand

#### Project Templates
- "New project from template" action that opens the project wizard with the template pre-applied
- Applied To project badges on template detail pages are now clickable links
- Imported pill shown on template marketplace cards

#### Marketplaces
- Collections marketplace added, featuring the Automatic Skills collection
- Amplitude and Amplitude EU MCP servers added to the MCP Marketplace
- Marketplace-imported MCP server core settings are now locked to prevent accidental edits
- Skills marketplace renamed from "Skills Store" throughout the UI
- Consistent 3→4 column responsive grid across all three marketplaces
- Standardised search box layout across marketplaces

#### MCP Servers
- OAuth 2.1 PKCE proxy for authenticating remote MCP servers

#### Dashboard
- "How Automatic helps" use cases section added
- Featured section reworked with marketplace card template
- Getting Started section reorganised into a conditional right-column checklist
- Getting Started checklist flags persisted to `settings.json`
- Welcome message copy improved

#### Configuration
- Configuration Overview dashboard showing a summary of all configured resources

#### Projects
- Project overview replaced with full-width card grid layout
- Sync status badge pinned to the right edge of card headers

#### Theme
- Follow system light/dark preference by default
- Dark backgrounds lightened one zinc step for improved readability
- Always apply dark theme when disabling follow-system (no accidental light flash)
- Coral theme extended with a warm-tinted neutral palette
- Dark and corporate-dark theme backgrounds lightened; corporate-dark text brightened
- Muted text contrast improved in dark and cyberpunk themes

#### Developer
- Debug builds now use a separate `.automatic-dev` data directory to isolate dev state from production
- Minimal feature flag framework added (`flag()` helper in `flags.ts`)
- AI Playground view added (behind `ai_playground` feature flag)

### Fixes
- Stale marketplace plugin path resolved on fresh install
- Inner border removed from Getting Started items (fixes bottom border clipping)
- GitHub avatar fetch skipped for bundled skills (avoids 404 noise)
- Drift detection and sync now use a unified server map (eliminates false drift reports)
- Template `_author` propagated correctly on import and cleared on manual edit
- OpenCode MCP warning updated to note a restart is required for new servers
- MCP Marketplace "Add to MCP Servers" button uses white text in dark theme
- Folder icon colour on corporate-dark theme uses `icon-agent` token
- Traffic light position aligned to OS standard position
- Ship icon uses `icon-agent` colour token for theme consistency
- Projects sync badge pinned to right edge of card header
- Unused `sync_projects_referencing_rule` function removed

### Dependencies
- Switched HTTP backend to `native-tls` and removed unused dependencies

### CI
- `VITE_BRANDFETCH_CLIENT_ID` passed to `tauri-action` build steps

### Docs
- Windows build workaround documented for Rust on Parallels

### Chore
- `.claude-flow` daemon state and PID files removed from repository
- `github-release-management` skill removed from repository

---

## [0.3.0] — 2026-03-01

### Features

#### Themes
- Added Accessible theme with WCAG AA+ and colour-vision-deficiency-safe palette
- Added official Dark and Light themes as defaults
- Added Corporate Dark and Corporate Light themes (renamed from Sleek)
- Dynamic semantic icon colours with per-theme token mappings
- Dark agent icons rendered correctly in light themes

#### Dashboard
- Restructured layout with welcome note and featured cards using compact AuthorPanel layout

#### Author & Marketplace
- Author metadata added to marketplace templates, MCP servers, and skills
- AuthorPanel component with session caching and rate-limit fallback

#### Rules
- Per-project sync status indicators and Update buttons
- Automatic MCP Service rule renamed to "Automatic" and auto-enabled by default

#### Agents
- AgentCapabilities declaration for supported feature advertising
- Agent lists now sorted alphabetically by label

#### Memory
- Replaced inline memory tab with scalable MemoryBrowser component

#### Projects
- Summary tab redesigned with actionable layout

#### Onboarding Wizard
- "First project" step added to the onboarding flow
- Cancel support for re-opened wizard; mesh hidden on minimal themes

#### Editors
- JetBrains IDEs added to the "Open In" list

#### MCP Server
- Server metadata populated with title, description, and URL

#### UI
- App version displayed in sidebar footer
- Delete confirmation dialogs for MCP servers, templates, rules, and skills

### Refactoring
- Rust backend decomposed from monolithic `core.rs`/`lib.rs`/`sync.rs` into a modular directory structure
- Frontend localStorage keys migrated from `nexus.*` to `automatic.*` namespace
- All remaining Nexus references renamed to Automatic across the Rust backend

### Fixes
- AgentSelector Add button styling corrected to match other selectors
- Rules sync status check resolved for unified mode and section-only comparison
- Wizard step indicator layout restored; invalid border token classes removed
- Icon theme tokens used correctly in empty state icon boxes
- Agent icon filter corrected on light themes
- `allow-start-dragging` capability added to enable window drag
- Color contrast improved across light themes
- Markdown table borders lightened; inline code visibility fixed in Sleek theme
- Welcome link visibility improved on Corporate Dark
- Icon and rule pill contrast improved for Corporate Dark and Light themes

### CI
- Alternative Apple environment variables passed for notarization
- Keychain hang during codesign resolved

---

## [0.2.0] — 2026-02-28

### Features

#### Shell & UI
- Custom overlay titlebar with Linear-style header layout replacing the default macOS titlebar
- Sidebar logo text increased in size and rendered in pure white
- Add buttons restyled as bordered pill shapes for improved visibility

#### Onboarding
- First-run setup wizard with Attio newsletter subscription step

#### Projects
- Yellow folder icon in the sidebar indicates projects with configuration drift
- Default Agents setting pre-populated into new projects

#### Settings
- Sub-page sidebar navigation for structured settings sections
- Default Agents global preference

#### Analytics
- Amplitude analytics integration with user opt-out support
- Analytics events routed through Rust backend to the Amplitude EU endpoint

#### CI / Distribution
- macOS code signing and notarization in the release workflow

### Fixes
- Analytics events now route correctly through the Rust backend to the EU endpoint
- Attio debug logging removed from newsletter integration
- Settings sub-page sidebar text brightened for legibility
- Error boundary and global error handlers added to surface black-screen failures
- ClerkProvider updated to allow Tauri origins; `.env.example` added

---

## [0.1.0] — 2026-02-27

Initial public release of Automatic — a desktop hub for AI coding agents.

### Core concepts

- **Hub, not executor** — Automatic does not run agents. It exposes an MCP server (stdio transport) that external tools (Claude Code, Cursor, custom agents) connect to in order to pull skills and sync configuration.
- **Skills** — reusable instruction sets with optional companion resources that agents load on demand via the MCP interface.
- **Projects** — workspace configurations that map a local directory to a set of agents, MCP servers, and skills.
- **Memory** — per-project key/value store that agents use to persist context across sessions.
- **Rules** — reusable content blocks that are injected into project instruction files.

### Features

#### Projects
- Three-step project creation wizard
- Auto-detection of installed agents (Claude Code, OpenCode, Codex, Cursor, Kiro, Goose, Warp, Antigravity, and more)
- Agent-specific SVG logos throughout the UI
- Editable project description and directory from the Summary tab
- Memory management tab per project
- One-click MCP server sync to agent config directories
- Skill sync with copy and symlink modes
- Inline editing of local skills within a project
- Unified project instructions and rules generation per template

#### Skills
- Full CRUD skill editor with frontmatter fields (name, description, tags)
- Companion resource discovery and display
- Skill Store integration — browse and install community skills from skills.sh
- Bundled marketplace template skills

#### MCP Marketplace
- Directory of 40 MCP servers with search and category filters
- One-click install into project configuration
- Brand icons via Brandfetch CDN
- Template dependency checking

#### Template Marketplace
- Browse and apply project templates
- Brand icons and indigo-unified theme

#### Dashboard
- Animated tech mesh background
- Getting Started section shown when no projects exist
- Marketplace shortcut cards
- Memory stat card in the project summary grid

#### Settings
- Skill sync mode configuration (copy vs symlink)
- Auto-update via `tauri-plugin-updater` — checks GitHub Releases for new versions, shows release notes, and prompts restart after install

#### MCP Server (agent interface)
- Five tools exposed over stdio transport: `list_skills`, `read_skill`, `list_projects`, `read_project`, `list_mcp_servers`
- Memory tools: `store_memory`, `get_memory`, `list_memories`, `search_memories`, `delete_memory`, `clear_memories`
- Credential retrieval: `get_credential`
- Session tracking: `list_sessions`
- `sync_project` tool — writes agent-specific MCP config files to the project directory

### Fixes
- Correct re-detection of Kiro, Goose, and Antigravity after agent removal
- Prevent removed agents from being re-added on project save/load
- Skill symlink now targets the skill directory, not individual files
- Skill fetch handles mismatched directory names
- Native Tauri dialog used for project deletion confirmation
- Warp removal correctly deletes `WARP.md` via owned config paths
- Junie removal deletes the entire `.junie/` directory

[0.10.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.10.0
[1.0.0-beta.2]: https://github.com/velvet-tiger/automatic/releases/tag/1.0.0-beta.2
[1.0.0-beta.1]: https://github.com/velvet-tiger/automatic/releases/tag/1.0.0-beta.1
[1.0.0-beta1]: https://github.com/velvet-tiger/automatic/releases/tag/1.0.0-beta1
[0.9.1]: https://github.com/velvet-tiger/automatic/releases/tag/0.9.1
[0.9.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.9.0
[0.8.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.8.0
[0.7.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.7.0
[0.6.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.6.0
[0.5.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.5.0
[0.4.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.4.0
[0.3.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.3.0
[0.2.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.2.0
[0.1.0]: https://github.com/velvet-tiger/automatic/releases/tag/0.1.0
