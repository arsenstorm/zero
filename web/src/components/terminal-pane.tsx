import "@xterm/xterm/css/xterm.css";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  ACK_EVERY,
  arrow,
  BAR,
  base64,
  ctrl,
  endedWhy,
  makePasskey,
  provePasskey,
  unbase64,
} from "../lib/terminal";
import { errorText, type TerminalEvent, useZero, zero } from "../lib/zero";
import { EmptyState } from "./empty-state";
import { PhoneBar } from "./phone-bar";
import { button, primary } from "./ui/look";

const encoder = new TextEncoder();
const type = (text: string) =>
  zero.call("terminalInput", { data: base64(encoder.encode(text)) });

// The Mac's shell, from a device elsewhere (lib/terminal.ts): opened with this device's passkey, each time, from a
// button (a passkey needs the user's tap). Loaded only here, so xterm.js is never in the first load.
export function TerminalPane() {
  const relayed = useZero((s) => s.relayed);
  const status = useZero((s) => s.status);
  const allowed = useZero(
    (s) => s.devices?.find((d) => d.you)?.terminal === true
  );
  const [open, setOpen] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (status === "ready") {
      zero.loadDevices().catch(() => undefined);
    }
  }, [status]);
  // The link dropped: zerod keeps the shell 10 minutes; opening again (the passkey again) shows what it missed.
  useEffect(() => {
    if (open && status !== "ready") {
      setOpen(false);
      setSaid("The link to the Mac dropped. Open it again to carry on.");
    }
  }, [open, status]);
  const allow = useCallback(async () => {
    setBusy(true);
    setSaid(null);
    try {
      const { challenge } = (await zero.call("terminalChallenge")) as {
        challenge: string;
      };
      const credential = await makePasskey(challenge, "this Mac");
      const answer = (await zero.call("terminalAllow", { credential })) as {
        waiting?: boolean;
      } | null;
      await zero.loadDevices();
      if (answer?.waiting) {
        setSaid(
          "Waiting for approval: approve it in Settings › Machines on the Mac, or from a device that has Terminal, within 10 minutes."
        );
      }
    } catch (e) {
      setSaid(`Terminal wasn't allowed: ${errorText(e)}`);
    } finally {
      setBusy(false);
    }
  }, []);
  const start = useCallback(() => {
    setSaid(null);
    setOpen(true);
  }, []);
  const ended = useCallback((why: string) => {
    setOpen(false);
    setSaid(why);
  }, []);
  if (!relayed) {
    return (
      <Page>
        <EmptyState
          detail="A terminal opens from your other devices, through the relay. On this Mac, use its own terminal app."
          title="Terminal opens from elsewhere"
        />
      </Page>
    );
  }
  if (open) {
    return (
      <Page>
        <Screen ended={ended} />
      </Page>
    );
  }
  return (
    <Page>
      <EmptyState
        detail={
          said ??
          (allowed
            ? "A shell on the Mac, as you. Each open asks this device's passkey: Face ID, Touch ID or its code."
            : "Allow it once on this device with a passkey, then approve it on the Mac's page or from a device that has Terminal. Approve on the Mac's page takes no passkey: script in that page can approve with no click, and so can an agent with desktop tools. Touch the passkey only in a page you trust: script in a bad page can swap the key now, or later spend your one touch on a replace or on approving a device it joined, and that access is permanent. You get a notification for each step only while the Mac is on Zero's relay.")
        }
        title={allowed ? "Terminal" : "Allow Terminal on this device"}
      >
        {allowed ? (
          <button className={primary} onClick={start} type="button">
            Open terminal
          </button>
        ) : (
          <button
            className={primary}
            disabled={busy}
            onClick={allow}
            type="button"
          >
            Allow with a passkey
          </button>
        )}
      </EmptyState>
    </Page>
  );
}

function Page({ children }: { children: React.ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Terminal" />
      {children}
    </div>
  );
}

