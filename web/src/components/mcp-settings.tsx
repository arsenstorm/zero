import {
  type ChangeEvent,
  type FormEvent,
  memo,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { fenced } from "../lib/parity";
import {
  argsLine,
  argsOf,
  blankServer,
  invoked,
  type McpServer,
  type McpValue,
  outcome,
  toSave,
} from "../lib/settings";
import { errorText, useZero, zero } from "../lib/zero";
import { Confirm } from "./confirm";
import { Choice, Frame, Section, Switch } from "./settings";
import { panel, Sheet } from "./sign-ins";
import { Anchor } from "./ui/anchor";
import { RowMenu } from "./ui/context-menu";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { button, field, ghost, more, primary } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

const MCP_API = /^(?<host>mcp|api)\./u;

// A server's values are typed in its sheet: through the relay it isn't added or edited here. zerod takes the rest from
// a paired browser wherever it is (devices.rs OWN_OPS): on or off, and Delete.
const relayedEdit =
  "Add or edit a server in Zero on the machine itself: its values aren't typed through the relay";

// Until the list comes, Skullet draws two rows in its shape.
const sample: McpServer[] = [1, 2].map((n) => ({
  ...blankServer(),
  id: `${n}`,
  name: "A server",
  command: "npx",
  args: ["-y", "an-mcp-server"],
}));

const reloadServers = () => zero.loadMcpServers().catch(() => undefined);

// Settings › MCP servers: Zero's own servers, given to every agent it starts (or a workspace's), each on or off.
export function McpSettings() {
  const status = useZero((s) => s.status);
  const servers = useZero((s) => s.mcpServers);
  const workspaces = useZero((s) => s.workspaces);
  const relayed = useZero((s) => s.relayed) ?? false;
  const off = fenced(relayed) ? relayedEdit : undefined;
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<McpServer | null>(null);
  const [deleting, setDeleting] = useState<McpServer | null>(null);
  const [signing, setSigning] = useState<{ name: string; page: string } | null>(
    null
  );
  // Where focus goes as the sheet closes, or once a server is deleted (its ⋯ went with it): Add server. Found on the
  // page: Skullet's Skeleton rewrites the elements it is handed, and a ref on one is lost.
  const add = useRef<HTMLElement | null>(null);
  const toAdd = useCallback(
    () =>
      requestAnimationFrame(() => {
        add.current = document.querySelector<HTMLElement>(
          "#zero-s-servers button"
        );
        add.current?.focus();
      }),
    []
  );
  const read = useCallback(() => {
    outcome(zero.loadMcpServers(), "read its MCP servers", setError);
  }, []);
  useEffect(() => {
    // A read that lands clears the line: a refusal before the link was back isn't said for good.
    if (status === "ready") {
      read();
    }
  }, [status, read]);
  // Refused, with nothing read before: no bones for what isn't coming, and Try again reads again.
  const retry = error && !servers ? read : undefined;
  // A sign-in ends in its own tab, and zerod says nothing of it: the list is read again when this one is come back to.
  useEffect(() => {
    const readServers = () => {
      if (zero.state.status === "ready") {
        zero.loadMcpServers().catch(() => undefined);
      }
    };
    addEventListener("focus", readServers);
    return () => removeEventListener("focus", readServers);
  }, []);
  const run = useCallback(
    (what: string, work: Promise<unknown>) =>
      work.then(
        () => {
          setError(null);
          return zero.loadMcpServers();
        },
        (e: Error) => setError(`Zero couldn't ${what}: ${e.message}`)
      ),
    []
  );
  const signIn = useCallback(
    (s: McpServer) =>
      zero.mcpSignIn(s.id).then(
        (page) => setSigning({ name: s.name, page }),
        (e: Error) => setError(`Zero couldn't start its sign-in: ${e.message}`)
      ),
    []
  );
  const addServer = useCallback(() => setEditing(blankServer()), []);
  const closeEditor = useCallback(() => {
    setEditing(null);
    toAdd();
  }, [toAdd]);
  const closeSignIn = useCallback(() => {
    setSigning(null);
    reloadServers();
  }, []);
  const stopDeleting = useCallback(() => setDeleting(null), []);
  // Closes at once: it goes from the list (zero.guess); refused, it comes back and the Rail says why.
  const runDelete = useCallback(() => {
    if (!deleting) {
      return;
    }
    zero.deleteMcpServer(deleting.id).then(
      () => zero.loadMcpServers(),
      (e) => zero.fail(`Zero couldn't delete it: ${errorText(e)}`)
    );
    toAdd();
  }, [deleting, toAdd]);
  const where = (server: McpServer) =>
    server.workspaces.length
      ? server.workspaces
          .map((id) => workspaces.find((w) => w.id === id)?.name ?? id)
          .join(", ")
      : "Every workspace";
  return (
    <Frame error={error} retry={retry} title="MCP servers">
      {!retry && (
        <Skeleton data={servers} label="Loading the servers" sample={sample}>
          {(listed) => (
            <Section
              accessory={
                <button
                  className={ghost}
                  disabled={!!off}
                  onClick={addServer}
                  title={off}
                  type="button"
                >
                  <Icon className="size-4" name="plus" />
                  Add server
                </button>
              }
              title="Zero's servers"
            >
              {listed.map((server) => (
                <ServerRow
                  edit={setEditing}
                  key={server.id}
                  off={off}
                  relayed={relayed}
                  remove={setDeleting}
                  run={run}
                  server={server}
                  signIn={signIn}
                  where={where(server)}
                />
              ))}
              {!listed.length && (
                <li className="text-muted flex h-[60px] items-center px-4 text-sm md:h-[52px]">
                  None yet
                </li>
              )}
            </Section>
          )}
        </Skeleton>
      )}
      {editing ? (
        <EditServer
          finalFocus={add}
          kept={editing}
          onClose={closeEditor}
          saved={reloadServers}
        />
      ) : null}
      {signing ? (
        <SignIn {...signing} onClose={closeSignIn} relayed={relayed} />
      ) : null}
      {deleting ? (
        <Confirm
          action="Delete"
          detail="Agents get it no more, from each task's next start."
          onClose={stopDeleting}
          run={runDelete}
          title={`Delete ${deleting.name}?`}
        />
      ) : null}
    </Frame>
  );
}

// One of Zero's servers: its name, where agents get it, whether it waits for a sign-in, on or off, and its menu.
function ServerLine({
  server: s,
  where,
  relayed,
  off,
  edit,
  remove,
  signIn,
  run,
}: {
  server: McpServer;
  where: string;
  relayed: boolean;
  off?: string;
  edit: (s: McpServer) => void;
  remove: (s: McpServer) => void;
  signIn: (s: McpServer) => unknown;
  run: (what: string, work: Promise<unknown>) => unknown;
}) {
  // Zero signs in to it itself (it says which it does): what it knows of that, beside its name.
  const needs = !s.signedIn && (s.waiting || s.notNow);
  const editIt = useCallback(() => edit(s), [edit, s]);
  const reload = useCallback(
    () => run("reload it", zero.reloadMcpServer(s.id)),
    [run, s.id]
  );
  const signInIt = useCallback(() => signIn(s), [signIn, s]);
  const removeIt = useCallback(() => remove(s), [remove, s]);
  const turn = useCallback(
    (enabled: boolean) => run("save it", zero.saveMcpServer({ ...s, enabled })),
    [run, s]
  );
  const items = (
    <>
      <DropdownMenuItem disabled={!!off} onClick={editIt} title={off}>
        <Icon name="pen" />
        Edit
      </DropdownMenuItem>
      {s.command && s.enabled ? (
        <DropdownMenuItem
          onClick={reload}
          title="Running tasks start it again with what's saved"
        >
          <Icon name="arrow-rotate-clockwise" />
          Reload in running tasks
        </DropdownMenuItem>
      ) : null}
      {/* Only where Zero knows of a sign-in: started on a server that has none, it would wait for one for good. */}
      {s.signedIn || needs ? (
        <DropdownMenuItem onClick={signInIt}>
          <Icon name="key" />
          {s.signedIn ? "Reauthenticate" : "Sign in"}
        </DropdownMenuItem>
      ) : null}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={removeIt}>
        <Icon name="trash" />
        Delete
      </DropdownMenuItem>
    </>
  );
  return (
    <RowMenu items={items}>
      <li className="flex min-h-[60px] items-center gap-3 py-2 pr-2 pl-3 md:h-[52px] md:py-0">
        <ServerMark server={s} site={!relayed} />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          {/* On a phone its pills go under its name: beside it, both are cut to a few letters. */}
          <span className="flex gap-x-2 gap-y-1 text-[15px] font-medium max-md:flex-col md:items-center md:text-sm">
            {/* Its address or command, on hover: the row is its name. */}
            <span
              className="truncate md:max-w-[60%] md:shrink-0"
              title={invoked(s)}
            >
              {s.name}
            </span>
            <span className="flex min-w-0 items-center gap-2">
              <span
                className="bg-well text-muted min-w-0 truncate rounded-full px-2 py-px text-xs font-medium"
                title={where}
              >
                {where}
              </span>
              {needs ? (
                <span
                  className="bg-orange/12 text-orange shrink-0 rounded-full px-2 py-px text-xs font-medium"
                  title={
                    s.notNow
                      ? "You said Not now, so Zero asks no more. Tasks can't use it until you sign in."
                      : "Tasks can't use it until you sign in."
                  }
                >
                  Sign-in required
                </span>
              ) : null}
            </span>
          </span>
        </div>
        {needs ? (
          <button
            className={`${ghost} max-md:hidden`}
            onClick={signInIt}
            type="button"
          >
            Sign in
          </button>
        ) : null}
        <Switch label={`${s.name} on`} on={s.enabled} onChange={turn} />
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for ${s.name}`}
            className={more}
          >
            <Icon className="size-4" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">{items}</DropdownMenuContent>
        </DropdownMenu>
      </li>
    </RowMenu>
  );
}

const ServerRow = memo(ServerLine);

// A server added or changed: what runs it, its values, and where agents get it.
function EditServer({
  kept,
  finalFocus,
  onClose,
  saved,
}: {
  kept: McpServer;
  finalFocus: RefObject<HTMLElement | null>;
  onClose: () => void;
  saved: () => void;
}) {
  const workspaces = useZero((s) => s.workspaces);
  const [server, setServer] = useState(kept);
  const [remote, setRemote] = useState(!!kept.url);
  const [args, setArgs] = useState(argsLine(kept.args));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const values = remote ? server.headers : server.env;
  const setValues = useCallback(
    (list: McpValue[]) =>
      setServer((was) =>
        remote ? { ...was, headers: list } : { ...was, env: list }
      ),
    [remote]
  );
  const sent = toSave({ ...server, args: argsOf(args) }, remote);
  const ready = server.name.trim() && (remote ? sent.url : sent.command);
  const save = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      setBusy(true);
      try {
        await zero.saveMcpServer(sent);
        saved();
        onClose();
      } catch (failure) {
        setError(
          `Zero couldn't save it: ${failure instanceof Error ? failure.message : String(failure)}`
        );
        setBusy(false);
      }
    },
    [sent, saved, onClose]
  );
  const typeName = useCallback((e: ChangeEvent<HTMLInputElement>) => {
    const name = e.target.value;
    setServer((was) => ({ ...was, name }));
  }, []);
  const typeUrl = useCallback((e: ChangeEvent<HTMLInputElement>) => {
    const url = e.target.value;
    setServer((was) => ({ ...was, url }));
  }, []);
  const typeCommand = useCallback((e: ChangeEvent<HTMLInputElement>) => {
    const command = e.target.value;
    setServer((was) => ({ ...was, command }));
  }, []);
  const typeArgs = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setArgs(e.target.value),
    []
  );
  const turnLazy = useCallback(
    (lazy: boolean) => setServer((was) => ({ ...was, lazy })),
    []
  );
  const everyWorkspace = useCallback(
    () => setServer((was) => ({ ...was, workspaces: [] })),
    []
  );
  const toggleWorkspace = useCallback(
    (id: string) =>
      setServer((was) => ({
        ...was,
        workspaces: was.workspaces.includes(id)
          ? was.workspaces.filter((other) => other !== id)
          : [...was.workspaces, id],
      })),
    []
  );
  const label = "flex flex-col gap-1.5 text-sm font-medium";
  // One of a few, picked or not: as the sheets' other picks (Add account's providers).
  const chip = `${button} rounded-full bg-well aria-pressed:bg-knob aria-pressed:text-on-knob`;
  return (
    // Left by Cancel or Save alone: Esc or a click outside would lose what was typed.
    <Sheet
      finalFocus={finalFocus}
      locked
      onClose={onClose}
      title={kept.id ? `Edit ${kept.name}` : "Add an MCP server"}
      width="w-[min(480px,calc(100vw-2rem))]"
    >
      <form
        className={`${panel} flex min-h-0 flex-1 flex-col gap-4 p-4`}
        onSubmit={save}
      >
        <div className="-mx-1 flex min-h-0 flex-col gap-4 overflow-y-auto px-1 pb-1">
          {/* A kept server's name is its id: in the title, not a field. */}
          {!kept.id && (
            <label className={label}>
              Name
              <input
                autoFocus
                className={field}
                data-1p-ignore
                onChange={typeName}
                placeholder="Linear"
                value={server.name}
              />
            </label>
          )}
          <fieldset
            aria-label="Runs"
            className="flex min-w-0 flex-wrap gap-1.5"
          >
            {(["A command", "At a URL"] as const).map((kind, at) => (
              <Pick
                className={chip}
                key={kind}
                pick={setRemote}
                pressed={remote === !!at}
                value={!!at}
              >
                {kind}
              </Pick>
            ))}
          </fieldset>
          {remote ? (
            <label className={label}>
              URL
              <input
                className={`${field} font-mono`}
                data-1p-ignore
                onChange={typeUrl}
                placeholder="https://mcp.example.com/mcp"
                spellCheck={false}
                value={server.url ?? ""}
              />
            </label>
          ) : (
            <>
              <label className={label}>
                Command
                <input
                  className={`${field} font-mono`}
                  data-1p-ignore
                  onChange={typeCommand}
                  placeholder="npx"
                  spellCheck={false}
                  value={server.command ?? ""}
                />
              </label>
              <label className={label}>
                Arguments
                <input
                  className={`${field} font-mono`}
                  data-1p-ignore
                  onChange={typeArgs}
                  placeholder="-y @acme/mcp"
                  spellCheck={false}
                  value={args}
                />
              </label>
              <div className="flex items-center justify-between gap-3">
                <div className="flex flex-col gap-0.5">
                  <span className="text-sm font-medium">
                    Start when first used
                  </span>
                  <span className="text-muted text-xs">
                    Agents see its tools at once; it starts on the first call.
                  </span>
                </div>
                <Switch
                  label="Start when first used"
                  on={server.lazy ?? false}
                  onChange={turnLazy}
                />
              </div>
            </>
          )}
          <Values
            kept={[...kept.env, ...kept.headers]
              .filter((v) => v.from === "file")
              .map((v) => v.name)}
            setValues={setValues}
            title={remote ? "Headers" : "Environment"}
            values={values}
          />
          <fieldset className="flex min-w-0 flex-col gap-2">
            <legend className="mb-2 text-sm font-medium">Workspaces</legend>
            <div className="flex flex-wrap gap-1.5">
              <button
                aria-pressed={!server.workspaces.length}
                className={chip}
                onClick={everyWorkspace}
                type="button"
              >
                Every workspace
              </button>
              {workspaces.map((w) => (
                <Pick
                  className={`${chip} max-w-full truncate`}
                  key={w.id}
                  pick={toggleWorkspace}
                  pressed={server.workspaces.includes(w.id)}
                  title={w.name}
                  value={w.id}
                >
                  {w.name}
                </Pick>
              ))}
            </div>
          </fieldset>
        </div>
        {error ? (
          <p className="text-red text-sm" role="alert">
            {error}
          </p>
        ) : null}
        <div className="flex shrink-0 justify-end gap-2">
          <button
            className={button}
            disabled={busy}
            onClick={onClose}
            type="button"
          >
            Cancel
          </button>
          <button className={primary} disabled={!ready || busy} type="submit">
            Save
          </button>
        </div>
      </form>
    </Sheet>
  );
}

