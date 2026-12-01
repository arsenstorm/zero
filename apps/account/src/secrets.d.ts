// Secrets aren't in wrangler.toml, so `wrangler types` doesn't name them.
declare namespace Cloudflare {
  interface Env {
    BETTER_AUTH_SECRET: string;
  }
}
