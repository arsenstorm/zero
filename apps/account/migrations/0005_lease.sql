-- G5's lease on a rotating login: which of an account's machines may refresh
-- it now. "login" is zerod's opaque id for the sign-in (never a token); "until" is ms by the Worker's clock.
create table "lease" ("userId" text not null references "user" ("id") on delete cascade, "login" text not null, "epoch" integer not null, "holder" text not null, "generation" integer not null, "until" integer not null);

create unique index "lease_userId_login_idx" on "lease" ("userId", "login");