// One of a few chips: `pick` is given its `value`.
function Pick<T>({
  value,
  pressed,
  pick,
  className,
  title,
  children,
}: {
  value: T;
  pressed: boolean;
  pick: (value: T) => void;
  className: string;
  title?: string;
  children: ReactNode;
}) {
  const click = useCallback(() => pick(value), [pick, value]);
  return (
    <button
      aria-pressed={pressed}
      className={className}
      onClick={click}
      title={title}
      type="button"
    >
      {children}
    </button>
  );
}

let rows = 0;

// A server's environment or headers: each named, and kept in Zero's file (typed here) or fetched by the server's own
// command. One in the Keychain was set on the Mac; a browser can't write the Keychain, so it's kept as it is.
// `kept`: the names zerod already keeps a value for, which a save without one leaves as it is.
function Values({
  title,
  values,
  setValues,
  kept,
}: {
  title: string;
  values: McpValue[];
  setValues: (list: McpValue[]) => void;
  kept: string[];
}) {
  const set = useCallback(
    (at: number, value: Partial<McpValue>) =>
      setValues(values.map((v, i) => (i === at ? { ...v, ...value } : v))),
    [values, setValues]
  );
  const addValue = useCallback(
    () => setValues([...values, { name: "", from: "file" }]),
    [values, setValues]
  );
  // Each row's key, its own from when it's added: kept while its name is typed and when a row before it goes.
  const ids = useRef<number[]>([]);
  const remove = useCallback(
    (at: number) => {
      ids.current.splice(at, 1);
      setValues(values.filter((_, i) => i !== at));
    },
    [values, setValues]
  );
  while (ids.current.length < values.length) {
    rows += 1;
    ids.current.push(rows);
  }
  return (
    <fieldset className="flex min-w-0 flex-col gap-2">
      <div className="flex items-center justify-between">
        <legend className="text-sm font-medium">{title}</legend>
        <button className={ghost} onClick={addValue} type="button">
          <Icon className="size-4" name="plus" />
          Add
        </button>
      </div>
      {values.map((v, at) => (
        <ValueRow
          at={at}
          kept={kept.includes(v.name)}
          key={ids.current[at]}
          remove={remove}
          set={set}
          v={v}
        />
      ))}
    </fieldset>
  );
}

