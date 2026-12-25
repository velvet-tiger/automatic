import { useEffect, useId, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronRight, Compass, Plug, Plus, Trash2 } from "lucide-react";
import { DropdownMenu } from "../../../../../components/DropdownMenu";
import { FooterSelect } from "../../../../../components/FooterSelect";
import { AccountStatusBadge } from "../../../../../components/integrations/AccountStatusBadge";
import { ErrorNote } from "../../../../../components/integrations/ErrorNote";
import { IncludedList } from "../../../../../components/integrations/IncludedList";
import { SignInAgain } from "../../../../../components/integrations/SignInAgain";
import { SignInNotices } from "../../../../../components/integrations/SignInNotices";
import { McpServerIcon } from "../../../../../components/McpServerIcon";
import {
  accountOfProject,
  accountToGive,
  isAdded,
  joinWords,
  needsAccount,
  partFacts,
  serverHost,
  type Integration,
} from "../../../../../lib/integrations";
import {
  changeProjectIntegrations,
  dismissIntegrationChangeError,
  isBusy,
  isLocked,
  useIntegrationChange,
} from "../../../../../lib/projectIntegrationChanges";
import { UI2_PANEL_COUNT, UI2_PANEL_HEADING, UI2_PANEL_TEXT_ACTION } from "../../../../../lib/ui2Classes";
import type { IntegrationsList } from "../../../../../lib/useIntegrations";
import type { Project } from "../../types";
import { NOTICE_PRIMARY_BUTTON, NOTICE_SECONDARY_BUTTON, NoticeRow } from "./NoticeRow";

const TEXT_ACTION = `flex items-center gap-1 text-[12px] text-brand hover:text-brand-hover transition-colors font-medium disabled:opacity-50 ${UI2_PANEL_TEXT_ACTION}`;
const MENU_ROW = "w-full flex items-center gap-2 px-3 py-2 hover:bg-bg-input text-left transition-colors";

interface IntegrationsPanelProps {
  project: Project;
  /** local_key of the open project. */
  projectKey: string;
  integrations: IntegrationsList;
  readOnly: boolean;
  archived: boolean;
  /** Edits wait to be saved. A change here reads the project again, so it waits for them. */
  dirty: boolean;
  /** Opens the integration in Library > Integrations. */
  onOpenInLibrary?: (id: string) => void;
  /** Opens the integration's Discover page, where an account is connected. Null opens the grid. */
  onOpenInDiscover?: (id: string | null) => void;
}

/** Why the project's integrations cannot change now, or null when they can. */
function lockedReason({ readOnly, archived }: { readOnly: boolean; archived: boolean }): string | null {
  if (archived) return "This project is archived. Unarchive it to change its integrations.";
  if (readOnly) return "This project is read-only, so its integrations cannot be changed.";
  return null;
}

/**
 * The integrations a project uses, the account each one uses on this
 * computer, and the ones the repository asks for.
 */