// The shell itself: xterm.js, its output acked as written, the key bar on a phone.
function Screen({ ended }: { ended: (why: string) => void }) {
  const place = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const [ctrlOn, setCtrlOn] = useState(false);
  const ctrlNext = useRef<boolean>(false);
  const [opening, setOpening] = useState(true);
  useEffect(() => {
    const div = place.current;
    if (!div) {
      return;
    }
    const screen = new Terminal({
      cursorBlink: true,
      fontFamily: "ui-monospace, SFMono-Regular, Menlo, monospace",
      fontSize: 13,
      scrollback: 5000,
    });
    const fit = new FitAddon();
    screen.loadAddon(fit);
    screen.open(div);
    // A phone's keyboard: no capitals, corrections or spelling marks in what goes to the shell.
    for (const [name, value] of [
      ["autocapitalize", "off"],
      ["autocorrect", "off"],
      ["spellcheck", "false"],
    ]) {
      screen.textarea?.setAttribute(name, value);
    }
    // Under 16 px, iOS zooms the page in when the keyboard comes up.
    if (screen.textarea) {
      screen.textarea.style.fontSize = "16px";
    }
    fit.fit();
    term.current = screen;
    let [written, acked] = [0, 0];
    const stop = zero.hearTerminal((message: TerminalEvent) => {
      if (message.event === "terminalEnded") {
        ended(endedWhy(message.why, message.code));
        return;
      }
      const bytes = unbase64(message.data);
      // Acked once xterm has taken it: a page that can't keep up holds the shell back, as a slow ssh does.
      screen.write(bytes, () => {
        written = Math.max(written, message.at + bytes.length);
        if (written - acked >= ACK_EVERY) {
          acked = written;
          zero.call("terminalAck", { at: written }).catch(() => undefined);
        }
      });
    });
    const typing = screen.onData((data) => {
      const held = ctrlNext.current ? ctrl(data) : null;
      ctrlNext.current = false;
      setCtrlOn(false);
      type(held ?? data).catch(() => undefined);
    });
    const sized = screen.onResize(({ cols, rows }) => {
      zero
        .call("terminalResize", { size: { cols, rows } })
        .catch(() => undefined);
    });
    // The keyboard takes the foot of a phone's screen: the terminal fits what is left.
    const refit = () => fit.fit();
    const watching = new ResizeObserver(refit);
    watching.observe(div);
    visualViewport?.addEventListener("resize", refit);
    (async () => {
      try {
        const { challenge } = (await zero.call("terminalChallenge")) as {
          challenge: string;
        };
        const assertion = await provePasskey(challenge);
        await zero.call("terminalOpen", {
          size: { cols: screen.cols, rows: screen.rows },
          assertion,
        });
        setOpening(false);
        screen.focus();
      } catch (e) {
        ended(`The terminal didn't open: ${errorText(e)}`);
      }
    })();
    return () => {
      stop();
      typing.dispose();
      sized.dispose();
      watching.disconnect();
      visualViewport?.removeEventListener("resize", refit);
      screen.dispose();
      term.current = null;
    };
  }, [ended]);
  const press = useCallback((send: string) => {
    const screen = term.current;
    if (send === "ctrl") {
      ctrlNext.current = !ctrlNext.current;
      setCtrlOn(ctrlNext.current);
    } else if (["up", "down", "left", "right"].includes(send)) {
      const application = !!screen?.modes.applicationCursorKeysMode;
      type(arrow(send as "up" | "down" | "left" | "right", application)).catch(
        () => undefined
      );
    } else {
      type(send).catch(() => undefined);
    }
    screen?.focus();
  }, []);
  const paste = useCallback(async () => {
    const text = await navigator.clipboard.readText().catch(() => "");
    if (text) {
      term.current?.paste(text);
    }
  }, []);
  const end = useCallback(() => {
    zero.call("terminalEnd").catch(() => undefined);
  }, []);
  return (
    <div className="flex min-h-0 flex-1 flex-col bg-black">
      <div className="flex items-center justify-between gap-2 px-3 py-1.5 text-[13px] text-white/70">
        <span>{opening ? "Waiting for the passkey…" : "Shell on the Mac"}</span>
        <button
          className={`${button} h-7 px-2.5 text-[13px]`}
          onClick={end}
          type="button"
        >
          End
        </button>
      </div>
      <div className="min-h-0 flex-1 px-1" ref={place} />
      <div
        aria-label="Keys"
        className="flex gap-1 overflow-x-auto px-1 py-1 pb-[max(4px,env(safe-area-inset-bottom))] md:hidden"
        role="toolbar"
      >
        {BAR.map((key) => (
          <Key
            key={key.label}
            label={key.label}
            on={key.send === "ctrl" && ctrlOn}
            press={press}
            send={key.send}
          />
        ))}
        <button
          className="h-9 shrink-0 rounded-md bg-white/10 px-3 text-sm text-white"
          onClick={paste}
          onPointerDown={keepFocus}
          type="button"
        >
          Paste
        </button>
      </div>
    </div>
  );
}

// A key bar's button keeps the terminal's focus, so the phone's keyboard stays up.
const keepFocus = (e: React.PointerEvent) => e.preventDefault();

function Key({
  label,
  send,
  on,
  press,
}: {
  label: string;
  send: string;
  on: boolean;
  press: (send: string) => void;
}) {
  const click = useCallback(() => press(send), [press, send]);
  return (
    <button
      aria-pressed={send === "ctrl" ? on : undefined}
      className={`h-9 min-w-10 shrink-0 rounded-md px-2 text-sm text-white ${on ? "bg-white/40" : "bg-white/10"}`}
      onClick={click}
      onPointerDown={keepFocus}
      type="button"
    >
      {label}
    </button>
  );
}
