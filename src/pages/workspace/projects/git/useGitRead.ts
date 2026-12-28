import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { repositoryArgs, useRepository } from "./repository";

/**
 * One read's state. A read that runs again keeps showing the last value
 * until the new one arrives, so a refresh does not flash.
 */
export type GitRead<T> =
  | { status: "loading" }
  | { status: "loaded"; value: T }
  | { status: "failed"; error: string; last: T | null };

export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Run `command` with `args` and parse its reply. Runs again whenever
 * `identity` or `refresh` changes. A new `identity` (such as another file)
 * starts from loading; a new `refresh` (such as the refresh tick) keeps
 * the last value until the reply. A reply that arrives after a newer read
 * started is dropped. `null` for `command` reads nothing. The read is of
 * the repository {@link useRepository} names, which counts as part of
 * `identity`.
 *
 * @param command the Tauri command, or null to skip the read
 * @param args the command's arguments, read when the read runs
 * @param parse checks the reply and returns it typed
 * @param identity changes when the read asks for something else
 * @param refresh changes when the same thing should be read again
 */
export function useGitRead<T>(
  command: string | null,
  args: Record<string, unknown>,
  parse: (value: unknown) => T,
  identity: string,
  refresh: number | string = 0,
): GitRead<T> {
  const [state, setState] = useState<GitRead<T>>({ status: "loading" });
  const repository = useRepository();
  // Read inside the effect, so a new args object each render does not rerun it.
  const latest = useRef({ args, parse });
  latest.current = { args: { ...args, ...repositoryArgs(repository) }, parse };
  const last = useRef<{ identity: string | null; value: T | null }>({ identity: null, value: null });
  const identityKey = `${command ?? ""}\n${repository ?? ""}\n${identity}`;

  useEffect(() => {
    if (command === null) return;
    let current = true;
    if (last.current.identity !== identityKey) {
      last.current = { identity: identityKey, value: null };
      setState({ status: "loading" });
    }
    invoke<unknown>(command, latest.current.args)
      .then((reply) => {
        if (!current) return;
        const value = latest.current.parse(reply);
        last.current = { identity: identityKey, value };
        setState({ status: "loaded", value });
      })
      .catch((error: unknown) => {
        if (current) setState({ status: "failed", error: errorText(error), last: last.current.value });
      });
    return () => {
      current = false;
    };
  }, [command, identityKey, refresh]);

  return state;
}

/** The value a read shows: the loaded one, or the last one while a failed read shows its error. */
export function readValue<T>(read: GitRead<T>): T | null {
  if (read.status === "loaded") return read.value;
  if (read.status === "failed") return read.last;
  return null;
}
