import { type FormEvent, useEffect, useState } from "react";
import { argsOf, blankServer, invoked, type McpServer, type McpValue, toSave } from "../lib/settings";
import { errorText, useZero, zero } from "../lib/zero";

import { Choice, Confirm, Frame, Section, Switch } from "./Settings";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { RowMenu } from "./ui/context-menu";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { Skeleton } from "./ui/skeleton";
import { button, field, ghost, more, primary } from "./ui/look";

// zerod takes a server saved or deleted only from its own machine's bridge (a value typed here would otherwise cross the
// relay): through a relay the list is read-only.
const relayedEdit = "Change servers in Zero on the machine itself: they aren't changed through the relay";

// Until the list comes, Skullet draws two rows in its shape.
const sample: McpServer[] = [1, 2].map((n) => ({ ...blankServer(), id: `${n}`, name: "A server", command: "npx", args: ["-y", "an-mcp-server"] }));

// Settings › MCP servers: Zero's own servers, given to every agent it starts (or a workspace's), each on or off.
export function McpSettings() {
  const status = useZero((s) => s.status);
  const servers = useZero((s) => s.mcpServers);
  const workspaces = useZero((s) => s.workspaces);
  const relayed = useZero((s) => s.relayed) ?? false;
  const off = relayed ? relayedEdit : undefined;
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<McpServer | null>(null);
  const [deleting, setDeleting] = useState<McpServer | null>(null);
  const [signing, setSigning] = useState<{ name: string; page: string } | null>(null);
  useEffect(() => {
    if (status === "ready") zero.loadMcpServers().catch((e: Error) => setError(`Zero couldn't read its MCP servers: ${e.message}`));
  }, [status]);
  const run = (what: string, work: Promise<unknown>) =>
    work.then(
      () => (setError(null), zero.loadMcpServers()),
      (e: Error) => setError(`Zero couldn't ${what}: ${e.message}`),
    );
  const where = (server: McpServer) =>
    server.workspaces.length ? server.workspaces.map((id) => workspaces.find((w) => w.id === id)?.name ?? id).join(", ") : "Every workspace";
  return (
    <Frame title="MCP servers" error={error}>
      <Skeleton data={servers} sample={sample} label="Loading the servers">
      {(servers) => (
        <Section
          title="Zero's servers"
          accessory={
            <button type="button" disabled={relayed} title={off} onClick={() => setEditing(blankServer())} className={ghost}>
              <Icon name="plus" className="size-4" />
              Add server…
            </button>
          }
        >
          {servers.map((s) => {
            const items = (
              <>
                <DropdownMenuItem disabled={relayed} title={off} onClick={() => setEditing(s)}>
                  Edit…
                </DropdownMenuItem>
                {s.command && s.enabled && (
                  <DropdownMenuItem title="Running tasks start it again with what's saved" onClick={() => run("reload it", zero.reloadMcpServer(s.id))}>
                    Reload in running tasks
                  </DropdownMenuItem>
                )}
                {s.url && (
                  <DropdownMenuItem
                    onClick={() =>
                      zero.mcpSignIn(s.id).then(
                        (page) => setSigning({ name: s.name, page }),
                        (e: Error) => setError(`Zero couldn't start its sign-in: ${e.message}`),
                      )
                    }
                  >
                    Sign in…
                  </DropdownMenuItem>
                )}
                <DropdownMenuSeparator />
                <DropdownMenuItem disabled={relayed} title={off} onClick={() => setDeleting(s)}>
                  Delete…
                </DropdownMenuItem>
              </>
            );
            return (
              <RowMenu key={s.id} items={items}>
                <li className="flex h-[60px] items-center gap-3 pr-2 pl-4 md:h-[52px]">
                  <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="flex items-center gap-2 text-[15px] font-medium md:text-sm">
                      <span className="max-w-[60%] shrink-0 truncate">{s.name}</span>
                      <span className="min-w-0 truncate rounded-full bg-well px-2 py-px text-xs font-medium text-muted" title={where(s)}>
                        {where(s)}
                      </span>
                    </span>
                    <span className="truncate font-mono text-[13px] text-muted md:text-xs" title={invoked(s)}>
                      {invoked(s)}
                    </span>
                  </div>
                  <Switch label={`${s.name} on`} on={s.enabled} disabled={relayed} title={off} onChange={(enabled) => run("save it", zero.saveMcpServer({ ...s, enabled }))} />
                  <DropdownMenu>
                    <DropdownMenuTrigger aria-label={`More for ${s.name}`} className={more}>
                      <Icon name="dots" className="size-4" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">{items}</DropdownMenuContent>
                  </DropdownMenu>
                </li>
              </RowMenu>
            );
          })}
          {!servers.length && <li className="flex h-[60px] items-center px-4 text-sm text-muted md:h-[52px]">None yet</li>}
        </Section>
      )}
      </Skeleton>
      {editing && <EditServer kept={editing} onClose={() => setEditing(null)} saved={() => zero.loadMcpServers().catch(() => {})} />}
      {signing && <SignIn {...signing} relayed={relayed} onClose={() => setSigning(null)} />}
      {deleting && (
        <Confirm
          title={`Delete ${deleting.name}?`}
          detail="Agents get it no more, from each task's next start."
          action="Delete"
          onClose={() => setDeleting(null)}
          // Closes at once: it goes from the list (zero.guess); refused, it comes back and the Rail says why.
          run={async () => void zero.deleteMcpServer(deleting.id).then(() => zero.loadMcpServers(), (e) => zero.fail(`Zero couldn't delete it: ${errorText(e)}`))}
        />
      )}
    </Frame>
  );
}

