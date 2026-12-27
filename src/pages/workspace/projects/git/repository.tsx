import { createContext, useContext, type ReactNode } from "react";

/**
 * Which repository the git reads and actions below act on. A project folder
 * can hold several repositories without being one itself. Every read and
 * action then names one of them. Null means the project folder's own.
 */
const RepositoryContext = createContext<string | null>(null);

/** Scopes every git read and action in `children` to the repository `name`. */
export function RepositoryProvider({ name, children }: { name: string | null; children: ReactNode }) {
  return <RepositoryContext.Provider value={name}>{children}</RepositoryContext.Provider>;
}

/** The repository git reads and actions here act on. Null for the project folder's own. */
export function useRepository(): string | null {
  return useContext(RepositoryContext);
}

/** `repository` as a git command's argument. Left out for the project folder's own. */
export function repositoryArgs(repository: string | null): { repository?: string } {
  return repository === null ? {} : { repository };
}