export function IntegrationsPanel({
  project,
  projectKey,
  integrations,
  readOnly,
  archived,
  dirty,
  onOpenInLibrary,
  onOpenInDiscover,
}: IntegrationsPanelProps) {
  const { items, error: loadError, reload } = integrations;
  const change = useIntegrationChange(projectKey);
  const { error } = change;
  const [openId, setOpenId] = useState<string | null>(null);

  const locked = lockedReason({ readOnly, archived });
  const blocked = isBusy(change) || isLocked(change) || dirty;

  const attached = project.integrations ?? [];
  const pending = project.pending_integrations ?? [];
  const ignored = project.local_ignored_integrations ?? [];
  const accounts = project.local_integration_accounts ?? {};
  const all = items ?? [];
  const isPending = (item: Integration) => pending.includes(item.id);
  const requests = all.filter((item) => isPending(item) && !ignored.includes(item.id));
  const ignoredRequests = all.filter((item) => isPending(item) && ignored.includes(item.id));
  const used = all.filter((item) => attached.includes(item.id) && !isPending(item));
  const addable = all.filter((item) => isAdded(item) && !attached.includes(item.id));
  const unknown = items === null ? 0 : attached.filter((id) => !all.some((item) => item.id === id)).length;

  const run = async (item: Integration, action: () => Promise<unknown>, failure: string) => {
    await changeProjectIntegrations(projectKey, item.name, failure, action);
    await reload();
  };

  /** `connectionId` is the account the screen named, or null when there is none to give. */
  const use = (item: Integration, connectionId: string | null) =>
    run(
      item,
      () => invoke("attach_integration_to_project", { projectName: projectKey, id: item.id, connectionId }),
      `${item.name} could not be added`,
    );

  const ignore = (item: Integration) =>
    run(
      item,
      () => invoke("ignore_project_integration", { projectName: projectKey, id: item.id }),
      `The request for ${item.name} could not be ignored`,
    );

  return (
    <section>
      {requests.length > 0 && (
        <div className="mb-4 overflow-hidden rounded-lg border border-border-strong/40">
          {requests.map((item) => (
            <RequestRow
              key={item.id}
              item={item}
              canUse={locked === null}
              blocked={blocked}
              onUse={(connectionId) => void use(item, connectionId)}
              onIgnore={() => void ignore(item)}
            />
          ))}
        </div>
      )}

      <div className="mb-3 flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Plug size={13} className="text-brand ui2-panel:text-text-subtle" />
          <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PANEL_HEADING}`}>
            Integrations
          </span>
          {used.length > 0 && (
            <span
              className={`text-[10px] bg-bg-sidebar border border-border-strong/40 rounded-full px-1.5 py-0.5 text-text-muted leading-none ${UI2_PANEL_COUNT}`}
            >
              {used.length}
            </span>
          )}
        </div>
        {locked === null && all.length > 0 && (
          <AddMenu
            addable={addable}
            unconnected={all.some((item) => !isAdded(item) && !attached.includes(item.id))}
            blocked={blocked}
            blockedReason={dirty ? "Wait until your changes are saved" : undefined}
            onAdd={(item, connectionId) => void use(item, connectionId)}
            onBrowse={onOpenInDiscover && (() => onOpenInDiscover(null))}
          />
        )}
      </div>

      <div className="space-y-2">
        {error && <ErrorNote message={error} onDismiss={() => dismissIntegrationChangeError(projectKey)} />}
        {change.phase === "waiting" && (
          <p role="status" className="text-[12px] text-text-muted">
            Waiting for this project's changes to be saved…
          </p>
        )}
        <SignInNotices ids={used.map((item) => item.id)} />
        {loadError && <ErrorNote message={loadError} onRetry={() => void reload()} />}
        {locked && <p className="text-[12px] text-text-muted">{locked}</p>}
        {items === null && !loadError && <p className="pl-1 text-[12px] text-text-muted">Loading integrations…</p>}
        {items !== null && used.length === 0 && unknown === 0 && (
          <p className="pl-1 text-[12px] text-text-muted">
            {all.length === 0
              ? "No integrations yet. The first ones arrive with an update to Automatic's library."
              : "This project uses no integrations."}
          </p>
        )}
        {used.map((item) => (
          <UsedRow
            key={item.id}
            item={item}
            projectKey={projectKey}
            chosenAccountId={accounts[item.id]}
            open={openId === item.id}
            onToggle={() => setOpenId(openId === item.id ? null : item.id)}
            locked={locked !== null}
            blocked={blocked}
            onChooseAccount={(connectionId) =>
              void run(
                item,
                () => invoke("set_project_integration_account", { projectName: projectKey, id: item.id, connectionId }),
                `The ${item.name} account could not be changed`,
              )
            }
            onRemove={() =>
              void run(
                item,
                () => invoke("detach_integration_from_project", { projectName: projectKey, id: item.id }),
                `${item.name} could not be removed`,
              )
            }
            onConnect={onOpenInDiscover && (() => onOpenInDiscover(item.id))}
            onOpenInLibrary={onOpenInLibrary && (() => onOpenInLibrary(item.id))}
          />
        ))}
        {ignoredRequests.map((item) => (
          <IgnoredRow
            key={item.id}
            item={item}
            canUse={locked === null}
            blocked={blocked}
            onUse={(connectionId) => void use(item, connectionId)}
          />
        ))}
        {unknown > 0 && (
          <p className="pl-1 text-[12px] text-text-muted">
            This project also asks for {unknown === 1 ? "an integration" : `${unknown} integrations`} this computer does
            not have. Update Automatic to get {unknown === 1 ? "it" : "them"}.
          </p>
        )}
      </div>
    </section>
  );
}

/**
 * The buttons that accept an integration. They name the account the project
 * gets. With several accounts the user picks one first. `onUse` gets null when
 * there is no account to give.
 */
function UseIntegration({
  item,
  blocked,
  buttonClass,
  onUse,
}: {
  item: Integration;
  blocked: boolean;
  buttonClass: string;
  onUse: (connectionId: string | null) => void;
}) {
  const [account, setAccount] = useState("");
  const choose = item.connections.length > 1;
  const chosen = item.connections.some((c) => c.id === account) ? account : "";
  return (
    <>
      {choose && (
        <FooterSelect
          size="field"
          className="w-44"
          label={`${item.name} account to use`}
          value={chosen}
          onChange={setAccount}
          disabled={blocked}
          options={[
            { value: "", label: "Choose an account…" },
            ...item.connections.map((c) => ({ value: c.id, label: c.label })),
          ]}
        />
      )}
      {!choose && accountToGive(item) && (
        <span className="max-w-48 truncate text-[12px] text-text-muted">{accountToGive(item)}</span>
      )}
      <button
        type="button"
        onClick={() => onUse(choose ? chosen : (item.connections[0]?.id ?? null))}
        disabled={blocked || (choose && chosen === "")}
        className={buttonClass}
      >
        Use {item.name}
      </button>
    </>
  );
}

function RequestRow({
  item,
  canUse,
  blocked,
  onUse,
  onIgnore,
}: {
  item: Integration;
  canUse: boolean;
  blocked: boolean;
  onUse: (connectionId: string | null) => void;
  onIgnore: () => void;
}) {
  const facts = partFacts(item);
  const hosts = [...new Set(item.servers.map(serverHost))];
  return (
    <NoticeRow
      severity="warning"
      title={`This repository asks to use ${item.name}.`}
      actions={
        <>
          {canUse && <UseIntegration item={item} blocked={blocked} buttonClass={NOTICE_PRIMARY_BUTTON} onUse={onUse} />}
          <button type="button" onClick={onIgnore} disabled={blocked} className={NOTICE_SECONDARY_BUTTON}>
            Ignore
          </button>
        </>
      }
    >
      {facts.length > 0 && `It adds ${joinWords(facts)}. `}
      {hosts.length > 0 && `Agents connect to ${joinWords(hosts)}. `}
      Nothing is set up until you accept.
    </NoticeRow>
  );
}

function IgnoredRow({
  item,
  canUse,
  blocked,
  onUse,
}: {
  item: Integration;
  canUse: boolean;
  blocked: boolean;
  onUse: (connectionId: string | null) => void;
}) {
  return (
    <div className="flex flex-wrap items-center gap-3 rounded-lg border border-dashed border-border-strong/40 px-3 py-2.5 ui2-panel:border-line">
      <McpServerIcon icon={item.icon} title={item.name} size={18} />
      <div className="min-w-0 flex-1 basis-48">
        <div className="truncate text-[13px] text-text-muted">{item.name}</div>
        <div className="text-[11px] text-text-muted">
          The repository asks for it. You ignored it on this computer, so nothing is set up.
        </div>
      </div>
      {canUse && (
        <div className="flex flex-wrap items-center gap-3">
          <UseIntegration item={item} blocked={blocked} buttonClass={TEXT_ACTION} onUse={onUse} />
        </div>
      )}
    </div>
  );
}

/** "Add from Library", with a second step when the integration has several accounts. */
function AddMenu({
  addable,
  unconnected,
  blocked,
  blockedReason,
  onAdd,
  onBrowse,
}: {
  addable: Integration[];
  /** Some installed integrations are not offered, because none of their accounts is connected. */
  unconnected: boolean;
  blocked: boolean;
  blockedReason: string | undefined;
  onAdd: (item: Integration, connectionId: string | null) => void;
  onBrowse?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [choosingId, setChoosingId] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const choosing = addable.find((item) => item.id === choosingId) ?? null;

  const trigger = useRef<HTMLButtonElement>(null);
  const firstAccount = useRef<HTMLButtonElement>(null);
  const questionId = useId();
  /** The trigger is off while the choice is carried out, so focus returns once it is on again. */
  const returnFocus = useRef(false);

  const close = () => {
    setOpen(false);
    setChoosingId(null);
  };

  // The second step removes the button that had focus.
  useEffect(() => {
    if (choosingId !== null) firstAccount.current?.focus();
  }, [choosingId]);

  useEffect(() => {
    if (blocked || open || !returnFocus.current) return;
    returnFocus.current = false;
    // Focus the user has moved somewhere else meanwhile stays there.
    if (document.activeElement === null || document.activeElement === document.body) trigger.current?.focus();
  });

  useEffect(() => {
    if (!open) return;
    const onPress = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      close();
      trigger.current?.focus();
    };
    document.addEventListener("mousedown", onPress);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPress);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const add = (item: Integration, connectionId: string | null) => {
    returnFocus.current = true;
    close();
    onAdd(item, connectionId);
  };

  const pick = (item: Integration) => {
    if (item.connections.length > 1) setChoosingId(item.id);
    else add(item, item.connections[0]?.id ?? null);
  };

  return (
    <div ref={root} className="relative">
      <button
        ref={trigger}
        type="button"
        onClick={() => (open ? close() : setOpen(true))}
        disabled={blocked}
        title={blockedReason}
        aria-expanded={open}
        className={TEXT_ACTION}
      >
        <Plus size={12} /> Add from Library
      </button>
      {open && !blocked && (
        <DropdownMenu className="absolute right-0 w-72 bg-bg-sidebar border border-border-strong rounded-lg shadow-xl z-50 max-h-72 overflow-y-auto ui2-panel:border-line">
          {choosing ? (
            <div role="group" aria-labelledby={questionId} className="py-1">
              <p id={questionId} className="px-3 py-2 text-[12px] text-text-muted">
                Which {choosing.name} account should this project use?
              </p>
              {choosing.connections.map((account, index) => (
                <button
                  key={account.id}
                  ref={index === 0 ? firstAccount : undefined}
                  type="button"
                  onClick={() => add(choosing, account.id)}
                  className={MENU_ROW}
                >
                  <span className="min-w-0 flex-1 truncate text-[12px] font-medium text-text-base">{account.label}</span>
                  <AccountStatusBadge item={choosing} status={account.status} />
                </button>
              ))}
            </div>
          ) : (
            <div className="py-1">
              {addable.length === 0 && (
                <div className="px-3 py-2 text-[12px] text-text-muted italic">
                  {unconnected
                    ? "Some integrations are not connected yet. Browse integrations to connect one."
                    : "All integrations already added."}
                </div>
              )}
              {addable.map((item) => (
                <button key={item.id} type="button" onClick={() => pick(item)} className={MENU_ROW}>
                  <McpServerIcon icon={item.icon} title={item.name} size={16} />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[12px] font-medium text-text-base">{item.name}</span>
                    {item.connections.length < 2 && accountToGive(item) && (
                      <span className="block truncate text-[11px] text-text-muted">{accountToGive(item)}</span>
                    )}
                  </span>
                </button>
              ))}
              {onBrowse && (
                <button
                  type="button"
                  onClick={() => {
                    close();
                    onBrowse();
                  }}
                  className={`${MENU_ROW} mt-1 border-t border-border-strong/40 text-[12px] text-text-muted ui2-panel:border-line`}
                >
                  <Compass size={14} /> Browse integrations
                </button>
              )}
            </div>
          )}
        </DropdownMenu>
      )}
    </div>
  );
}

/** Why a project that uses `item` has no account. */
function missingAccountReason(item: Integration, chosenAccountId: string | undefined): string {
  if (item.connections.length === 0) return `No ${item.name} account is connected.`;
  const chosen = item.connections.find((c) => c.id === chosenAccountId);
  if (chosen) return `The ${chosen.label} account no longer connects to ${item.name}. Choose or connect another one.`;
  return "Choose an account for this project.";
}

function UsedRow({
  item,
  projectKey,
  chosenAccountId,
  open,
  onToggle,
  locked,
  blocked,
  onChooseAccount,
  onRemove,
  onConnect,
  onOpenInLibrary,
}: {
  item: Integration;
  projectKey: string;
  /** The account the user chose here. The project can have lost it since. */
  chosenAccountId: string | undefined;
  open: boolean;
  onToggle: () => void;
  /** Read-only or archived: shown, but not changed. */
  locked: boolean;
  blocked: boolean;
  onChooseAccount: (connectionId: string) => void;
  onRemove: () => void;
  onConnect?: () => void;
  onOpenInLibrary?: () => void;
}) {
  const account = accountOfProject(item, projectKey);
  const missing = needsAccount(item) && !account ? missingAccountReason(item, chosenAccountId) : null;
  return (
    <div
      className={`rounded-lg border bg-bg-input transition-colors ui2-panel:bg-transparent ${
        open ? "border-brand/40" : "border-border-strong/40 ui2-panel:border-line"
      }`}
    >
      <div className="flex items-center gap-3 px-3 py-2.5">
        <McpServerIcon icon={item.icon} title={item.name} size={18} />
        <button type="button" onClick={onToggle} aria-expanded={open} className="flex min-w-0 flex-1 items-center gap-2 text-left">
          <div className="min-w-0 flex-1">
            <div className="truncate text-[13px] font-medium text-text-base">{item.name}</div>
            <div className="truncate text-[11px] text-text-muted">
              {account ? `${account.label} · ` : ""}
              {partFacts(item).join(", ")}
            </div>
            {missing && <div className="text-[11px] text-text-muted">{missing}</div>}
          </div>
          <ChevronRight size={12} className={`shrink-0 text-text-muted transition-transform ${open ? "rotate-90" : ""}`} />
        </button>
        <AccountStatusBadge item={item} status={account?.status} />
        {!locked && (
          <button
            type="button"
            onClick={onRemove}
            disabled={blocked}
            title="Remove"
            aria-label={`Remove ${item.name}`}
            className="shrink-0 rounded p-1.5 text-text-muted transition-colors hover:bg-danger/10 hover:text-danger disabled:opacity-50"
          >
            <Trash2 size={12} />
          </button>
        )}
      </div>
      {open && (
        <div className="space-y-5 border-t border-border-strong/40 px-4 py-4 ui2-panel:border-line">
          {needsAccount(item) && (
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
              <div>
                <p className="text-[12px] font-medium text-text-base">Account</p>
                <p className="text-[11px] text-text-muted">Only on this computer. Teammates choose their own.</p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {account && <SignInAgain item={item} account={account} />}
                {item.connections.length > 0 && (
                  <FooterSelect
                    size="field"
                    className="w-56"
                    label={`${item.name} account`}
                    value={account?.id ?? ""}
                    onChange={onChooseAccount}
                    disabled={locked || blocked}
                    options={[
                      ...(account ? [] : [{ value: "", label: "Choose an account…", disabled: true }]),
                      ...item.connections.map((c) => ({ value: c.id, label: c.label })),
                    ]}
                  />
                )}
                {item.connections.length === 0 && onConnect && (
                  <button type="button" onClick={onConnect} className={NOTICE_PRIMARY_BUTTON}>
                    Connect account
                  </button>
                )}
              </div>
            </div>
          )}
          <IncludedList item={item} />
          {onOpenInLibrary && (
            <button type="button" onClick={onOpenInLibrary} className={TEXT_ACTION}>
              Open in Library
            </button>
          )}
        </div>
      )}
    </div>
  );
}
