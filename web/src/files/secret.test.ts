import { expect, test } from "bun:test";
import { secretLooking } from "./secret";

test("secret-looking files are told by name, wherever they are", () => {
  for (const path of [
    ".env",
    "app/.env.local",
    ".env.production",
    "prod.env",
    "certs/server.pem",
    "tls.key",
    "~/.ssh/id_ed25519",
    "id_rsa",
    ".netrc",
    ".npmrc",
    "config/credentials.json",
    "secrets.yml",
    "prod.tfvars",
    "store.p12",
  ]) {
    expect(secretLooking(path), path).toBe(true);
  }
});

test("their samples, public keys and ordinary files show", () => {
  for (const path of [
    ".env.example",
    ".env.sample",
    "config/.env.template",
    "id_rsa.pub",
    "id_ed25519.pub",
    "keys.ts",
    "src/key.tsx",
    "environment.ts",
    "README.md",
    "monkey.txt",
    "package.json",
    "secret-key.ts",
  ]) {
    expect(secretLooking(path), path).toBe(false);
  }
});
