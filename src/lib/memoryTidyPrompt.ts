/**
 * The first message of a session that tidies a project's Automatic
 * memories. The Memory tab puts it in a new chat in the project's Sessions area,
 * where the user reads it and presses Send.
 *
 * The agent must show its proposal and wait for approval before it changes
 * anything, because deleted memories cannot be restored.
 */

/** The smallest number of memories worth tidying. */
export const MIN_MEMORIES_TO_TIDY = 2;

/** The tidy-up prompt for a project with `count` memories. */
export function memoryTidyPrompt(projectName: string, count: number): string {
  return `Reconcile, tidy and reduce the Automatic memories for the project "${projectName}". It has ${count} memories now.

Use the Automatic MCP tools for this project: automatic_list_memories, automatic_get_memory, automatic_store_memory and automatic_delete_memory. If they are not available, stop and tell me.

1. Read every memory.
2. Where a memory names a file, function, setting, branch or decision, check the code or git history to see whether it is still true.
3. Sort the memories into these groups:
   - Merge: memories that cover the same topic. Give the merged key and text.
   - Rewrite: memories that are true but unclear, too long, or under a poor key.
   - Delete: memories that are stale, wrong, duplicated, or only mattered to one past session.
   - Keep: memories that are fine as they are. Give only a count.
4. Show me the proposal as a table, grouped as above, with a one-line reason for each change. Then stop and wait for my approval. Do not change any memory before I approve.
5. After I approve, apply the changes. Use hierarchical keys such as conventions/naming or decisions/auth-approach. Keep each memory to one fact, with the reason where it matters. Set source to "memory tidy" and today's date. Store each merged or rewritten memory before you delete the memories it replaces.
6. Report the number of memories before and after, and list anything you were not sure about.`;
}
