CREATE TABLE companies (
    id uuid PRIMARY KEY,
    code text NOT NULL UNIQUE,
    name text NOT NULL,
    status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled')),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE branches (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies (id),
    code text NOT NULL,
    name text NOT NULL,
    timezone text NOT NULL,
    status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled')),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, code),
    UNIQUE (id, company_id)
);

CREATE TABLE users (
    id uuid PRIMARY KEY,
    username text NOT NULL UNIQUE,
    password_hash text NOT NULL,
    status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled')),
    must_change_password boolean NOT NULL DEFAULT true,
    is_platform_admin boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE company_memberships (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id),
    company_id uuid NOT NULL REFERENCES companies (id),
    role text NOT NULL CHECK (role IN ('member', 'company_admin')),
    status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'revoked')),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, company_id)
);

CREATE TABLE user_branches (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id),
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    role text NOT NULL CHECK (role IN ('company_admin', 'supervisor', 'cashier', 'waiter', 'kitchen', 'auditor')),
    status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'revoked')),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, branch_id),
    FOREIGN KEY (branch_id, company_id) REFERENCES branches (id, company_id),
    FOREIGN KEY (user_id, company_id) REFERENCES company_memberships (user_id, company_id)
);

CREATE TABLE user_operational_contexts (
    user_id uuid PRIMARY KEY REFERENCES users (id),
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    version bigint NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (user_id, branch_id) REFERENCES user_branches (user_id, branch_id)
);

CREATE TABLE sessions (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id),
    token_hash bytea NOT NULL UNIQUE,
    context_version bigint,
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE cash_sessions (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id),
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    status text NOT NULL CHECK (status IN ('open', 'closed')),
    opened_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (branch_id, company_id) REFERENCES branches (id, company_id)
);

CREATE UNIQUE INDEX one_open_cash_session_per_user
    ON cash_sessions (user_id)
    WHERE status = 'open';

CREATE TABLE login_attempts (
    id bigserial PRIMARY KEY,
    username text NOT NULL,
    attempted_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX login_attempts_username_time
    ON login_attempts (username, attempted_at DESC);

CREATE TABLE audit_events (
    id uuid PRIMARY KEY,
    actor_user_id uuid,
    company_id uuid,
    branch_id uuid,
    action text NOT NULL,
    object_type text,
    object_id uuid,
    result text NOT NULL,
    reason text,
    correlation_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
