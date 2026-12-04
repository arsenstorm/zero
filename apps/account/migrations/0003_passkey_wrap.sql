-- A passkey sign-in joins without a typed Secret Key (build-dev/web/design-passkey-join.md): each machine's Secret Key
-- wrapped under a key only that passkey's PRF gives, one blob per passkey and machine, and the passkey a session was
-- signed in with. passkeyId has no foreign key: delete-passkey drops its blobs itself, to answer which machines had one.
create table "wrap" ("id" text not null primary key, "userId" text not null references "user" ("id") on delete cascade, "passkeyId" text not null, "signing" text not null, "blob" text not null, "createdAt" date not null);

create unique index "wrap_passkeyId_signing_idx" on "wrap" ("passkeyId", "signing");

create index "wrap_userId_idx" on "wrap" ("userId");

alter table "session" add column "passkey" text;
