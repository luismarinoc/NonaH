# NonaH

Point of sale for restaurants. This repository currently contains the identity foundation: companies, branches, first-party login, and one active branch per person.

It does not take payments, store card data, or talk to Transbank. Collection stays outside the application. The waiter bill is the next slice.

## Local test environment

Development uses a Postgres cluster that belongs only to this project, on port 5433. It does not use the Homebrew cluster on port 5432.

```sh
./scripts/postgres-dev.sh
cargo run --manifest-path backend/Cargo.toml
```

The script writes `.env` with generated secrets. That file is not committed. Copy `.env.example` only as a shape reference.

Required variables: `APP_ENV`, `APP_URL`, `DATABASE_URL`, `SESSION_SECRET` (at least 32 characters). `APP_ENV` is `local`, `staging`, or `production`. Production must not receive the local `.env`.

The first admin comes from `BOOTSTRAP_ADMIN_USERNAME` and `BOOTSTRAP_ADMIN_PASSWORD`, only if that username does not exist. The password is temporary and must be changed before any other action. There is no Google login and no public signup.

## Tests

```sh
cargo test --manifest-path backend/Cargo.toml --test identity -- --test-threads=1
```

Tests use `TEST_DATABASE_URL` and reset that database. Do not point it at a database you care about.

## What is enforced

- Password hashes are Argon2id. Sessions are opaque HttpOnly cookies.
- Unknown users and wrong passwords return the same error. Repeated failures lock the account without a different error.
- A person operates in one branch. Switching revokes the other sessions. An open cash flag blocks the switch.
- A user cannot read or write another company by sending its id.
- Schema columns do not store cardholder name, PAN, or CVV.
