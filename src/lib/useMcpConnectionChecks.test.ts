import { beforeEach, describe, expect, it, vi } from "vitest";
import { mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { act, renderHook, waitFor } from "@testing-library/react";
import { deferred } from "../test/integrationFixtures";
import { useMcpConnectionChecks } from "./useMcpConnectionChecks";

const onError = vi.fn();
const show = () =>
  renderHook(({ enabled }) => useMcpConnectionChecks(onError, enabled), { initialProps: { enabled: true } });

describe("useMcpConnectionChecks", () => {
  beforeEach(() => resetInvokeMock());

  it("forgets a run that was going on when it was turned off", async () => {
    let checking = ["linear"];
    mockInvoke({ check_mcp_server_connections: () => ({ statuses: {}, checking, run_id: checking.length ? 1 : null }) });
    const { result, rerender } = show();
    await waitFor(() => expect(result.current.checkingNames.size).toBe(1));

    rerender({ enabled: false });
    expect(result.current.checkingNames.size).toBe(0);
    // The run ended while nobody listened.
    checking = [];
    rerender({ enabled: true });
    await act(async () => {});
    expect(result.current.checkingNames.size).toBe(0);
  });

  it("ignores a reply that was asked for before it was turned off", async () => {
    const reply = deferred<unknown>();
    mockInvoke({ check_mcp_server_connections: () => reply.promise });
    const { result, rerender } = show();
    await act(async () => {});
    rerender({ enabled: false });
    await act(async () => reply.resolve({ statuses: {}, checking: ["linear"], run_id: 1 }));
    expect(result.current.checkingNames.size).toBe(0);
  });
});
