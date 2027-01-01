/** Builders for the Queues tests: a request and a queue with every field set, overridden per test. */
import type { QueueRequest, QueuesOverview, QueueView } from "../lib/queues";

/** The request of session `id`, running unless `over` gives a reason to wait. */
export function requestFixture(id: string, over: Partial<QueueRequest> = {}): QueueRequest {
  return {
    sessionId: id,
    sessionTitle: `Session ${id}`,
    project: "key-app",
    projectName: "App",
    title: `Run ${id}`,
    commands: `make ${id}`,
    since: "2027-01-01T10:00:00Z",
    reason: null,
    blocked: false,
    ...over,
  };
}

/** An empty queue for all projects, one run at a time. */
export function queueFixture(id: string, over: Partial<QueueView> = {}): QueueView {
  return {
    id,
    settings: { name: `Queue ${id}`, useFor: `Use ${id}`, scope: null, maxRunning: 1, heavy: false, alone: false },
    paused: false,
    scopeLabel: "All projects",
    running: [],
    waiting: [],
    ...over,
  };
}

/** What the page reads: `queues`, a limit of 2, and no run from a deleted queue. */
export function overviewFixture(queues: QueueView[], over: Partial<QueuesOverview> = {}): QueuesOverview {
  return { heavyLimit: 2, queues, orphans: [], ...over };
}
