-- The second model (build-dev/web/accounts-plan.md, section 0): how each session was signed in, the backup code's
-- hash, and the e-mail verified for every account made before verification existed (they had no other way to be).
alter table "session" add column "method" text;

alter table "user" add column "backup" text;

update "user" set "emailVerified" = 1;
