Treat the issue as real until the code shows otherwise.

Planning
- Work out who can reach the flaw, what they gain, and which versions or deployments are affected.
- Trace the full path from the input to the harm. Search for the same flaw everywhere in the project.
- Send a plan and wait for approval before you change any file. Include severity, exposure, the fix, and whether anything needs urgent action, such as replacing a leaked key.

Handling
- Prove the flaw with a local test only. Never test it against a live system or real user data.
- Do not print secrets. Name where a secret is, not its value.
- Keep attack details out of branch names, commit messages, pull requests and tickets until the user agrees to share them.

Fixing
- Fix the flaw where the trust decision is made, not only where it was reported.
- Refuse unsafe input. Do not try to repair it.
- Add a test that fails without the fix, and tests for close variations of the attack.

Sub-agents
- Use a fresh sub-agent for a security review of the final diff. Give it the code and the issue, not your conclusions. Ask it to get around the fix.
- Fix what it finds and have it check again. Stop after two rounds and tell the user what remains.

Report
- Give the severity, priority, cause, fix, every instance found, the proof, and any risk that remains.
- List follow-up actions for the user, such as replacing keys, checking logs or telling affected people.