// One value: its name, where it's kept, its value when Zero's file keeps it, and Remove.
function ValueRow({
  v,
  at,
  kept,
  set,
  remove,
}: {
  v: McpValue;
  at: number;
  kept: boolean;
  set: (at: number, value: Partial<McpValue>) => void;
  remove: (at: number) => void;
}) {
  const from = v.from ?? "keychain";
  const typeName = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => set(at, { name: e.target.value }),
    [set, at]
  );
  const choose = useCallback(
    (chosen: NonNullable<McpValue["from"]>) =>
      set(at, {
        from: chosen,
        value: chosen === "file" ? v.value : undefined,
      }),
    [set, at, v.value]
  );
  const typeValue = useCallback(
    (e: ChangeEvent<HTMLInputElement>) =>
      set(at, { value: e.target.value || undefined }),
    [set, at]
  );
  const removeIt = useCallback(() => remove(at), [remove, at]);
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-1.5 md:grid-cols-[8rem_auto_minmax(0,1fr)_auto]">
      <input
        aria-label="Name"
        className={`${field} font-mono`}
        data-1p-ignore
        onChange={typeName}
        placeholder="NAME"
        spellCheck={false}
        value={v.name}
      />
      <Choice
        choices={[
          ...(from === "keychain"
            ? [["Keychain", "keychain"] as [string, "keychain"]]
            : []),
          ["Zero's file", "file"],
          ["Its command", "command"],
        ]}
        label={`Where ${v.name || "it"} is kept`}
        onChange={choose}
        value={from}
      />
      {from === "file" ? (
        <input
          aria-label={`Value of ${v.name || "it"}`}
          autoComplete="off"
          className={`${field} max-md:order-last max-md:col-span-3`}
          onChange={typeValue}
          placeholder={kept ? "Kept (type to change)" : "Value"}
          type="password"
          value={v.value ?? ""}
        />
      ) : (
        <span className="text-muted truncate px-1 text-xs max-md:order-last max-md:col-span-3">
          {from === "keychain" ? "Set on the machine" : "The server fetches it"}
        </span>
      )}
      <button
        aria-label={`Remove ${v.name || "it"}`}
        className={more}
        onClick={removeIt}
        type="button"
      >
        <Icon className="size-4" name="xmark" />
      </button>
    </div>
  );
}

