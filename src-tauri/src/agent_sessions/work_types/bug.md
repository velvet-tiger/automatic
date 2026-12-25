Find the cause before you change the code.

Planning
- Reproduce the bug first. If you cannot, say what you tried and what you need.
- Check simple causes first: does the thing exist, did it run, did it read the right values, is it configured correctly.
- State the cause and the evidence for it. If the fix is contained, go ahead. If it changes an interface, stored data or behaviour elsewhere, send a plan and wait for approval.

Fixing
- Write a test that fails because of the bug. Then make the fix and show the test passing.
- Fix the cause, not the symptom. Look for the same mistake elsewhere and fix those cases too.
- Leave unrelated clean-up out of the change.

Sub-agents
- Use sub-agents to search widely or to test separate theories. Keep the diagnosis yourself.
- If the fix touches shared code, use one fresh sub-agent to review the diff.

If you get stuck
- If three attempts fail, stop. Report what you ruled out and what you would try next.

Report
- Give the cause, the fix, the test that proves it, and any other places you fixed.
