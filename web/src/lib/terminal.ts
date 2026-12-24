// A terminal on the Mac, from a device elsewhere (PROTOCOL.md "A terminal on this Mac"): bytes base64 both ways, the
// phone's key bar, and the passkey (Face ID / Touch ID) zerod asks on every open.

// The page acks what it has written every this many bytes: zerod sends at most 256 KB ahead of the last ack.
export const ACK_EVERY = 64 * 1024;

export function base64(bytes: Uint8Array | ArrayBuffer): string {
  const all = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let text = "";
  for (let at = 0; at < all.length; at += 0x80_00) {
    text += String.fromCharCode(...all.subarray(at, at + 0x80_00));
  }
  return btoa(text);
}

export const unbase64 = (text: string) =>
  Uint8Array.from(atob(text), (c) => c.charCodeAt(0));

const fromUrl64 = (text: string) =>
  unbase64(text.replaceAll("-", "+").replaceAll("_", "/"));

// What Ctrl and a key send: Ctrl+C is 0x03. Null for a key Ctrl does nothing with (it is sent as it is).
export function ctrl(key: string): string | null {
  if (key.length !== 1) {
    return null;
  }
  const code = key.toLowerCase().charCodeAt(0);
  if (code >= 97 && code <= 122) {
    return String.fromCharCode(code - 96);
  }
  const special: Record<string, number> = {
    " ": 0,
    "@": 0,
    "[": 27,
    "\\": 28,
    "]": 29,
    "^": 30,
    _: 31,
    "?": 127,
  };
  return key in special ? String.fromCharCode(special[key]) : null;
}

export type Arrow = "up" | "down" | "right" | "left";

// An arrow, as the shell's program reads it: ESC O A in its application mode (vim, less), ESC [ A otherwise.
export function arrow(direction: Arrow, application: boolean): string {
  const letter = { up: "A", down: "B", right: "C", left: "D" }[direction];
  return `\x1b${application ? "O" : "["}${letter}`;
}

// The phone's key bar: what its keyboard has no key for. Ctrl is sticky: it applies to the next key typed.
export const BAR: { label: string; send: string | Arrow | "ctrl" }[] = [
  { label: "Esc", send: "\x1b" },
  { label: "Tab", send: "\t" },
  { label: "Ctrl", send: "ctrl" },
  { label: "←", send: "left" },
  { label: "↑", send: "up" },
  { label: "↓", send: "down" },
  { label: "→", send: "right" },
  { label: "|", send: "|" },
  { label: "~", send: "~" },
  { label: "/", send: "/" },
  { label: "-", send: "-" },
];

// Why a terminal ended, in the page's words.
export function endedWhy(why: string, code?: number | null): string {
  switch (why) {
    case "exited":
      return code ? `The shell exited (${code}).` : "The shell exited.";
    case "ended":
      return "The terminal was ended.";
    case "detached":
      return "The terminal ended: no page had it for 10 minutes.";
    case "idle":
      return "The terminal ended: nothing was typed for 30 minutes.";
    case "elsewhere":
      return "The terminal is open in another page now.";
    case "restart":
      return "The terminal ended: Zero restarted as a new build. Open it again.";
    default:
      return "The terminal ended: this device's Terminal access was taken back.";
  }
}

// Allowing Terminal on this device: a passkey made here (user verified), its public key for zerod to keep.
export async function makePasskey(
  challenge: string,
  mac: string
): Promise<Record<string, string>> {
  const made = (await navigator.credentials.create({
    publicKey: {
      challenge: fromUrl64(challenge),
      rp: { name: "Zero" },
      user: {
        id: crypto.getRandomValues(new Uint8Array(16)),
        name: `Terminal on ${mac}`,
        displayName: `Zero: Terminal on ${mac}`,
      },
      pubKeyCredParams: [{ type: "public-key", alg: -7 }],
      authenticatorSelection: { userVerification: "required" },
      timeout: 120_000,
    },
  })) as PublicKeyCredential | null;
  const response = made?.response as
    | AuthenticatorAttestationResponse
    | undefined;
  const publicKey = response?.getPublicKey();
  if (!(made && response && publicKey)) {
    throw new Error("This browser made no passkey Terminal can use");
  }
  localStorage.setItem("zero-terminal-passkey", made.id);
  return {
    id: made.id,
    clientData: base64(response.clientDataJSON),
    authenticatorData: base64(response.getAuthenticatorData()),
    publicKey: base64(publicKey),
  };
}

// Opening one: this device's passkey signs zerod's challenge, the user verified.
export async function provePasskey(
  challenge: string
): Promise<Record<string, string>> {
  const kept = localStorage.getItem("zero-terminal-passkey");
  const got = (await navigator.credentials.get({
    publicKey: {
      challenge: fromUrl64(challenge),
      allowCredentials: kept
        ? [{ type: "public-key", id: fromUrl64(kept) }]
        : [],
      userVerification: "required",
      timeout: 120_000,
    },
  })) as PublicKeyCredential | null;
  const response = got?.response as AuthenticatorAssertionResponse | undefined;
  if (!(got && response)) {
    throw new Error("No passkey answered");
  }
  return {
    id: got.id,
    clientData: base64(response.clientDataJSON),
    authenticatorData: base64(response.authenticatorData),
    signature: base64(response.signature),
  };
}