// A server added or changed: what runs it, its values, and where agents get it.
function EditServer({ kept, onClose, saved }: { kept: McpServer; onClose: () => void; saved: () => void }) {
  const workspaces = useZero((s) => s.workspaces);
  const [server, setServer] = useState(kept);
  const [remote, setRemote] = useState(!!kept.url);
  const [args, setArgs] = useState(kept.args.join(" "));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const values = remote ? server.headers : server.env;
  const setValues = (list: McpValue[]) => setServer(remote ? { ...server, headers: list } : { ...server, env: list });
  const sent = toSave({ ...server, args: argsOf(args) }, remote);
  const ready = server.name.trim() && (remote ? sent.url : sent.command);
  async function save(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      await zero.saveMcpServer(sent);
      saved();
      onClose();
    } catch (e) {
      setError(`Zero couldn't save it: ${e instanceof Error ? e.message : String(e)}`);
      setBusy(false);
    }
  }
  const label = "flex flex-col gap-1.5 text-sm font-medium";
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent className="w-[min(520px,calc(100vw-2rem))]">
        <form onSubmit={save} className="flex min-h-0 flex-col gap-4">
          <DialogTitle className="line-clamp-2 shrink-0">{kept.id ? `Edit ${kept.name}` : "Add an MCP server"}</DialogTitle>
          <div className="-mx-1 flex min-h-0 flex-col gap-4 overflow-y-auto px-1 pb-1">
          <label className={label}>
            Name
            <input data-1p-ignore value={server.name} onChange={(e) => setServer({ ...server, name: e.target.value })} autoFocus disabled={!!kept.id} placeholder="Linear" className={field} />
          </label>
          <div className="flex items-center justify-between gap-3 text-sm font-medium">
            Runs
            <Choice
              label="Runs"
              value={remote ? "url" : "command"}
              choices={[
                ["A command", "command"],
                ["At a URL", "url"],
              ]}
              onChange={(kind) => setRemote(kind === "url")}
            />
          </div>
          {remote ? (
            <label className={label}>
              URL
              <input data-1p-ignore value={server.url ?? ""} onChange={(e) => setServer({ ...server, url: e.target.value })} placeholder="https://mcp.example.com/mcp" spellCheck={false} className={`${field} font-mono`} />
            </label>
          ) : (
            <>
              <label className={label}>
                Command
                <input data-1p-ignore value={server.command ?? ""} onChange={(e) => setServer({ ...server, command: e.target.value })} placeholder="npx" spellCheck={false} className={`${field} font-mono`} />
              </label>
              <label className={label}>
                Arguments
                <input data-1p-ignore value={args} onChange={(e) => setArgs(e.target.value)} placeholder="-y @acme/mcp" spellCheck={false} className={`${field} font-mono`} />
              </label>
              <div className="flex items-center justify-between gap-3">
                <div className="flex flex-col gap-0.5">
                  <span className="text-sm font-medium">Start when first used</span>
                  <span className="text-xs text-muted">Agents see its tools at once; it starts on the first call.</span>
                </div>
                <Switch label="Start when first used" on={server.lazy ?? false} onChange={(lazy) => setServer({ ...server, lazy })} />
              </div>
            </>
          )}
          <Values
            title={remote ? "Headers" : "Environment"}
            values={values}
            setValues={setValues}
            kept={[...kept.env, ...kept.headers].filter((v) => v.from === "file").map((v) => v.name)}
          />
          <fieldset className="flex flex-col gap-1.5">
            <legend className="mb-1.5 text-sm font-medium">Workspaces</legend>
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={!server.workspaces.length} onChange={() => setServer({ ...server, workspaces: [] })} className="size-4 accent-knob" />
              Every workspace
            </label>
            {workspaces.map((w) => (
              <label key={w.id} className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={server.workspaces.includes(w.id)}
                  onChange={(e) => setServer({ ...server, workspaces: e.target.checked ? [...server.workspaces, w.id] : server.workspaces.filter((id) => id !== w.id) })}
                  className="size-4 accent-knob"
                />
                {w.name}
              </label>
            ))}
          </fieldset>
          </div>
          {error && (
            <p role="alert" className="text-sm text-red">
              {error}
            </p>
          )}
          <div className="flex shrink-0 justify-end gap-2">
            <DialogClose type="button" disabled={busy} className={button}>
              Cancel
            </DialogClose>
            <button type="submit" disabled={!ready || busy} className={primary}>
              Save
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// A server's environment or headers: each named, and kept in Zero's file (typed here) or fetched by the server's own
// command. One in the Keychain was set on the Mac; a browser can't write the Keychain, so it's kept as it is.
// `kept`: the names zerod already keeps a value for, which a save without one leaves as it is.
function Values({ title, values, setValues, kept }: { title: string; values: McpValue[]; setValues: (list: McpValue[]) => void; kept: string[] }) {
  const set = (at: number, value: Partial<McpValue>) => setValues(values.map((v, i) => (i === at ? { ...v, ...value } : v)));
  return (
    <fieldset className="flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <legend className="text-sm font-medium">{title}</legend>
        <button type="button" onClick={() => setValues([...values, { name: "", from: "file" }])} className={ghost}>
          <Icon name="plus" className="size-4" />
          Add
        </button>
      </div>
      {values.map((v, at) => {
        const from = v.from ?? "keychain";
        return (
          <div key={at} className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-1.5 md:grid-cols-[8rem_auto_minmax(0,1fr)_auto]">
            <input data-1p-ignore aria-label="Name" value={v.name} onChange={(e) => set(at, { name: e.target.value })} placeholder="NAME" spellCheck={false} className={`${field} font-mono`} />
            <Choice
              label={`Where ${v.name || "it"} is kept`}
              value={from}
              choices={[...(from === "keychain" ? [["Keychain", "keychain"] as [string, "keychain"]] : []), ["Zero's file", "file"], ["Its command", "command"]]}
              onChange={(chosen) => set(at, { from: chosen, value: chosen === "file" ? v.value : undefined })}
            />
            {from === "file" ? (
              <input
                aria-label={`Value of ${v.name || "it"}`}
                type="password"
                value={v.value ?? ""}
                onChange={(e) => set(at, { value: e.target.value || undefined })}
                placeholder={kept.includes(v.name) ? "Kept (type to change)" : "Value"}
                autoComplete="off"
                className={`${field} max-md:order-last max-md:col-span-3`}
              />
            ) : (
              <span className="truncate px-1 text-xs text-muted max-md:order-last max-md:col-span-3">{from === "keychain" ? "Set on the machine" : "The server fetches it"}</span>
            )}
            <button type="button" aria-label={`Remove ${v.name || "it"}`} onClick={() => setValues(values.filter((_, i) => i !== at))} className={more}>
              <Icon name="xmark" className="size-4" />
            </button>
          </div>
        );
      })}
    </fieldset>
  );
}

// A remote server's sign-in: its page, which answers zero-beta on its own machine, so it finishes only in a browser
// there. Agents get the server signed in from their next start.
function SignIn({ name, page, relayed, onClose }: { name: string; page: string; relayed: boolean; onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="w-[min(400px,calc(100vw-2rem))]">
        <div className="flex flex-col gap-1.5">
          <DialogTitle className="line-clamp-2">Sign in to {name}</DialogTitle>
          <DialogDescription>
            {relayed
              ? "Open the page in a browser on Zero's machine: the page answers Zero there, so the sign-in finishes only there."
              : "The page answers Zero on this machine, so the sign-in finishes only in a browser here. Agents get it from their next start."}
          </DialogDescription>
        </div>
        <a href={page} target="_blank" rel="noreferrer" className="self-start text-sm font-medium underline decoration-dashed decoration-faint underline-offset-4 transition-colors duration-150 hover:decoration-muted">
          Open the sign-in page
          <Icon name="arrow-up-right" className="ml-0.5 inline size-3.5 align-[-2px]" />
        </a>
        <div className="flex justify-end">
          <DialogClose className={button}>Done</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