// A server's mark: its site's own icon for one at a URL (asked of that site by this browser, with no referrer), else
// a plug or a terminal. An icon that doesn't come leaves the plug. Not asked for through the relay: the consoles'
// policy takes images from themselves only (apps/console/_headers), and stays so.
// ponytail: the site is the host without a leading "mcp." or "api."; a list of public suffixes if that misses.
function ServerMark({
  server,
  site: asked,
}: {
  server: McpServer;
  site: boolean;
}) {
  let site: string | null = null;
  try {
    const at = server.url ? new URL(server.url) : null;
    if (asked && at?.protocol === "https:") {
      site = at.hostname.replace(MCP_API, "");
    }
  } catch {
    // Not a URL yet (still being typed): no site to show.
  }
  const icon = site ? `https://${site}/favicon.ico` : null;
  // Drawn once it has loaded: until then, and if it never comes, the plug.
  const [loaded, setLoaded] = useState<string | null>(null);
  useEffect(() => {
    if (!icon) {
      return;
    }
    let live = true;
    const probe = new Image();
    probe.referrerPolicy = "no-referrer";
    probe.onload = () => {
      if (live) {
        setLoaded(icon);
      }
    };
    probe.src = icon;
    return () => {
      live = false;
      probe.onload = null;
    };
  }, [icon]);
  return (
    <span
      aria-hidden
      className="bg-well text-muted flex size-7 shrink-0 items-center justify-center rounded-md"
    >
      {icon && loaded === icon ? (
        <img
          alt=""
          className="size-4 rounded-[3px]"
          height={16}
          referrerPolicy="no-referrer"
          src={icon}
          width={16}
        />
      ) : (
        <Icon className="size-4" name={server.url ? "plug" : "terminal"} />
      )}
    </span>
  );
}

// A remote server's sign-in: its page, which answers zerod on its own machine, so it finishes only in a browser
// there. Agents get the server signed in from their next start.
function SignIn({
  name,
  page,
  relayed,
  onClose,
}: {
  name: string;
  page: string;
  relayed: boolean;
  onClose: () => void;
}) {
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent className="w-[min(400px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2 wrap-anywhere">
            Sign in to {name}
          </DialogTitle>
          <DialogDescription>
            {relayed
              ? "Open the page in a browser on Zero's machine: the page answers Zero there, so the sign-in finishes only there."
              : "The page answers Zero on this machine, so the sign-in finishes only in a browser here. Agents get it from their next start."}
          </DialogDescription>
        </div>
        <Anchor
          className="decoration-faint hover:decoration-muted self-start text-sm font-medium underline decoration-dashed underline-offset-4 transition-colors duration-150"
          href={page}
        >
          Open the sign-in page
          <Icon
            className="ml-0.5 inline size-3.5 align-[-2px]"
            name="arrow-up-right"
          />
        </Anchor>
        <div className="flex justify-end">
          <DialogClose className={button}>Done</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
