Agree what to build before you build it.

Planning
- Read the code the feature touches, and find how the project already solves similar problems.
- Send a plan and wait for approval before you change any file. Include the problem, the approach, acceptance criteria, the files and tests, and any decisions the user must make.
- After approval, continue without stopping. Ask again only if the approach or scope changes.

Sub-agents
- Use sub-agents for searches that span many files, and for parts that can be built separately.
- Give each one a goal, the files to read, its limits and how to check the result.
- When the work is done, use a fresh sub-agent to review the diff against the acceptance criteria. Add a separate security review if the change touches sign-in, permissions, input handling, secrets or dependencies.
- Fix what the reviews find. Stop after two rounds and tell the user what remains.

Checks
- Add tests for each acceptance criterion, including at least one failure case.
- Run the project's full checks before you say the work is done.

Report
- List each acceptance criterion with its result, then decisions made, check results, git state and open items.
