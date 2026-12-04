const SSH_KEY_FILE = /^id_(?<kind>rsa|dsa|ecdsa|ed25519)(?<sk>_sk)?$/u;
const SECRETS_FILE = /^secrets?\.(?<extension>json|ya?ml|toml)$/u;

// Files that likely hold secrets, by name: the web shows their names but not their contents until the user asks (a
// screen in a café, a shared screen). The Mac app hides none; zerod refuses only folders of credentials (files.rs
// CREDENTIALS), which never reach here. Examples and templates of them hold none, so they show.
const NAMES = new Set([
  ".netrc",
  ".npmrc",
  ".pypirc",
  ".git-credentials",
  ".htpasswd",
  ".pgpass",
  "credentials",
  "credentials.json",
]);
const EXTENSIONS =
  /\.(?<extension>pem|key|p12|pfx|jks|keystore|kdbx|tfvars|secret|secrets)$/iu;
const SAMPLE = /\.(?<extension>example|sample|template|dist|defaults?)$/iu;

export function secretLooking(path: string): boolean {
  const name = (path.split("/").pop() ?? "").toLowerCase();
  if (SAMPLE.test(name)) {
    return false;
  }
  return (
    name === ".env" ||
    name.startsWith(".env.") ||
    name.endsWith(".env") ||
    NAMES.has(name) ||
    EXTENSIONS.test(name) ||
    SSH_KEY_FILE.test(name) ||
    SECRETS_FILE.test(name)
  );
}
