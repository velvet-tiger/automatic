import type { Integration } from "../../lib/integrations";
import { needsAccount } from "../../lib/integrations";
import { McpConnectionBadge, StatusDotLabel, type McpConnectionStatus } from "../McpConnectionBadge";

/**
 * The state of the account in use. Without one, it says "Needs connecting"
 * when the integration needs an account, and shows nothing otherwise.
 */
export function AccountStatusBadge({
  item,
  status,
  checking = false,
}: {
  item: Integration;
  status: McpConnectionStatus | undefined;
  checking?: boolean;
}) {
  if (status) return <McpConnectionBadge status={status} checking={checking} />;
  if (!needsAccount(item)) return null;
  return <StatusDotLabel label="Needs connecting" tone="warning" title={`Connect your ${item.name} account to use it.`} />;
}
